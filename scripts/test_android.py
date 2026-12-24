#!/usr/bin/env python3
"""Uses the real app in the Android emulator with real taps and checks what it does.

Buttons are found by the names a screen reader gets. Playback is checked in Android's own media session
and audio mixer. The songs are real, put in library.json beforehand, so YouTube's search is left alone.
The one case that does search, find_a_song_and_keep_it, only runs when named.

  scripts/android-emu.sh; ACOMUSIC_OPEN=1 scripts/build-android.sh --install; scripts/test_android.py [case ...]

Cases share one emulator, so they run one after another. ACOMUSIC_EMU_PORT=5582,5592 deals them out over two.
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

def tap(name):
    press(until(f"{name!r} on screen", lambda: find(name)))

def press(box):
    x0, y0, x1, y1 = box
    sh(f"input tap {(x0 + x1) // 2} {(y0 + y1) // 2}")

def key(name): sh(f"input keyevent KEYCODE_{name}")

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

def fresh(queue="", at=0, repeat="off", heard=()):
    """Closes the app, puts the prepared library in and opens it, with that album paused in the player.

    `heard` fills the history with these songs, the first on top.
    """
    songs = json.load(open(f"{ROOT}/app/fixtures/songs.json"))
    albums = {"Modal Soul": ["Modal Soul", ""],
              "Champloo": ["samurai champloo music record departure", "samurai champloo music record impression"]}
    albums = {t: [s for s in songs if s["album"] in a] for t, a in albums.items()}
    albums["Long"] = [s for s in json.load(open(f"{ROOT}/app/fixtures/marathon.json")) if s["secs"] > 2400]
    albums["Two"] = [next(s for s in songs if s["title"] == t) for t in ("dead season", "nujabes")]
    plays = [{"song": next(s for s in songs if s["title"] == t), "at_ms": 0} for t in heard]
    lib = {"queue": {"songs": albums.get(queue, []), "at": at if queue else None, "repeat": repeat}, "next_id": 3,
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
    until("the first screen", lambda: find("Library"))
    SMALL.update(nodes())
    press(SMALL["Now playing"])
    until("the big player", lambda: find("Close"))
    BIG.update(nodes())

def start(album="Champloo", title="mystline", big=True, at=0, repeat="off"):
    """One song of an album, playing."""
    fresh(album, at, repeat)
    if big: press(SMALL["Now playing"]); time.sleep(0.7)
    press((BIG if big else SMALL)["Play"])
    until("sound", lambda: playing(title), 15)


def play_from_library():
    fresh()
    tap("Library")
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
    seek(0.97)
    until("the jump", lambda: session()[1] > secs * 0.9)

def next_song_by_itself():
    start()
    near_the_end(291)
    until("the next song", lambda: playing("silver morning"), 25)
    assert session()[1] < 10 and library()["queue"]["at"] == 1

def repeat_one_twice():
    start(at=3, title="dead season", repeat="one")
    for _ in range(2):
        near_the_end(88)
        until("the start again", lambda: playing("dead season") and session()[1] < 10, 15)

def repeat_all_goes_round():
    start(at=3, title="dead season", repeat="all")
    near_the_end(88)
    until("the first song", lambda: playing("mystline"), 20)

def stops_after_the_last_song():
    start(at=3, title="dead season")
    near_the_end(88)
    until("the end", lambda: session()[0] == "PAUSED" and not sounding(), 15)
    time.sleep(2)
    assert session()[0] == "PAUSED" and not sounding(), "started again by itself"
    press(BIG["Play"])
    until("the song again", lambda: playing("dead season") and session()[1] < 10)

# On top of the history first, so that playing it moves no row.
HEARD = ["dead season", "Hommage à Nujabes", "Feather (feat. Cise Starr & Akin Yai)", "sea of cloud", "Far Fowls"]
SECS = {"dead season": 88, "nujabes": 159, "Hommage": 152, "Feather": 176, "sea of cloud": 182, "Far Fowls": 265}

def play_two(row=0):
    """Plays the album "Two" from the library. Returns a function that adds a song of the history to it with real
    taps, the way someone would while listening. The places to tap are learned before, while nothing moves."""
    sh(f"run-as {APP} rm -rf {DATA}/songs")
    fresh(heard=HEARD)
    tap("History")
    until("the history", lambda: find("Add to album"))
    pluses = [b for n, b in nodes() if n == "Add to album"]
    press(pluses[1])
    album = until("the albums", lambda: find("Two"))
    key("BACK")
    tap("Library")
    tap("Two")
    until("the album", lambda: find("Play album"))
    songs = [b for n, b in nodes() if n.startswith(("dead season", "nujabes"))]
    press(songs[row])
    until("sound", lambda: playing(["dead season", "nujabes"][row]), 15)
    # The history learns of a song after five seconds.
    until("six seconds", lambda: session()[1] > 6)
    def add(i, lower=0):
        """`lower` is how many rows came on top since."""
        press(SMALL["History"]); time.sleep(0.7)
        press(pluses[i + lower]); time.sleep(0.7)
        before, began = session(), time.time()
        press(album); time.sleep(0.7)
        after, took = session(), time.time() - began
        shot(f"40-added-{i}")
        key("BACK"); time.sleep(0.7)
        assert after[0] == before[0] == "PLAYING" and after[2] == before[2] and sounding(), (before, after)
        assert abs(after[1] - before[1] - took) < 1.5, f"the song jumped: {before} {after} in {took:.1f} s"
        assert library()["queue"]["songs"][-1]["title"] == HEARD[i], library()["queue"]
    return add

def songs_added_to_the_album_that_plays_join_the_rotation():
    add = play_two()
    for i in 1, 2, 3, 4: add(i)
    press(SMALL["Now playing"]); time.sleep(0.7)
    press(BIG["Repeat"])
    until("repeat all", lambda: library()["queue"]["repeat"] == "all")
    press(BIG["Queue"]); time.sleep(3)
    shot("41-queue")
    order = ["dead season", "nujabes", "Hommage", "Feather", "sea of cloud", "Far Fowls"]
    for now, next_ in zip(order + order[:1], order[1:] + order[:2]):
        near_the_end(SECS[now])
        until(f"{next_} after {now}", lambda: playing(next_) and session()[1] < 20, 30)
        print(f"    {now} ended, {next_} plays")

def a_song_added_during_the_last_one_is_fetched_ahead():
    add = play_two(row=1)
    until("the last song to be here", lambda: folder().count(".m4a") == 1, 20)
    add(1, lower=1)
    until("the new one to be here too", lambda: folder().count(".m4a") == 2, 20)
    try:
        online(False)
        press(SMALL["Now playing"]); time.sleep(0.7)
        near_the_end(159)
        until("the new song without network", lambda: playing("Hommage"), 20)
    finally: online(True)
    # The album is still followed after the app was closed.
    sh(f"am force-stop {APP}")
    launch()
    until("the player bar", lambda: find("Now playing"))
    tap("History")
    rows = until("the history", lambda: [n for n in names() if n in {*HEARD, "nujabes"}])
    press(SMALL["Play"])
    until("sound", lambda: playing("Hommage"), 20)
    add(2, lower=len(rows) - len(HEARD))

def songs_taken_out_while_they_play():
    fresh()
    tap("Library")
    tap("Champloo")
    until("the album", lambda: find("Play album"))
    there = list(nodes())
    remove = [b for n, b in there if n == "Remove"]
    press(next(b for n, b in there if n == "Play album"))
    until("sound", lambda: playing("mystline"), 15)
    # The song after this one, then this one.
    for i in 1, 0:
        press(remove[i]); time.sleep(1)
        assert playing("mystline"), session()
    assert [s["title"] for s in library()["queue"]["songs"]] == ["mystline", "1st samurai", "dead season"]
    shot("42-taken-out")
    press(SMALL["Now playing"]); time.sleep(0.7)
    press(BIG["Repeat"])
    near_the_end(291)
    until("the third song", lambda: playing("1st samurai"), 25)
    near_the_end(193)
    until("the last song", lambda: playing("dead season"), 25)
    near_the_end(88)
    until("not the one that is gone", lambda: playing("1st samurai"), 25)
    # Deleting the album: this song plays to its end and nothing follows.
    press(BIG["Close"]); time.sleep(0.7)
    trash = next(b for n, b in there if n == "Delete album")
    press(trash); time.sleep(1); press(trash); time.sleep(1)
    assert playing("1st samurai") and "Champloo" not in [a["title"] for a in library()["albums"]]
    press(SMALL["Now playing"]); time.sleep(0.7)
    near_the_end(193)
    until("the end", lambda: session()[0] == "PAUSED" and not sounding(), 20)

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
    successor now, so three rounds are enough to see that."""
    start(at=3, title="dead season")
    for i in range(3):
        near_the_end(88)
        until(f"end {i}", lambda: session()[0] == "PAUSED" and not sounding(), 15)
        press(BIG["Play"])
        until(f"replay {i}", lambda: playing("dead season") and 0.3 < session()[1] < 60, 15)

def quiet_after_the_end():
    start(at=3, title="dead season")
    near_the_end(88)
    until("the end", lambda: session()[0] == "PAUSED" and not sounding(), 15)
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
    try:
        online(False)
        seek(0.8)
        time.sleep(8)
        assert not sounding(), "the whole song was here already, so this proves nothing"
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

def plays_on_after_home():
    start(big=False)
    key("HOME")
    time.sleep(4)
    assert playing("mystline"), session()
    sh("cmd statusbar expand-notifications")
    time.sleep(1.5)
    shot("22-notification")
    sh("cmd statusbar collapse")

def lock_screen_buttons():
    start(big=False)
    key("HOME")
    key("MEDIA_NEXT")
    until("next", lambda: playing("silver morning"), 20)
    key("MEDIA_PAUSE")
    until("pause", lambda: session()[0] == "PAUSED" and not sounding())
    key("MEDIA_PLAY")
    until("play", lambda: playing("silver morning"))
    key("MEDIA_PREVIOUS")
    until("back to the start or the song before", lambda: playing() and session()[1] < 5)

def lyrics():
    start("Modal Soul", "Feather")
    press(BIG["Lyrics"])
    time.sleep(5)
    shot("23-lyrics")
    key("MEDIA_PAUSE")
    until("lyrics", lambda: len(names()) > len(BIG) + 5)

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

def keep_an_album_and_play_it_without_network():
    fresh()
    sh(f"run-as {APP} rm -rf {DATA}/songs")
    press(SMALL["Library"])
    tap("Champloo")
    tap("Keep offline")
    until("four songs", lambda: folder().count(".lyrics") == 4, 60)
    shot("30-album-kept")
    try:
        online(False)
        sh(f"am force-stop {APP}")
        launch()
        shot("31-library-offline")
        press(SMALL["Library"])
        tap("Offline")
        until("the kept songs", lambda: find("Play all"))
        shot("32-offline")
        tap("Play all")
        until("sound without network", lambda: playing("mystline"), 6)
        press(SMALL["Now playing"])
        time.sleep(1.5)
        assert colours((200, 700, 900, 1400)) > 100, "no cover without network"
        press(BIG["Next"])
        until("the next song", lambda: playing("silver morning"), 6)
        near_the_end(218)
        until("the one after", lambda: playing("1st samurai"), 20)
    finally: online(True)
    key("MEDIA_PAUSE")

def saving_goes_on_after_home():
    fresh()
    sh(f"run-as {APP} rm -rf {DATA}/songs")
    press(SMALL["Library"])
    tap("Modal Soul")
    tap("Keep offline")
    until("the service", lambda: ".Saving" in text(f"dumpsys activity services {APP}"))
    key("HOME")
    key("SLEEP")
    assert folder().count(".lyrics") < 5, "all songs were here before the app was left"
    until("five songs with the screen off", lambda: folder().count(".lyrics") == 5, 90)
    until("the service to stop", lambda: ".Saving" not in text(f"dumpsys activity services {APP}"))
    sh("input keyevent KEYCODE_WAKEUP")

def saving_survives_a_kill_and_a_lost_network():
    fresh()
    sh(f"run-as {APP} rm -rf {DATA}/songs")
    press(SMALL["Library"])
    tap("Modal Soul")
    tap("Keep offline")
    try:
        until("a first song", lambda: ".m4a" in folder(), 40)
        online(False)
        time.sleep(3)
        have = folder()
        sh(f"am force-stop {APP}")
        launch()
        time.sleep(3)
        assert len(folder().split("\n")) >= len(have.split("\n")), "lost files"
    finally: online(True)
    until("the rest", lambda: folder().count(".lyrics") == 5, 90)
    assert ".part" not in folder(), folder()

def letting_go_deletes():
    fresh()
    sh(f"run-as {APP} rm -rf {DATA}/songs")
    press(SMALL["Library"])
    tap("Champloo")
    tap("Keep offline")
    until("a song on its way", lambda: ".part" in folder(), 20)
    tap("Remove from this device")
    time.sleep(3)
    assert kept() == [] and ".lyrics" not in folder() and ".m4a" not in folder(), folder()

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
    key("BACK")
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
    press(SMALL["Now playing"])
    time.sleep(1)
    seek(0.3)
    time.sleep(1.5)
    both("now-playing")
    press(BIG["Lyrics"])
    time.sleep(4)
    both("lyrics")

ASKED = [find_a_song_and_keep_it, pictures, rests_after_a_long_outage, rests_when_the_next_song_never_comes]
CASES = [play_from_library, next_song_by_itself, repeat_one_twice, repeat_all_goes_round, stops_after_the_last_song,
         songs_added_to_the_album_that_plays_join_the_rotation, a_song_added_during_the_last_one_is_fetched_ahead,
         songs_taken_out_while_they_play, ends_and_replays_many_times, quiet_after_the_end,
         paused_stays_paused, next_song_with_the_screen_off, plays_on_after_home, lock_screen_buttons, lyrics,
         back_closes_one_thing_at_a_time, turning_the_phone, comes_back_after_being_killed,
         network_lost_and_back, network_lost_mid_song, the_lock_screen_clock_stops_while_waiting, pauses_for_a_phone_call,
         keep_an_album_and_play_it_without_network, saving_goes_on_after_home, saving_survives_a_kill_and_a_lost_network,
         letting_go_deletes]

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
