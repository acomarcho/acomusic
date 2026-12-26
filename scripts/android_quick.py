#!/usr/bin/env python3
"""Quick presses of Next on songs that are on the phone, in the emulator. Under 2 minutes.

  scripts/android-emu.sh; ACOMUSIC_OPEN=1 scripts/build-android.sh --install; scripts/android_quick.py

Such a song starts at once, so each press makes a player and drops it again. What sounds is read from Android's
mixer all the while. Ten presses with Android's player and with the app's own (a changed pitch), without network:
one song at a time (ours fades out over the next one's start), the last one plays on, no player is left over, no song passed over is in the history.
Then a queue where one song isn't on the phone, with network: passing it quickly asks for nothing.
"""
import base64, importlib, json, os, re, time

t = importlib.import_module(os.environ.get("ACOMUSIC_ANDROID_TESTS", "test_android"))
ALL = {s["title"]: s for s in json.load(open(f"{t.ROOT}/app/fixtures/songs.json"))}
SONGS = [ALL[name] for name in ("dead season", "nujabes", "mystline", "silver morning")]
AWAY = next(s for s in ALL.values() if s not in SONGS)


def online(on):
    """Mobile data only. The emulator's wifi breaks downloads off."""
    t.sh("svc wifi disable; svc data " + ("enable" if on else "disable"))

def connected(): t.until("a network", lambda: "&VALIDATED" in t.text("dumpsys connectivity | grep 'NetworkAgentInfo{'"), 40)

def pid(): return t.text(f"pidof {t.APP}").strip()

def start(songs, semitones=0, repeat="all"):
    """Opens the app on these songs. Files from before stay."""
    lib = {"queue": {"songs": songs, "at": 0, "repeat": repeat}, "next_id": 1, "albums": [], "kept": SONGS,
           "tune": {"semitones": semitones, "percent": 100}}
    packed = base64.b64encode(json.dumps(lib).encode()).decode()
    t.sh(f"am force-stop {t.APP}; run-as {t.APP} mkdir -p {t.DATA}; run-as {t.APP} rm -f {t.DATA}/history.json; "
         f"echo {packed} | base64 -d | run-as {t.APP} sh -c 'cat > {t.DATA}/library.json'")
    t.launch()

def press(button, times):
    """Quick presses, 0.2 s apart. Returns the most songs that sounded at once, and for how long two did, in seconds."""
    said = t.text(f"input keyevent --async --delay 200{f' KEYCODE_MEDIA_{button}' * times} & while kill -0 $! 2>/dev/null; do "
                  f"date '+@%s.%N'; dumpsys media.audio_flinger | grep -E '^ *[0-9]+ +yes +{pid()} '; done")
    looks = []
    for look in said.split("@")[1:]:
        when, *rows = look.splitlines()
        # A track that is stopped stays in the list for a moment, silent. Those that sound are in state A.
        looks.append((float(when), sum(r.split()[5] == "A" for r in rows if r.strip())))
    assert looks, said
    took = looks[-1][0] - looks[0][0]
    assert took < times * 0.35 + 0.5, f"the presses took {took:.1f} s, too slow to say anything"
    both = sum(after[0] - now[0] for now, after in zip(looks, looks[1:]) if now[1] > 1)
    print(f"      {times} presses in {took:.1f} s, looked {len(looks)} times")
    return max(n for _, n in looks), both

def plays_on(song):
    t.until(f"{song['title']} plays", lambda: t.playing(song["title"]), 5)
    first = t.session()[1]
    time.sleep(1.5)
    state, now, title = t.session()
    assert state == "PLAYING" and now > first + 1 and title.startswith(song["title"]), f"stuck: {state} {now:.1f} s {title}"

def players():
    """The players Android still knows of the app."""
    return re.findall(rf"AudioPlaybackConfiguration piid:\d+.*?type:(\S+) u/pid:\d+/{pid()} state:(\w+)", t.text("dumpsys audio"))

def ten_presses(name, semitones, songs):
    start(SONGS, semitones)
    t.tap("Play")
    t.until("sound", t.playing, 10)
    app, before = pid(), players()
    for want in (SONGS[2], SONGS[0]):
        most, both = press("NEXT", 10)
        assert most <= songs, f"{most} songs at once, {both:.2f} s"
        plays_on(want)
        assert len(players()) <= len(before), f"players left over: {before} then {players()}"
        print(f"    {name}: at most {most} at once ({both:.2f} s of two), {want['title']!r} plays on")
    assert pid() == app, "the app was restarted"
    history = t.text(f"run-as {t.APP} cat {t.DATA}/history.json 2>/dev/null")
    assert not any(s["id"] in history for s in (SONGS[1], SONGS[3])), f"a song passed over is in the history: {history}"

def one_away():
    files = lambda: [f for f in t.text(f"run-as {t.APP} ls {t.DATA}/songs").split() if AWAY["id"] in f]
    t.sh(f"run-as {t.APP} sh -c 'rm -f {t.DATA}/songs/{AWAY['id']}*'")
    start([SONGS[0], SONGS[1], AWAY, SONGS[2]], repeat="off")
    t.tap("Play")
    t.until("sound", t.playing, 10)
    assert press("NEXT", 3)[0] <= 1
    plays_on(SONGS[2])
    assert not files(), f"asked for a song that was passed over: {files()}"
    print(f"    one song away: nothing asked, {SONGS[2]['title']!r} plays on")
    # The same song does leave files once it stays, or the check above would prove nothing.
    t.key("MEDIA_PREVIOUS")
    t.until("the song that was away is asked for", files, 15)


line = t.connect()
try:
    online(True)
    connected()
    start(SONGS)
    t.until("the songs saved", lambda: all(any(f == s["id"] + ".m4a" for f in t.text(f"run-as {t.APP} ls {t.DATA}/songs").split()) for s in SONGS), 90)
    online(False)
    ten_presses("Android's player", 0, songs=1)
    # At each change of songs ours empties its last tenth of a second while the next one begins.
    ten_presses("our player", 3, songs=2)
    online(True)
    connected()
    one_away()
    print("pass")
finally:
    online(True)
    t.sh("svc wifi enable")
    t.key("MEDIA_PAUSE")
    line.terminate()
