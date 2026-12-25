#!/usr/bin/env python3
"""Uses the real app in the Android emulator with real taps and checks what it does.

Buttons are found by the names a screen reader gets. Playback is checked in Android's own media session
and audio mixer. The songs are real, put in library.json beforehand, so YouTube's search is left alone.
The one case that does search, find_a_song_and_keep_it, only runs when named.

  scripts/android-emu.sh; ACOMUSIC_OPEN=1 scripts/build-android.sh --install; scripts/test_android.py [case ...]

Cases share one emulator, so they run one after another. ACOMUSIC_EMU_PORT=5582,5592 deals them out over two.
ACOMUSIC_TUNE=3,100 runs them three semitones up, so with the app's own player instead of Android's.
All normal cases together have to stay under 5 minutes on two emulators, and the ones for a change under 2.
Screenshots go to ~/bloodtube-work/android-shots.
"""
import base64, gzip, json, multiprocessing, os, re, shlex, subprocess, sys, time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
WORK = os.path.expanduser("~/bloodtube-work")
SHOTS = f"{WORK}/android-shots"
VAR, DEFAULT = "ACOMUSIC_EMU_PORT", "5582"
PORTS = os.environ.get(VAR, DEFAULT).split(",")
HOST, PORT = os.environ.get("ACOMUSIC_ANDROID_HOST", "macbook"), PORTS[0]
APP, DATA = "dev.acomusic.app", "files/data/dev.acomusic.app"
SSH = ["ssh", "-o", f"ControlPath={WORK}/scratch/ssh-{PORT}-%C", HOST]


def sh(command):
    """Runs a command line on the emulator."""
    line = f"~/Library/Android/sdk/platform-tools/adb -s emulator-{PORT} exec-out {shlex.quote(command)}"
    try: p = subprocess.run([*SSH, line], stdin=subprocess.DEVNULL, capture_output=True, timeout=30)
    except subprocess.TimeoutExpired:
        print("    no answer from the emulator for 30 s")
        return b""
    if p.returncode: print(f"    lost the emulator for a moment ({p.returncode}): {p.stderr.decode()[-200:].strip()}")
    return p.stdout

def emu(command):
    subprocess.run([*SSH, f"~/Library/Android/sdk/platform-tools/adb -s emulator-{PORT} emu {command}"],
                   stdin=subprocess.DEVNULL, capture_output=True, timeout=20)

def text(command): return sh(command).decode(errors="replace")

def shot(name):
    open(f"{SHOTS}/{name}.png", "wb").write(sh("screencap -p"))

def colours(box):
    """How many different colours a part of the screen has. A missing cover is one flat colour."""
    raw = gzip.decompress(sh("screencap | gzip -1"))    # 10 MB, so not over the network as it is
    wide = int.from_bytes(raw[:4], "little")
    x0, y0, x1, y1 = box
    return len({raw[(y * wide + x) * 4 + 16:(y * wide + x) * 4 + 19] for y in range(y0, y1, 8) for x in range(x0, x1, 8)})

def both(name):
    """The same screen light and dark, for the README."""
    os.makedirs(f"{SHOTS}/final", exist_ok=True)
    for look, night in ("light", "no"), ("dark", "yes"):
        sh(f"cmd uimode night {night}")
        time.sleep(1.2)
        shot(f"final/{name}-{look}")
    sh("cmd uimode night no")
    time.sleep(0.8)

def nodes():
    """What is on screen. Android waits for a still screen first, so this fails while the clock runs."""
    xml = text("rm -f /data/local/tmp/w.xml; uiautomator dump /data/local/tmp/w.xml > /dev/null; cat /data/local/tmp/w.xml")
    for n in re.findall(r"<node [^>]*>", xml):
        get = lambda k: re.search(rf' {k}="([^"]*)"', n)[1].replace("&amp;", "&").replace("&#10;", "\n")
        name = get("text") or get("content-desc")
        if name: yield name, [int(x) for x in re.findall(r"\d+", get("bounds"))]

def names(): return [n for n, _ in nodes()]

def until(what, check, secs=12):
    end = time.time() + secs
    while True:
        got = check()
        if got: return got
        assert time.time() < end, f"never happened: {what}"
        time.sleep(0.25)

def find(name):
    hits = [b for n, b in nodes() if n == name or n.startswith(name + "\n") or n.startswith(name + ",")]
    return hits and hits[0]

def see(name):
    """All that is on screen, once `name` is. A look takes two seconds, so take what you need from one."""
    return until(f"{name!r} on screen", lambda: (lambda all: all if any(n.startswith(name) for n, _ in all) else None)(list(nodes())))

def tap(name):
    press(until(f"{name!r} on screen", lambda: find(name)))

def press(box):
    x0, y0, x1, y1 = box
    sh(f"input tap {(x0 + x1) // 2} {(y0 + y1) // 2}")

def key(name): sh(f"input keyevent KEYCODE_{name}")

def gone():
    """What closes takes every tap until it has faded out, and the emulator needs up to a second for that."""
    time.sleep(1.8)

def library(): return json.loads(text(f"run-as {APP} cat {DATA}/library.json"))

def session():
    """(state, position in seconds, title) of acomusic's media session, as the lock screen sees it.

    `WAITS` is Android's PLAYING with a clock that stands still.
    """
    s = text("dumpsys media_session; echo; cat /proc/uptime")
    s, _, up = s.rpartition("\n\n")
    part = s[s.find("acomusic " + APP):] if "acomusic " + APP in s else ""
    m = re.search(r"state=PlaybackState \{state=(\w+)\(?(\d)?\)?, position=(\d+).*?speed=([\d.]+), updated=(\d+)", part)
    if not m: return None, 0.0, ""
    t = re.search(r"description=(.*?), ", part)
    at = int(m[3]) / 1000
    if m[1] == "PLAYING": at += float(m[4]) * (float(up.split()[0]) - int(m[5]) / 1000)
    return "WAITS" if m[1] == "PLAYING" and float(m[4]) == 0 else m[1], at, t[1] if t else ""

def sounding():
    """Whether Android's mixer has a running track from the app."""
    pid = text(f"pidof {APP}").strip()
    return bool(pid) and re.search(rf"^\s*\d+\s+yes\s+{pid}\b", text("dumpsys media.audio_flinger"), re.M) is not None

def playing(title=None):
    s = session()
    return s[0] == "PLAYING" and (title is None or s[2].startswith(title)) and sounding()

def seek(part):
    """Drags along the big player's position line."""
    x0, y0, x1, y1 = BIG["Position"]
    y, x = (y0 + y1) // 2, int(x0 + (x1 - x0) * part)
    sh(f"input swipe {x0 + 20} {y} {x} {y} 250")

def fresh(queue="", at=0, repeat="off", heard=(), kept=(), searches=(), stocked=True, tune=None):
    """Closes the app, puts the prepared library in and opens it, with that album paused in the player.

    `heard` fills the history with these songs, the first on top. `kept` are songs to have offline. Without
    `stocked` there are no albums. `tune` is semitones and percent.
    """
    songs = json.load(open(f"{ROOT}/app/fixtures/songs.json"))
    albums = {"Modal Soul": ["Modal Soul", ""],
              "Champloo": ["samurai champloo music record departure", "samurai champloo music record impression"]}
    albums = {t: [s for s in songs if s["album"] in a] for t, a in albums.items()}
    albums["Long"] = [s for s in json.load(open(f"{ROOT}/app/fixtures/marathon.json")) if s["secs"] > 2400]
    albums["Two"] = [next(s for s in songs if s["title"] == t) for t in ("dead season", "nujabes")]
    plays = [{"song": next(s for s in songs if s["title"] == t), "at_ms": 0} for t in heard]
    if not stocked: albums = {}
    lib = {"queue": {"songs": albums.get(queue, []), "at": at if queue else None, "repeat": repeat}, "next_id": 9,
           "kept": [s for s in songs if s["title"] in kept], "searches": list(searches),
           "tune": dict(zip(("semitones", "percent"), tune or map(int, os.environ.get("ACOMUSIC_TUNE", "0,100").split(",")))),
           "albums": [{"id": i + 1, "title": t, "songs": s} for i, (t, s) in enumerate(albums.items())]}
    sh(f"am force-stop {APP}; run-as {APP} mkdir -p {DATA}")
    for name, what in ("library", lib), ("history", plays):
        packed = base64.b64encode(json.dumps(what).encode()).decode()
        sh(f"echo {packed} | base64 -d | run-as {APP} sh -c 'cat > {DATA}/{name}.json'")
    launch()

def launch():
    sh(f"input keyevent KEYCODE_WAKEUP; wm dismiss-keyguard; am start -W -n {APP}/.Screen")
    # The first screen can take longer than Android says. A tap before the tab bar is there gets lost.
    until("the tab bar", lambda: colours((0, 2200, 1080, 2300)) > 3)
    time.sleep(0.3)

def connect():
    """One connection for everything, so each command doesn't have to log in again."""
    line = subprocess.Popen([*SSH[:-1], "-NM", "-o", "ServerAliveInterval=5", HOST],
                            stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    until("the connection", lambda: subprocess.run([*SSH[:-1], "-O", "check", HOST], capture_output=True).returncode == 0)
    return line

# Where the buttons are, learned once while nothing plays.
SMALL, BIG = {}, {}

def learn():
    fresh("Champloo")
    SMALL.update(see("Library"))
    press(SMALL["Now playing"])
    BIG.update(see("Close"))

def start(album="Champloo", title="mystline", big=True, at=0, repeat="off"):
    """One song of an album, playing."""
    fresh(album, at, repeat)
    if big: press(SMALL["Now playing"]); time.sleep(0.7)
    press((BIG if big else SMALL)["Play"])
    until("sound", lambda: playing(title), 15)


def play_from_library():
    fresh()
    press(SMALL["Library"])
    tap("Champloo")
    tap("Play album")
    until("sound", lambda: playing("mystline"), 15)
    time.sleep(1)
    shot("20-album-playing")
    assert library()["queue"]["at"] == 0
    press(SMALL["Now playing"])
    time.sleep(1.5)
    shot("21-now-playing")
    assert colours((200, 700, 900, 1400)) > 100, "no cover"

def near_the_end(secs):
    """Jumps there in a song this long, with a moment left to look."""
    seek(1 - 2.6 / secs)
    until("the jump", lambda: session()[1] > secs * 0.9)

def an_album_changes_while_it_plays():
    """Starts on the last of two songs, adds a third, goes round, takes two out and deletes the album. Where to tap is
    learned before the music starts. The other tests add more songs than one."""
    sh(f"run-as {APP} rm -rf {DATA}/songs")
    # The song that will play is on top of the history already, so playing it moves no row.
    fresh(heard=["nujabes", "Hommage à Nujabes"])
    where = lambda screen, name: next(b for n, b in screen if n.startswith(name))
    press(SMALL["History"])
    plus = [b for n, b in see("Add to album") if n == "Add to album"][1]
    press(plus)
    pick = where(see("Two"), "Two")
    key("BACK"); gone()
    press(SMALL["Library"])
    tile = where(see("Two"), "Two")
    press(tile)
    album = see("Play album")
    press(where(album, "nujabes"))
    until("the last song", lambda: playing("nujabes"), 15)

    press(SMALL["History"]); time.sleep(0.5)
    press(plus); time.sleep(0.5)
    before, began = session(), time.time()
    press(pick); time.sleep(0.5)
    after, took = session(), time.time() - began
    key("BACK"); gone()
    assert after[0] == "PLAYING" and after[2] == before[2] and sounding(), (before, after)
    assert abs(after[1] - before[1] - took) < 1.5, f"the song jumped: {before} {after} in {took:.1f} s"
    titles = lambda: [s["title"].split()[0] for s in library()["queue"]["songs"]]
    assert titles() == ["dead", "nujabes", "Hommage"], titles()
    until("the new song to be here ahead of time", lambda: folder().count(".m4a") > 1, 20)
    press(SMALL["Now playing"]); time.sleep(0.7)
    near_the_end(159)
    until("the new song", lambda: playing("Hommage"), 20)
    press(BIG["Repeat"])
    near_the_end(152)
    until("the first of the album", lambda: playing("dead season"), 20)
    shot("40-went-round")

    # Out go the song after this one, then this one, which plays on.
    press(BIG["Close"]); gone()
    press(SMALL["Library"]); time.sleep(0.5); press(tile); time.sleep(0.7)
    for box in [b for n, b in album if n == "Remove"][::-1]:
        press(box); time.sleep(0.7)
        assert playing("dead season"), session()
    assert titles() == ["dead", "Hommage"], titles()
    shot("41-taken-out")
    press(SMALL["Now playing"]); time.sleep(0.7)
    near_the_end(88)
    until("the next one still there", lambda: playing("Hommage"), 20)
    assert titles() == ["Hommage"], titles()
    # Deleting the album: this song plays to its end and nothing follows.
    press(BIG["Close"]); gone()
    trash = where(album, "Delete album")
    press(trash); time.sleep(0.7); press(trash); time.sleep(0.7)
    assert playing("Hommage") and "Two" not in [a["title"] for a in library()["albums"]]
    press(SMALL["Now playing"]); time.sleep(0.7)
    near_the_end(152)
    until("the end", lambda: session()[0] == "PAUSED" and not sounding(), 15)

def paused_stays_paused():
    start()
    seek(0.5)
    until("the jump", lambda: session()[1] > 100)
    press(BIG["Play"])
    until("pause", lambda: session()[0] == "PAUSED" and not sounding())
    at = session()[1]
    key("HOME")
    time.sleep(3)
    assert not sounding(), "started by itself in the background"
    launch()
    assert not sounding(), "started by itself on coming back"
    press(BIG["Play"])
    until("sound from the same place", lambda: playing("mystline") and abs(session()[1] - at) < 5)

def online(on):
    sh("svc wifi " + ("enable" if on else "disable") + "; svc data " + ("enable" if on else "disable"))

def network_lost_and_back():
    sh(f"run-as {APP} rm -rf {DATA}/songs")
    start()
    until("the next song to be here already", lambda: folder().count(".m4a") == 2, 20)
    try:
        online(False)
        time.sleep(1)
        press(BIG["Next"])
        until("the next song without network", lambda: playing("silver morning"))
        press(BIG["Next"])
        time.sleep(4)
        shot("26-no-network")
        assert not sounding()
    finally: online(True)
    until("sound by itself after the network is back", lambda: playing("1st samurai"), 45)

def ends_and_replays_many_times():
    """Rune#11947: a player that ended could stay silent after a replay, about 1 time in 30. It gets a
    successor now, so three rounds are enough to see that. After the last end the app must be quiet."""
    start(at=3, title="dead season")
    for i in range(3):
        near_the_end(88)
        until(f"end {i}", lambda: session()[0] == "PAUSED" and not sounding(), 15)
        if i == 0:
            time.sleep(2)
            assert session()[0] == "PAUSED" and not sounding(), "started again by itself"
        press(BIG["Play"])
        until(f"replay {i}", lambda: playing("dead season") and 0.3 < session()[1] < 60, 15)
    near_the_end(88)
    until("the last end", lambda: session()[0] == "PAUSED" and not sounding(), 15)
    key("HOME")
    time.sleep(2)
    ticks = lambda: sum(int(x) for x in text(f"cat /proc/$(pidof {APP})/stat").rsplit(")", 1)[1].split()[11:13])
    before = ticks()
    time.sleep(5)
    used = (ticks() - before) / 5
    print(f"    {used:.1f}% of a core after the last song")
    assert used < 5

def network_lost_mid_song():
    sh(f"run-as {APP} rm -rf {DATA}/songs")
    start("Long", "Four Seasons")
    until("two minutes of it", lambda: re.search(r" [2-9]\d{6} .*\.part|\d{8} .*\.part", folder()))
    try:
        online(False)
        seek(0.8)
        until("silence, unless the whole song was here already", lambda: not sounding())
        seek(0.04)
        until("music again from the part that is here", lambda: playing("Four Seasons") and session()[1] < 200)
        seek(0.4)
        time.sleep(4)
    finally: online(True)
    until("sound by itself after the network is back", lambda: playing("Four Seasons") and session()[1] > 800, 60)

def rests_after_a_long_outage():
    """The phone must be free to sleep, and nothing starts by itself later. The app waits 5 minutes before it
    pauses; builds with ACOMUSIC_OPEN wait 45 s."""
    sh(f"run-as {APP} rm -rf {DATA}/songs")
    start("Long", "Four Seasons")
    try:
        online(False)
        seek(0.8)
        key("HOME")
        awake = lambda: "acomusic:sound" in text("dumpsys power | grep -A20 'Wake Locks'")
        time.sleep(5)
        assert session()[0] == "WAITS" and awake(), session()
        until("a pause", lambda: session()[0] == "PAUSED" and not awake(), 90)
        time.sleep(3)
    finally: online(True)
    time.sleep(3)
    assert session()[0] == "PAUSED" and not sounding()
    launch()
    before = folder()
    press(BIG["Play"])
    # Not after the minute between two tries.
    time.sleep(8)
    assert folder() != before, "nothing is being fetched"
    until("music from there", lambda: playing("Four Seasons") and session()[1] > 1500, 60)
    assert session()[0] == "PLAYING"

def rests_when_the_next_song_never_comes():
    sh(f"run-as {APP} rm -rf {DATA}/songs")
    start()
    until("the next song to be here already", lambda: folder().count(".m4a") == 2, 20)
    try:
        online(False)
        press(BIG["Next"]); time.sleep(1); press(BIG["Next"])
        key("HOME")
        until("a wait", lambda: session()[0] == "WAITS" and session()[2].startswith("1st samurai"))
        until("a pause", lambda: session()[0] == "PAUSED", 90)
        assert "acomusic:sound" not in text("dumpsys power | grep -A20 'Wake Locks'")
    finally: online(True)
    time.sleep(3)
    key("MEDIA_PLAY")
    until("music", lambda: playing("1st samurai"))

def the_lock_screen_clock_stops_while_waiting():
    sh(f"run-as {APP} rm -rf {DATA}/songs")
    start("Long", "Four Seasons")
    try:
        online(False)
        seek(0.4)
        key("HOME")
        until("a wait", lambda: session()[0] == "WAITS")
        time.sleep(5)
        a, b = session()[1], (time.sleep(3), session()[1])[1]
        assert abs(a - b) < 1, f"the clock runs without sound: {a} {b}"
        key("MEDIA_PLAY_PAUSE")
        until("a pause while waiting", lambda: session()[0] == "PAUSED")
        key("MEDIA_PLAY_PAUSE")
        until("a wait again", lambda: session()[0] == "WAITS", 3)
        assert abs(session()[1] - a) < 2, f"another place: {a} {session()[1]}"
    finally: online(True)
    until("music", lambda: playing("Four Seasons") and session()[0] == "PLAYING", 45)
    assert -1 < session()[1] - b < 20, f"{b} then {session()[1]}"

def next_song_with_the_screen_off():
    start()
    near_the_end(291)
    key("SLEEP")
    until("the screen to go off", lambda: "Asleep" in text("dumpsys power | grep mWakefulness="))
    until("the next song", lambda: playing("silver morning"), 25)
    assert "Asleep" in text("dumpsys power | grep mWakefulness=")
    before = session()[1]
    time.sleep(3)
    assert session()[1] > before + 2 and sounding(), "stopped again"
    assert library()["queue"]["at"] == 1

def lock_screen_buttons():
    start(big=False)
    key("HOME")
    time.sleep(3)
    assert playing("mystline"), session()
    sh("cmd statusbar expand-notifications")
    time.sleep(1.5)
    shot("22-notification")
    # This closes the shade.
    key("HOME")
    key("MEDIA_NEXT")
    until("next", lambda: playing("silver morning"), 20)
    key("MEDIA_PAUSE")
    until("pause", lambda: session()[0] == "PAUSED" and not sounding())
    key("MEDIA_PLAY")
    until("play", lambda: playing("silver morning"))
    key("MEDIA_PREVIOUS")
    until("back to the start or the song before", lambda: playing() and session()[1] < 5)

def goes(pace, title="dead season"):
    """The lock screen's clock runs that fast. It changes when the new speed is heard."""
    a, began = session()[1], time.time()
    time.sleep(2)
    b, ended = session()[1], time.time()
    return playing(title) and abs((b - a) / (ended - began) - pace) < 0.15

def repeat_one_at_another_pitch_and_speed():
    """Repeats a song as it is, then changes both while it plays, one with a slider and one typed, repeats it like that,
    and goes back to normal."""
    fresh("Two", repeat="one")
    press(SMALL["Now playing"]); time.sleep(0.7)
    press(BIG["Pitch and speed"])
    page = dict(see("Speed"))
    pitch, speed = (max((b for n, b in page.items() if n.startswith(name)), key=lambda b: b[2] - b[0]) for name in ("Pitch", "Speed"))
    exact = next(b for n, b in page.items() if n.startswith("Speed") and "exact" in n)
    def drag(box, part):
        x0, y0, x1, y1 = box
        # Not quite to the edge, where a finger would miss.
        y, x = (y0 + y1) // 2, int(x0 + (x1 - x0) * (0.022 + 0.956 * part))
        sh(f"input swipe {(x0 + x1) // 2} {y} {x} {y} 250")
    def again():
        near_the_end(88)
        until("the start again", lambda: playing("dead season") and session()[1] < 10, 15)

    press(BIG["Play"])
    until("sound", lambda: playing("dead season"), 15)
    again()
    before, began = session()[1], time.time()
    drag(pitch, 1.0)
    until("the pitch", lambda: library()["tune"] == {"semitones": 7, "percent": 100})
    time.sleep(1.5)
    after, took = session()[1], time.time() - began
    assert playing("dead season") and abs(after - before - took) < 0.5, f"lost its place: {before} {after} in {took:.1f} s"
    # Typed on the phone's keyboard, which an emulator hides unless told.
    sh("settings put secure show_ime_with_hard_keyboard 1")
    press(exact); time.sleep(1.5)
    shot("27-exact-speed")
    sh("input text 1.5"); key("ENTER")
    until("1.5 times as fast", lambda: goes(1.5))
    shot("26-pitch-and-speed")
    again()
    assert goes(1.5), "another speed after the start"
    drag(pitch, 0.5)
    drag(speed, 1 / 3)
    until("normal speed", lambda: goes(1.0))
    assert library()["tune"] == {"semitones": 0, "percent": 100}

def lyrics_pitch_and_speed_go_along():
    """With the lyrics open and both changed, the song is changed in every way that needs no search."""
    # One line early in each song.
    line = {"Feather": "Reading through the daily news", "sea of cloud": "No lyrics for this song", "Thank you": "Almost to Japan",
            "Music is mine": "Because we don't know what we are", "nujabes": "Et j'suis pas"}
    def goes_along(title, change):
        change()
        until(f"sound of {title}", lambda: playing(title), 15)
        until(f"{title} at the same speed", lambda: goes(1.25, title), 12)
        key("MEDIA_PAUSE")
        until(f"the words of {title}", lambda: any(n.startswith(line[title]) for n in names()), 6)
    def pick(*steps):
        """On a page, with the big player closed in between."""
        press(BIG["Close"]); gone()
        for step in steps: press(step) if isinstance(step, list) else tap(step)
        time.sleep(0.5)
        press(SMALL["Now playing"])
    fresh("Modal Soul", heard=["nujabes"], kept=["Thank you (feat. Apani B)"], tune=(3, 125))
    press(SMALL["Now playing"]); time.sleep(0.7)
    press(BIG["Lyrics"])
    goes_along("Feather", lambda: press(BIG["Play"]))
    shot("23-lyrics")
    goes_along("sea of cloud", lambda: key("MEDIA_NEXT"))
    goes_along("Feather", lambda: key("MEDIA_PREVIOUS"))
    until("a song on the phone", lambda: ".lyrics" in folder(), 40)
    goes_along("Thank you", lambda: pick(SMALL["Library"], "Offline", "Thank you (feat. Apani B)"))
    goes_along("nujabes", lambda: pick(SMALL["History"], "nujabes"))
    goes_along("Music is mine", lambda: pick(SMALL["Library"], "Modal Soul", "Music is mine"))
    def from_the_queue():
        press(BIG["Queue"]); tap("Thank you (feat. Apani B)"); press(BIG["Lyrics"])
    goes_along("Thank you", from_the_queue)
    assert library()["tune"] == {"semitones": 3, "percent": 125}

def back_closes_one_thing_at_a_time():
    # The edge swipe sends the same Back. The emulator has the swipe itself switched off.
    fresh("Champloo")
    press(SMALL["Library"])
    tap("Modal Soul")
    until("the album", lambda: find("Play album"))
    press(SMALL["Now playing"])
    until("the big player", lambda: find("Close"))
    key("BACK")
    until("the album again", lambda: find("Play album"))
    key("BACK")
    until("the library", lambda: find("New album"))

def nothing_behind_the_player_or_the_sheet_can_be_reached():
    """Taps, holds and swipes on what the page has where the big player and the "Add to" sheet are empty."""
    fresh("Champloo", heard=["Feathers", "sea of cloud", "nujabes", "dead season", "mystline", "silver morning"] * 2)
    press(SMALL["History"])
    page = see("Add to album")
    plus = next(b for n, b in page if n == "Add to album")
    before, plays = library(), lambda: text(f"run-as {APP} cat {DATA}/history.json")
    heard = plays()
    def untouched(what):
        now = library()
        changed = {k: (before.get(k), now.get(k)) for k in {*before, *now} if before.get(k) != now.get(k)}
        assert not changed and plays() == heard and session()[0] != "PLAYING", f"{what} reached the page: {changed or session()}"
    press(SMALL["Now playing"]); time.sleep(0.7)
    for side in None, "Lyrics", "Queue", "Pitch and speed":
        if side: press(BIG[side]); time.sleep(0.7)
        found = see("Close")
        own = [x for x in found if x not in page]
        free = [(x, y) for x, y in ((x0 + (x1 - x0) * i // 6, (y0 + y1) // 2) for _, (x0, y0, x1, y1) in page for i in range(1, 6))
                if not any(a <= x < c and b <= y < d for _, (a, b, c, d) in own)]
        assert len(free) > 5, free
        for x, y in free[::max(1, len(free) // 8)]: sh(f"input tap {x} {y}")
        x, y = free[len(free) // 2]
        sh(f"input swipe {x} {y} {x} {y} 700; input swipe {x} {y} {x} {y // 2} 200")
        time.sleep(0.5)
        untouched(f"a tap behind {side or 'the cover'}")
        behind = [n for n, _ in found if n in ("Search history", "Library", "History", "Now playing")]
        assert not behind, f"a screen reader still finds {behind} behind {side or 'the cover'}"
        shot(f"60-behind-{side}")
    key("BACK"); time.sleep(0.7)
    assert list(nodes()) == page, "another page, or scrolled"

    # The first tap closes the sheet, and the second must not play the song under it.
    press(plus)
    assert not [n for n, _ in see("Add to") if n in ("Search history", "Library", "History", "Now playing")]
    x0, y0, x1, y1 = plus
    x, y = x0 - (x1 - x0) * 2, (y0 + y1) // 2
    sh(f"input tap {x} {y} & sleep 0.15; input tap {x} {y}; wait")
    until("the page without the sheet", lambda: not find("Add to"))
    time.sleep(1)
    untouched("the second half of a double tap beside the sheet")
    # And after that everything answers again.
    press(next(b for n, b in page if n.startswith("Feather")))
    until("the song", lambda: library()["queue"]["songs"][0]["title"].startswith("Feather"))
    key("MEDIA_PAUSE")

def blank_pages():
    """What someone sees while there is nothing to show yet, with pictures, light and dark.
    "No songs found" isn't among them: YouTube finds something for any word."""
    def see(name, words):
        until(words, lambda: find(words), 25)
        both(f"blank-{name}")
    fresh(stocked=False)
    see("search", "Find a song")
    press(SMALL["Library"])
    see("library", "No albums yet")
    tap("New album")
    see("album", "No songs yet")
    tap("New album")
    key("MOVE_END")
    sh("input keyevent" + " KEYCODE_DEL" * len("New album"))
    see("album-untitled", "Album title")
    key("BACK")    # the keyboard
    tap("Find songs")
    try:
        online(False)
        tap("Search songs")
        sh("input text nujabes")
        key("ENTER")
        see("search-failed", "Can't reach YouTube")
        assert library()["searches"] == [], "only searches that found something"
    finally: online(True)
    press(SMALL["History"])
    see("history", "Nothing played yet")
    fresh(stocked=False, kept=["dead season"], searches=["nujabes feather", "samurai champloo", "florin"])
    see("recent", "samurai champloo")
    press(SMALL["Library"])
    tap("Offline")
    tap("Remove")
    see("offline", "Nothing offline")
    fresh(heard=["mystline"])
    press(SMALL["Library"])
    see("library-stocked", "New album")
    press(SMALL["History"])
    tap("Search history")
    sh("input text qwxzk")
    see("history-none", "No matches")
    tap("Clear")
    key("BACK")
    tap("Add to album")
    see("add", "Add to")
    key("BACK"); gone()
    tap("mystline")
    until("sound", lambda: playing("mystline"), 20)
    key("MEDIA_PAUSE")
    press(SMALL["Now playing"])
    tap("Queue")
    see("queue-one", "Press + on any song to add it here.")
    try:
        online(False)
        tap("Lyrics")
        see("lyrics-failed", "Can't reach YouTube")
    finally: online(True)
    time.sleep(3)
    tap("Try again")
    see("lyrics", "No lyrics for this song")

def turning_the_phone():
    start()
    sh("settings put system accelerometer_rotation 0; settings put system user_rotation 1")
    try:
        time.sleep(2.5)
        shot("24-turned")
        assert playing("mystline"), session()
    finally:
        sh("settings put system user_rotation 0")
    time.sleep(2)
    assert playing("mystline")

def comes_back_after_being_killed():
    start(big=False)
    sh(f"am force-stop {APP}")
    assert not sounding()
    launch()
    until("the player bar", lambda: find("Now playing"))
    shot("25-reopened")
    assert len(library()["queue"]["songs"]) == 4
    press(SMALL["Play"])
    until("sound", lambda: playing("mystline"), 20)

def pauses_for_a_phone_call():
    start()
    time.sleep(2)
    emu("gsm call 5551234")
    try: until("a pause", lambda: session()[0] == "PAUSED" and not sounding())
    finally: emu("gsm cancel 5551234")
    until("the song going on", lambda: playing("mystline"))
    # Android's call banner takes every tap until it is gone, also those of the next case.
    time.sleep(3)

def folder(): return text(f"run-as {APP} ls -l {DATA}/songs")

def kept(): return [s["title"] for s in library().get("kept", [])]

def keep_songs_while_the_offline_page_plays():
    """Keeps an album, plays it without network and keeps a fifth song meanwhile. That can't come, so the music goes
    round without it. With the network back it arrives. A whole album joins while it plays and is let go again. Where
    to tap is learned before the music starts."""
    fresh(heard=["nujabes"])
    sh(f"run-as {APP} rm -rf {DATA}/songs")
    press(SMALL["History"])
    plus = until("the history", lambda: find("Add to album"))
    press(plus)
    pick = until("the sheet", lambda: find("Offline"))
    key("BACK"); gone()
    press(SMALL["Library"])
    tap("Champloo")
    whole = until("the album", lambda: find("Keep offline"))
    press(whole)
    until("four songs", lambda: folder().count(".lyrics") == 4, 60)
    shot("30-album-kept")

    def unnoticed(tap_here):
        """Taps, and the music plays on as if nothing happened."""
        before, began = session(), time.time()
        press(tap_here); time.sleep(0.5)
        after, took = session(), time.time() - began
        assert after[0] == "PLAYING" and after[2] == before[2] and sounding(), (before, after)
        assert abs(after[1] - before[1] - took) < 1.5, f"the song jumped: {before} {after} in {took:.1f} s"
    waiting = lambda: [s["title"].split()[0] for s in library()["queue"]["songs"]]
    def screen(*taps):
        for box in taps: press(box); time.sleep(0.7)

    try:
        online(False)
        sh(f"am force-stop {APP}")
        launch()
        shot("31-library-offline")
        press(SMALL["Library"])
        tiles = dict(see("Offline"))
        press(tiles["Offline"])
        page = see("Play all")
        shot("32-offline")
        where = lambda name: next(b for n, b in page if n.startswith(name))
        press(where("dead season"))
        until("sound without network", lambda: playing("dead season"), 6)
        screen(SMALL["History"], plus)
        unnoticed(pick)
        key("BACK"); gone()
        assert waiting() == ["mystline", "silver", "1st", "dead", "nujabes"], waiting()
        screen(SMALL["Library"], tiles["Offline"])
        see("Play all")
        shot("33-kept-without-network")
        press(SMALL["Now playing"])
        time.sleep(1.5)
        assert colours((200, 700, 900, 1400)) > 100, "no cover without network"
        press(BIG["Repeat"])
        near_the_end(88)
        until("the first song, because the new one can't come", lambda: playing("mystline"), 20)
    finally: online(True)

    press(BIG["Close"]); gone()
    # After a long outage test builds try once a minute. Pressing something makes them try at once, but Android needs a
    # few seconds to be back.
    def arrived():
        press(where("Play all")); time.sleep(4)
        return folder().count(".lyrics") == 5
    until("the fifth song to arrive", arrived, 75)
    press(where("Play all"))
    until("the first song", lambda: playing("mystline") and session()[1] < 2.5)
    key("MEDIA_PREVIOUS")
    until("the fifth song", lambda: playing("nujabes"))
    screen(SMALL["Library"], tiles["Modal Soul"])
    unnoticed(whole)
    assert len(waiting()) == 10 and waiting()[5] == "Feather", waiting()
    press(SMALL["Now playing"]); time.sleep(0.7)
    near_the_end(159)
    until("the first song of the album", lambda: playing("Feather"), 20)
    # Out go the first song on the page, then the whole album with the current song in it.
    press(BIG["Close"]); gone()
    screen(SMALL["Library"], tiles["Offline"])
    unnoticed(where("Remove"))
    screen(SMALL["Library"], tiles["Modal Soul"])
    unnoticed(whole)
    assert waiting() == ["silver", "1st", "dead", "nujabes", "Feather"], waiting()
    shot("34-let-go")
    press(SMALL["Now playing"]); time.sleep(0.7)
    near_the_end(175)
    until("the first song still there", lambda: playing("silver morning"), 20)
    assert len(waiting()) == 4, waiting()
    key("MEDIA_PAUSE")

def saving_goes_on_after_home():
    fresh()
    sh(f"run-as {APP} rm -rf {DATA}/songs")
    press(SMALL["Library"])
    tap("Two")
    tap("Keep offline")
    until("the service", lambda: ".Saving" in text(f"dumpsys activity services {APP}"))
    key("HOME")
    key("SLEEP")
    assert folder().count(".lyrics") < 2, "all songs were here before the app was left"
    until("both songs with the screen off", lambda: folder().count(".lyrics") == 2, 60)
    until("the service to stop", lambda: ".Saving" not in text(f"dumpsys activity services {APP}"))
    sh("input keyevent KEYCODE_WAKEUP")

def saving_survives_a_kill_and_a_lost_network():
    fresh()
    sh(f"run-as {APP} rm -rf {DATA}/songs")
    press(SMALL["Library"])
    tap("Two")
    tap("Keep offline")
    try:
        until("a first song", lambda: ".m4a" in folder(), 40)
        online(False)
        time.sleep(3)
        have = folder()
        assert have.count(".m4a") == 1, "all songs were here before the network went"
        sh(f"am force-stop {APP}")
        launch()
        time.sleep(3)
        assert len(folder().split("\n")) >= len(have.split("\n")), "lost files"
    finally: online(True)
    until("the rest", lambda: folder().count(".lyrics") == 2, 60)
    assert ".part" not in folder(), folder()

def letting_go_deletes():
    fresh()
    sh(f"run-as {APP} rm -rf {DATA}/songs")
    press(SMALL["Library"])
    tap("Champloo")
    whole = until("the album", lambda: find("Keep offline"))
    press(whole)
    until("a song on its way", lambda: ".part" in folder(), 20)
    press(whole)
    time.sleep(3)
    assert kept() == [] and ".lyrics" not in folder() and ".m4a" not in folder(), folder()

def albums_move_to_a_fresh_install():
    """Out through Android's save screen and, in an app without any data, back in through its file list."""
    file = "/sdcard/Download/acomusic-albums.json"
    sh(f"rm -f /sdcard/Download/acomusic-albums*; content call --uri content://media --method scan_volume --arg external_primary")
    fresh()
    press(SMALL["Library"])
    tap("Export albums")
    tap("Select all")
    until("four ticks", lambda: find("4 albums"))
    shot("50-export")
    tap("Export")
    tap(until("Android's save button", lambda: [n for n in names() if n.lower() == "save"])[0])
    until("the library again", lambda: find("New album"))
    until("the file", lambda: '"version": 1' in text(f"cat {file}"))
    out = library()["albums"]
    made = text(f"cat {file}")
    with open(f"{SHOTS}/acomusic-albums.json", "w") as f: f.write(made)
    assert [a["title"] for a in json.loads(made)["albums"]] == [a["title"] for a in out]

    sh(f"pm clear {APP}")
    launch()
    press(SMALL["Library"])
    until("an empty library", lambda: find("New album") and not find("Two"))
    tap("Import albums")
    listed = until("Android's file list", lambda: find("acomusic-albums.json"))
    shot("51-import")
    press(listed)
    until("the albums", lambda: find("Two"))
    shot("52-imported")
    strip = lambda albums: [(a["title"], a["songs"]) for a in albums]
    assert strip(library()["albums"]) == strip(out), library()["albums"]

def find_a_song_and_keep_it():
    """A first run of the app: search for real, play, keep the song in a new album, play the album.

    Works on the shipping APK too. Google blocks an address that asks too often, so not in a loop.
    """
    sh(f"pm clear {APP}")
    launch()
    tap("Search songs")
    sh("input text nujabes%sfeather")
    key("ENTER")
    until("results", lambda: find("Add to album"), 20)
    rows = names()
    print("    results:", [n for n in rows if n != "Add to album"][2:6])
    tap(rows[rows.index("Add to album") - 1])
    until("sound", lambda: playing(), 20)
    title = session()[2]
    time.sleep(2)
    both("search")
    key("MEDIA_PAUSE")
    tap("Add to album")
    tap("New album")
    key("BACK"); gone()
    press(SMALL["Library"])
    tap(until("the new album", lambda: [n for n in names() if n not in SMALL and n != "New album"])[0])
    until("the album", lambda: find("Play album"))
    songs = names()
    print("    the new album:", songs)
    assert songs.count("Remove") == 1 and title in songs
    sh(f"am force-stop {APP}")
    launch()
    press(SMALL["Library"])
    tap(songs[1])
    tap("Play album")
    until("sound", lambda: playing(title), 20)

def pictures():
    """README pictures with a song really playing. No search."""
    fresh()
    press(SMALL["Library"])
    tap("Modal Soul")
    tap("Play album")
    until("sound", lambda: playing("Feather"), 20)
    time.sleep(1.5)
    both("album")
    tap("Keep offline")
    until("the album offline", lambda: folder().count(".lyrics") == 5, 60)
    key("BACK")
    time.sleep(0.7)
    both("library")
    tap(until("the offline page", lambda: [n for n in names() if n.startswith("Offline")])[0])
    time.sleep(1)
    both("offline")
    press(SMALL["Library"])
    tap("Export albums")
    tap("Modal Soul")
    tap("Two")
    time.sleep(0.7)
    both("export")
    press(SMALL["Now playing"])
    time.sleep(1)
    seek(0.3)
    time.sleep(1.5)
    both("now-playing")
    press(BIG["Lyrics"])
    time.sleep(4)
    both("lyrics")
    os.environ["ACOMUSIC_TUNE"] = "-3,125"
    start("Modal Soul", "Feather")
    press(BIG["Pitch and speed"])
    time.sleep(1.5)
    both("tune")

ASKED = [find_a_song_and_keep_it, pictures, blank_pages, rests_after_a_long_outage, rests_when_the_next_song_never_comes]
# The long ones first, so neither emulator is left with one at the end.
CASES = [an_album_changes_while_it_plays, keep_songs_while_the_offline_page_plays, albums_move_to_a_fresh_install, network_lost_mid_song,
         ends_and_replays_many_times, repeat_one_at_another_pitch_and_speed, network_lost_and_back, saving_survives_a_kill_and_a_lost_network,
         the_lock_screen_clock_stops_while_waiting, next_song_with_the_screen_off, saving_goes_on_after_home, lyrics_pitch_and_speed_go_along,
         nothing_behind_the_player_or_the_sheet_can_be_reached, back_closes_one_thing_at_a_time, play_from_library, paused_stays_paused, letting_go_deletes,
         pauses_for_a_phone_call, turning_the_phone, comes_back_after_being_killed,
         lock_screen_buttons]

def work(todo, at, bad):
    """Takes the next case until there are none. `at` and `bad` are shared with the other emulator."""
    line = connect()
    sh("logcat -c")
    learn()
    while True:
        with at: i = at.value; at.value += 1
        if i >= len(todo): break
        case, began = globals()[todo[i]], time.time()
        try: case(); result = "pass"
        except AssertionError as e:
            with bad: bad.value += 1
            result = f"FAIL {e}"
            shot(f"fail-{case.__name__}")
        print(f"{case.__name__:34} {result}  ({time.time() - began:.0f} s)", flush=True)
    online(True)
    # Commands can be slow on a busy computer, so a real freeze or crash is looked up here.
    trouble = re.findall(rf"^.*(?:ANR in {APP}|FATAL EXCEPTION|Process {APP} .* has died).*$", text("logcat -d"), re.M)
    if trouble:
        with bad: bad.value += 1
        print("FAIL froze or crashed:", *trouble[-5:], sep="\n  ")
    line.terminate()

if __name__ == "__main__":
    os.makedirs(SHOTS, exist_ok=True)
    os.makedirs(f"{WORK}/scratch", exist_ok=True)
    todo, began = sys.argv[1:] or [c.__name__ for c in CASES], time.time()
    new = multiprocessing.get_context("spawn")
    at, bad, workers = new.Value("i", 0), new.Value("i", 0), []
    for port in PORTS:
        os.environ[VAR] = port
        workers.append(new.Process(target=work, args=(todo, at, bad)))
        workers[-1].start()
    for w in workers:
        w.join()
        if w.exitcode: bad.value += 1; print("FAIL one emulator's cases broke off")
    print(f"{len(todo)} cases, {bad.value} failed, {time.time() - began:.0f} s")
    sys.exit(bad.value)
