#!/usr/bin/env python3
"""Uses the real app in the Android emulator with real taps and checks what it does.

Buttons are found by the names a screen reader gets. Playback is checked in Android's own media session
and audio mixer. The songs are real, put in library.json beforehand, so YouTube's search is left alone.
The cases that do search, find_a_song_and_keep_it and a_playlist_and_an_album_of_youtube, only run when named.

  scripts/android-emu.sh; ACOMUSIC_OPEN=1 scripts/build-android.sh --install; scripts/test_android.py [case ...]

Cases share one emulator, so they run one after another. ACOMUSIC_EMU_PORT=5582,5592 deals them out over two.
ACOMUSIC_TUNE=3,100 runs them three semitones up, so with the app's own player instead of Android's.
All normal cases together have to stay under 5 minutes on two emulators, and the ones for a change under 2.
Screenshots go to ~/bloodtube-work/android-shots.
"""
import base64, glob, gzip, hashlib, json, multiprocessing, os, re, shlex, shutil, subprocess, sys, time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
WORK = os.path.expanduser("~/bloodtube-work")
SHOTS = f"{WORK}/android-shots"
for folder_here in SHOTS, f"{WORK}/scratch": os.makedirs(folder_here, exist_ok=True)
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

LOOK = 7913

def nodes():
    """What is on screen right now, as (name, box). Also while music plays."""
    def look():
        lines = text(f"nc -w 5 127.0.0.1 {LOOK} < /dev/null").splitlines()
        return lines if lines[-1:] == ["that is all"] else None
    seen = look()
    if not seen:
        start_look()
        seen = until("a look at the screen", look, 20)
    for line in seen[:-1]:
        *box, name = line.split(" ", 4)
        yield name.replace("\\n", "\n"), [int(x) for x in box]

def start_look():
    """Builds scripts/Look.java once and starts it in the emulator. Left alone too early, it would end with this command."""
    source = f"{ROOT}/scripts/Look.java"
    jar = f"{WORK}/scratch/look-{hashlib.sha1(open(source, 'rb').read()).hexdigest()[:10]}.jar"
    if not os.path.exists(jar):
        sdk, mine = os.environ.get("ANDROID_HOME", os.path.expanduser("~/bloodtube-work/android-sdk")), f"{jar}-{os.getpid()}"
        android = ["--lib", max(glob.glob(f"{sdk}/platforms/*/android.jar"))]
        # The Java runtime has javac built in, just without the command.
        subprocess.run(["java", "-m", "jdk.compiler/com.sun.tools.javac.Main", "-nowarn", "-source", "17", "-target", "17", "-cp", android[1], "-d", mine, source], check=True, capture_output=True)
        subprocess.run([max(glob.glob(f"{sdk}/build-tools/*/d8")), "--min-api", "33", *android, "--output", f"{mine}.jar", *glob.glob(f"{mine}/*.class")], check=True, capture_output=True)
        os.replace(f"{mine}.jar", jar)
        shutil.rmtree(mine)
    packed = base64.b64encode(open(jar, "rb").read()).decode()
    sh(f"pkill -f '[L]ook {LOOK}'; echo {packed} | base64 -d > /data/local/tmp/look.jar; CLASSPATH=/data/local/tmp/look.jar:/system/framework/uiautomator.jar "
       f"setsid app_process / Look {LOOK} > /dev/null 2>&1 < /dev/null & for i in $(seq 40); do nc 127.0.0.1 {LOOK} < /dev/null | grep -q that && break; sleep 0.2; done")

def names(): return [n for n, _ in nodes()]

def until(what, check, secs=12):
    end = time.time() + secs
    while True:
        got = check()
        if got: return got
        assert time.time() < end, f"never happened: {what}"
        time.sleep(0.1)

def find(name, page=None):
    hits = [b for n, b in (nodes() if page is None else page) if n == name or n.startswith(name + "\n") or n.startswith(name + ",")]
    return hits and hits[0]

def see(name):
    """All that is on screen, once `name` is."""
    return until(f"{name!r} on screen", lambda: (lambda all: all if any(n.startswith(name) for n, _ in all) else None)(list(nodes())))

def box_of(step): return until(f"{step!r} on screen", lambda: find(step)) if isinstance(step, str) else step

def tap(*steps):
    """Presses these one after another, each as soon as it is there: the name of something, or a box."""
    for step in steps:
        x0, y0, x1, y1 = box_of(step)
        sh(f"input tap {(x0 + x1) // 2} {(y0 + y1) // 2}")

def tap_still(name):
    """Presses something once it stands still. The keyboard moves buttons while it comes and goes, and Android's own
    screens are drawn before they take touches."""
    def still():
        a = find(name)
        if not a: return None
        time.sleep(0.7)
        return a == find(name) and a
    tap(until(f"{name!r} standing still", still))

def beside(song, button):
    """The button in the row of this song."""
    all = see(song)
    _, top, _, bottom = next(b for n, b in all if n.startswith(song))
    return next(b for n, b in all if n == button and top <= (b[1] + b[3]) // 2 < bottom)

def open_player():
    """The bar has some of the same buttons, so nothing is looked up before the big player is there."""
    tap("Now playing")
    return see("Close")

def key(name): sh(f"input keyevent KEYCODE_{name}")

def back(): key("BACK"); gone()

def gone():
    """What closes takes every tap until it is gone, and the app ignores presses for 0.3 s after that."""
    time.sleep(0.6)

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
    x0, y0, x1, y1 = box_of("Position")
    y, x = (y0 + y1) // 2, int(x0 + (x1 - x0) * part)
    sh(f"input swipe {x0 + 20} {y} {x} {y} 250")

def fresh(queue="", at=0, repeat="off", heard=(), kept=(), searches=(), stocked=True, tune=None, roman=False):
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
    # Only for the case about them, so the others keep their albums and songs.
    if queue == "Scripts": albums[queue] = json.load(open(f"{ROOT}/app/fixtures/scripts.json")); songs += albums[queue]
    plays = [{"song": next(s for s in songs if s["title"] == t), "at_ms": 0} for t in heard]
    if not stocked: albums = {}
    lib = {"queue": {"songs": albums.get(queue, []), "at": at if queue else None, "repeat": repeat, "source": None, "leaving": False}, "next_id": 9,
           "kept": [s for s in songs if s["title"] in kept], "roman": roman, "searches": list(searches),
           "tune": dict(zip(("semitones", "percent"), tune or map(int, os.environ.get("ACOMUSIC_TUNE", "0,100").split(",")))),
           "albums": [{"id": i + 1, "title": t, "songs": s} for i, (t, s) in enumerate(albums.items())]}
    sh(f"am force-stop {APP}; run-as {APP} mkdir -p {DATA}")
    for name, what in ("library", lib), ("history", plays):
        packed = base64.b64encode(json.dumps(what).encode()).decode()
        sh(f"echo {packed} | base64 -d | run-as {APP} sh -c 'cat > {DATA}/{name}.json'")
    launch()

def launch():
    sh(f"input keyevent KEYCODE_WAKEUP; wm dismiss-keyguard; am start -W -n {APP}/.Screen")
    def ready():
        page = list(nodes())
        return find("Library", page) or find("Close", page)
    until("the first screen", ready, 30)

def connect():
    """One connection for everything, so each command doesn't have to log in again."""
    line = subprocess.Popen([*SSH[:-1], "-NM", "-o", "ServerAliveInterval=5", HOST],
                            stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    until("the connection", lambda: subprocess.run([*SSH[:-1], "-O", "check", HOST], capture_output=True).returncode == 0)
    return line

# Where the buttons are, learned once: not any more. ~/emu-work/mklocal.py looks for the first words of this line.
def start(album="Champloo", title="mystline", at=0, repeat="off"):
    """One song of an album, playing in the big player."""
    fresh(album, at, repeat)
    page = open_player()
    tap(find("Play", page) or "Play")
    until("sound", lambda: playing(title), 20)

def near_the_end(secs):
    """Jumps there in a song this long, with a moment left to look."""
    seek(1 - 2.6 / secs)
    until("the jump", lambda: session()[1] > secs * 0.9)

def unnoticed(step):
    """Presses this, and the music plays on as if nothing happened."""
    box = box_of(step)
    before, began = session(), time.time()
    tap(box); time.sleep(0.5)
    after, took = session(), time.time() - began
    assert after[0] == "PLAYING" and after[2] == before[2] and sounding(), (before, after)
    assert abs(after[1] - before[1] - took) < 1.5, f"the song jumped: {before} {after} in {took:.1f} s"

def waiting(): return [s["title"].split()[0] for s in library()["queue"]["songs"]]

def folder(): return text(f"run-as {APP} ls -l {DATA}/songs")

def forget_songs(): sh(f"run-as {APP} rm -rf {DATA}/songs")

def online(on):
    """Only over mobile data. On the emulator's made-up wifi YouTube takes nearly everyone for a bot, and songs are skipped."""
    sh("svc wifi disable; svc data " + ("enable" if on else "disable"))
    # After a minute without, it takes a while to come back.
    if on: until("a network", lambda: "&VALIDATED" in text("dumpsys connectivity | grep 'NetworkAgentInfo{'"), 90)


def plays_from_the_library_turned_and_from_the_lock_screen():
    """Turned on its side, behind the home screen and by the buttons of the lock screen, the music plays on."""
    fresh()
    tap("Library", "Champloo", "Play album")
    until("sound", lambda: playing("mystline"), 20)
    assert library()["queue"]["at"] == 0
    open_player()
    until("a cover", lambda: colours((200, 700, 900, 1400)) > 100, 1.5)
    def orientation(landscape):
        boxes = [b for _, b in nodes()]
        return boxes and (max(b[2] for b in boxes) > max(b[3] for b in boxes)) == landscape
    sh("settings put system accelerometer_rotation 0; settings put system user_rotation 1")
    try:
        until("the screen on its side", lambda: orientation(True))
        shot("24-turned")
        assert playing("mystline"), session()
    finally:
        sh("settings put system user_rotation 0")
    until("upright again", lambda: orientation(False))
    assert playing("mystline"), session()

    key("HOME")
    time.sleep(3)
    assert playing("mystline"), session()
    sh("cmd statusbar expand-notifications")
    time.sleep(1)
    shot("22-notification")
    # This closes the shade.
    key("HOME")
    key("MEDIA_NEXT")
    until("next", lambda: playing("silver morning"), 20)
    key("MEDIA_PAUSE")
    until("pause", lambda: session()[0] == "PAUSED" and not sounding())
    key("MEDIA_PLAY")
    until("play", lambda: playing("silver morning"))
    # The first may only go back to the start of this song.
    key("MEDIA_PREVIOUS"); key("MEDIA_PREVIOUS")
    until("the song before", lambda: playing("mystline"))

def told(what):
    """What Android was told about the music, as far as this pattern finds it."""
    return re.search(what, text("dumpsys media_session").split("acomusic " + APP)[1])

def can_skip(): return int(told(r"PlaybackState \{.*?actions=(\d+)")[1]) & 32 != 0

def the_notification_shows_and_does_all_it_can():
    """The album, the way to the next song, repeat and jumps are there too. Each press of a headset acts once, and pulling it out pauses."""
    # The last of its two songs, so there is no next one.
    start("Two", "nujabes", at=1)
    song = next(s for s in json.load(open(f"{ROOT}/app/fixtures/songs.json")) if s["title"] == "nujabes")
    assert told(f"description={song['title']}, {song['artist']}, {song['album']}".replace("(", r"\(").replace(")", r"\)")), told("description=.*")[0]
    assert not can_skip()
    key("HOME"); time.sleep(1)
    sh("cmd statusbar expand-notifications")
    for now, then, skips in ("Repeat off", "Repeat all", True), ("Repeat all", "Repeat one", False), ("Repeat one", "Repeat off", False):
        tap_still(now)
        until(then, lambda: told(f"mName='{then}") and can_skip() == skips)
        shot(f"29-{then.replace(' ', '-')}")
    # Repeat stands at the end of the time bar, which reaches past the middle of the screen.
    _, y0, _, y1 = find("Repeat off")
    before, y = session()[1], (y0 + y1) // 2
    tap((260, y - 5, 280, y + 5))
    until("a jump from Android's own time bar", lambda: session()[1] > before + 30 and playing("nujabes"))
    shot("29-jump")
    key("HOME"); time.sleep(1)
    key("HEADSETHOOK"); until("a pause", lambda: session()[0] == "PAUSED")
    time.sleep(1); assert session()[0] == "PAUSED", "one press acted twice"
    key("HEADSETHOOK"); until("music", lambda: playing("nujabes"))
    # Only the system may say this, so it comes from root.
    sh("su 0 am broadcast -a android.media.AUDIO_BECOMING_NOISY")
    until("a pause without headphones", lambda: session()[0] == "PAUSED" and not sounding())

def an_album_changes_while_it_plays():
    """Starts on the last of two songs, adds a third, hears that one and then goes round. The offline case takes songs out."""
    forget_songs()
    # The song that plays is on top of the history already, so playing it moves no row.
    fresh(heard=["nujabes", "Hommage à Nujabes"])
    tap("Library", "Two", "nujabes")
    until("the last song", lambda: playing("nujabes"), 20)
    tap("History")
    tap(beside("Hommage", "Add to album"))
    unnoticed("Two")
    back()
    assert waiting() == ["dead", "nujabes", "Hommage"], waiting()
    until("the new song to be here ahead of time", lambda: folder().count(".m4a") > 1, 40)
    open_player()
    tap("Repeat")
    near_the_end(159)
    until("the new song", lambda: playing("Hommage"), 20)
    near_the_end(152)
    until("the first of the album", lambda: playing("dead season"), 20)

def paused_stays_paused():
    start()
    seek(0.5)
    until("the jump", lambda: session()[1] > 100)
    tap("Pause")
    until("pause", lambda: session()[0] == "PAUSED" and not sounding())
    at = session()[1]
    key("HOME")
    time.sleep(3)
    assert not sounding(), "started by itself in the background"
    launch()
    time.sleep(1.5)
    assert not sounding(), "started by itself on coming back"
    tap("Play")
    until("sound from the same place", lambda: playing("mystline") and abs(session()[1] - at) < 5)

def network_lost_and_back():
    forget_songs()
    start()
    until("the next song to be here already", lambda: folder().count(".m4a") == 2, 40)
    try:
        online(False)
        until("mobile data off", lambda: text("dumpsys connectivity | grep -c 'NetworkAgentInfo{'").strip() == "0")
        tap("Next")
        until("the next song without network", lambda: playing("silver morning"))
        tap("Next")
        until("a wait", lambda: session()[0] == "WAITS" and session()[2].startswith("1st samurai"))
        time.sleep(2)
        assert not sounding()
    finally: online(True)
    until("sound by itself after the network is back", lambda: playing("1st samurai"), 45)

def ends_and_replays():
    """Plays a song to its end and again, twice. After the last end the app must be quiet."""
    start(at=3, title="dead season")
    for i in range(3):
        near_the_end(88)
        until(f"end {i}", lambda: session()[0] == "PAUSED" and not sounding(), 15)
        if i == 0:
            time.sleep(2)
            assert session()[0] == "PAUSED" and not sounding(), "started again by itself"
        if i < 2:
            tap("Play")
            until(f"replay {i}", lambda: playing("dead season") and 0.3 < session()[1] < 60, 15)
    key("HOME")
    time.sleep(2)
    ticks = lambda: sum(int(x) for x in text(f"cat /proc/$(pidof {APP})/stat").rsplit(")", 1)[1].split()[11:13])
    before = ticks()
    time.sleep(3)
    used = (ticks() - before) / 3
    print(f"    {used:.1f}% of a core after the last song")
    assert used < 5

def network_lost_mid_song():
    """The music waits, with the lock screen's clock standing still. What is here can be heard meanwhile, and with the
    network back it goes on by itself."""
    forget_songs()
    start("Long", "Four Seasons")
    until("two minutes of it", lambda: re.search(r" [2-9]\d{6} .*\.part|\d{8} .*\.part", folder()), 20)
    waits = lambda: session()[0] == "WAITS" and not sounding()
    try:
        online(False)
        seek(0.4)
        until("silence", waits)
        key("HOME")
        time.sleep(2)
        a, b = session()[1], (time.sleep(3), session()[1])[1]
        assert abs(a - b) < 1, f"the clock runs without sound: {a} {b}"
        key("MEDIA_PLAY_PAUSE")
        until("a pause while waiting", lambda: session()[0] == "PAUSED")
        key("MEDIA_PLAY_PAUSE")
        until("a wait again", waits, 3)
        assert abs(session()[1] - a) < 2, f"another place: {a} {session()[1]}"
        launch()
        # A press right after coming back can get lost before any app hears of it.
        time.sleep(1.5)
        seek(0.04)
        until("music again from the part that is here", lambda: playing("Four Seasons") and session()[1] < 200)
        seek(0.4)
        until("silence again", waits)
        at = session()[1]
    finally: online(True)
    until("sound by itself after the network is back", lambda: playing("Four Seasons"), 60)
    assert -1 < session()[1] - at < 20, f"{at} then {session()[1]}"

def rests_after_a_long_outage():
    """The phone must be free to sleep, and nothing starts by itself later. The app waits 5 minutes before it
    pauses; builds with ACOMUSIC_OPEN wait 45 s."""
    forget_songs()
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
    tap("Play")
    # Not after the minute between two tries.
    until("the download to resume", lambda: folder() != before, 8)
    until("music from there", lambda: playing("Four Seasons") and session()[1] > 1500, 60)
    assert session()[0] == "PLAYING"

def rests_when_the_next_song_never_comes():
    forget_songs()
    start()
    until("the next song to be here already", lambda: folder().count(".m4a") == 2, 40)
    try:
        online(False)
        tap("Next"); time.sleep(1); tap("Next")
        key("HOME")
        until("a wait", lambda: session()[0] == "WAITS" and session()[2].startswith("1st samurai"))
        until("a pause", lambda: session()[0] == "PAUSED", 90)
        assert "acomusic:sound" not in text("dumpsys power | grep -A20 'Wake Locks'")
    finally: online(True)
    time.sleep(3)
    key("MEDIA_PLAY")
    until("music", lambda: playing("1st samurai"))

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
    open_player()
    tap("Pitch, speed and loop")
    page = see("Speed")
    pitch, speed = (max((b for n, b in page if n.startswith(name)), key=lambda b: b[2] - b[0]) for name in ("Pitch", "Speed"))
    exact = next(b for n, b in page if n.startswith("Speed") and "exact" in n)
    def drag(box, part):
        x0, y0, x1, y1 = box
        # Not quite to the edge, where a finger would miss.
        y, x = (y0 + y1) // 2, int(x0 + (x1 - x0) * (0.022 + 0.956 * part))
        sh(f"input swipe {(x0 + x1) // 2} {y} {x} {y} 250")

    def again():
        near_the_end(88)
        until("the start again", lambda: playing("dead season") and session()[1] < 10, 15)

    tap("Play")
    until("sound", lambda: playing("dead season"), 20)
    again()
    before, began = session()[1], time.time()
    drag(pitch, 1.0)
    until("the pitch", lambda: library()["tune"] == {"semitones": 7, "percent": 100})
    time.sleep(1.5)
    after, took = session()[1], time.time() - began
    assert playing("dead season") and abs(after - before - took) < 0.5, f"lost its place: {before} {after} in {took:.1f} s"
    # Typed on the phone's keyboard, which an emulator hides unless told.
    sh("settings put secure show_ime_with_hard_keyboard 1")
    tap(exact); time.sleep(1.5)
    shot("27-exact-speed")
    sh("input text 1.5"); key("ENTER")
    # Heard after 2 to 6 s, and later on a busy computer.
    until("1.5 times as fast", lambda: goes(1.5), 25)
    shot("26-pitch-and-speed")
    again()
    time.sleep(1)
    assert goes(1.5), "another speed after the start"
    drag(pitch, 0.5)
    drag(speed, 1 / 3)
    until("normal speed", lambda: goes(1.0))
    assert library()["tune"] == {"semitones": 0, "percent": 100}

def a_loop_repeats_with_the_screen_off():
    """Typed on the phone, it takes over from the system's player, goes around with the screen off, and ends with the song."""
    fresh("Two")
    page = open_player()
    tap(find("Pitch, speed and loop", page) or "Pitch, speed and loop"); see("Start here")
    assert not any("olume" in n or n == "Mute" for n in names()), "a phone has its own volume"
    tap("Play")
    until("sound", lambda: playing("dead season"), 20)
    sh("settings put secure show_ime_with_hard_keyboard 1")
    for which, at in ("start", "0:20"), ("end", "0:24"):
        tap(next(n for n in names() if n.startswith(f"Loop {which} ") and "exact" in n)); time.sleep(1.5)
        sh(f"input text {at}"); key("ENTER"); time.sleep(1)
    until("the loop", lambda: 20 <= session()[1] < 25, 8)
    shot("28-loop")
    def around(what):
        seen = []
        # Two turns of the four seconds.
        for _ in range(9): seen.append(session()[1]); time.sleep(1)
        assert playing("dead season") and all(19.5 <= at <= 25.5 for at in seen), f"{what}: {seen}"
        assert any(b < a - 1 for a, b in zip(seen, seen[1:])), f"{what}, it never went back: {seen}"
    # Android's own panel has the place of each turn, and its buttons still work.
    key("HOME"); time.sleep(1)
    sh("cmd statusbar expand-notifications")
    tap_still("Repeat off")
    until("repeat", lambda: told("mName='Repeat all"))
    around("behind the panel")
    shot("28-loop-panel")
    key("SLEEP")
    around("with the screen off")
    # The next song has none. `input` can't press a headset's button while the screen is off.
    sh("cmd media_session dispatch next")
    until("the next song", lambda: not playing("dead season") and sounding(), 20)
    key("WAKEUP"); sh("wm dismiss-keyguard"); launch()
    see("Start here")
    assert "Loop off" not in names()

def lyrics_pitch_and_speed_go_along():
    """With the lyrics open and both changed, the song is changed in the player and on a page. The headless tests have
    every other way."""
    # One line early in each song.
    line = {"Feather": "Reading through the daily news", "sea of cloud": "No lyrics for this song", "Thank you": "Almost to Japan"}
    def goes_along(title):
        until(f"sound of {title}", lambda: playing(title), 20)
        until(f"the words of {title}", lambda: any(n.startswith(line[title]) for n in names()), 8)
        until(f"{title} at the same speed", lambda: goes(1.25, title), 12)
    fresh("Modal Soul", kept=["Thank you (feat. Apani B)"], tune=(3, 125))
    page = open_player()
    tap(find("Lyrics", page) or "Lyrics", "Play")
    goes_along("Feather")
    key("MEDIA_NEXT")
    goes_along("sea of cloud")
    until("a song on the phone", lambda: ".lyrics" in folder(), 40)
    tap("Close"); gone()
    tap("Library", "Offline", "Thank you (feat. Apani B)")
    open_player()
    goes_along("Thank you")
    assert library()["tune"] == {"semitones": 3, "percent": 125}

def lyrics_in_latin_letters_with_and_without_a_network():
    """A Japanese song, which needs a file from the network the first time, then a Korean one. Kept, the first does
    without a network, also in an app that was just started."""
    shows = lambda words: until(f"{words!r} under the lyrics", lambda: any(words in n for n in names()), 20)
    forget_songs(); sh(f"run-as {APP} rm -f {DATA}/japanese-1.bin")
    fresh("Scripts")
    page = open_player()
    tap(find("Lyrics", page) or "Lyrics", "Latin letters")
    shows("yume naraba")
    shot("latin-japanese")
    tap("Next")
    shows("sarang")
    shot("latin-korean")
    assert library()["roman"]
    # 明日 is "ashita" in most songs. VocaDB knows that it is "asu" here.
    fresh("Scripts", at=4, roman=True)
    page = open_player()
    tap(find("Lyrics", page) or "Lyrics")
    shows("asu yo")
    assert not any("ashita/asu" in n for n in names())
    shot("latin-heard")
    sh(f"run-as {APP} rm -f {DATA}/japanese-1.bin")
    fresh("Scripts", kept=["Lemon"], roman=True)
    until("the song on the phone", lambda: ".lyrics" in folder(), 40)
    try:
        online(False)
        sh(f"am force-stop {APP}")
        launch()
        page = open_player()
        tap(find("Lyrics", page) or "Lyrics")
        shows("yume naraba")
        shot("latin-offline")
    finally: online(True)

def back_closes_one_thing_at_a_time():
    # The edge swipe sends the same Back. The emulator has the swipe itself switched off.
    fresh("Champloo")
    tap("Library", "Modal Soul")
    see("Play album")
    open_player()
    key("BACK")
    until("the album again", lambda: find("Play album"))
    key("BACK")
    until("the library", lambda: find("New album"))

def nothing_behind_the_player_or_the_sheet_can_be_reached():
    """Taps, holds and swipes on what the page has where the big player and the "Add to" sheet are empty, and what a screen
    reader finds. The headless tests press everywhere."""
    fresh("Champloo", heard=["Feathers", "sea of cloud", "nujabes", "dead season", "mystline", "silver morning"] * 2)
    tap("History")
    page = see("Add to album")
    before, plays = library(), lambda: text(f"run-as {APP} cat {DATA}/history.json")
    heard, hidden = plays(), ("Search history", "Library", "History", "Now playing")
    def untouched(what):
        now = library()
        changed = {k: (before.get(k), now.get(k)) for k in {*before, *now} if before.get(k) != now.get(k)}
        assert not changed and plays() == heard and session()[0] != "PLAYING", f"{what} reached the page: {changed or session()}"
    player = open_player()
    for side in None, "Lyrics", "Queue", "Pitch, speed and loop":
        if side: tap(side); time.sleep(0.5)
        found = see("Close") if side else player
        own = [x for x in found if x not in page]
        free = [(x, y) for x, y in ((x0 + (x1 - x0) * i // 6, (y0 + y1) // 2) for _, (x0, y0, x1, y1) in page for i in range(1, 6))
                if not any(a <= x < c and b <= y < d for _, (a, b, c, d) in own)]
        assert len(free) > 5, free
        x, y = free[len(free) // 2]
        sh("; ".join(f"input tap {x} {y}" for x, y in free[::max(1, len(free) // 4)]) + f"; input swipe {x} {y} {x} {y} 700; input swipe {x} {y} {x} {y // 2} 200")
        time.sleep(0.3)
        untouched(f"a tap behind {side or 'the cover'}")
        behind = [n for n, _ in found if n in hidden]
        assert not behind, f"a screen reader still finds {behind} behind {side or 'the cover'}"
    back()
    assert list(nodes()) == page, "another page, or scrolled"

    # The first tap closes the sheet, and the second must not play the song under it.
    x0, y0, x1, y1 = plus = next(b for n, b in page if n == "Add to album")
    tap(plus)
    assert not [n for n, _ in see("Add to") if n in hidden]
    x, y = x0 - (x1 - x0) * 2, (y0 + y1) // 2
    sh(f"input tap {x} {y} & sleep 0.15; input tap {x} {y}; wait")
    until("the page without the sheet", lambda: find("Search history"))
    time.sleep(1)
    untouched("the second half of a double tap beside the sheet")
    # And after that everything answers again.
    tap(next(b for n, b in page if n.startswith("Feather")))
    until("the song", lambda: library()["queue"]["songs"][0]["title"].startswith("Feather"))
    key("MEDIA_PAUSE")

def blank_pages():
    """What someone sees while there is nothing to show yet, with pictures, light and dark.
    "No songs found" isn't among them: YouTube finds something for any word."""
    def see(name, words):
        until(words, lambda: find(words), 25)
        both(f"blank-{name}")
    fresh(stocked=False)
    see("search", "Find music")
    tap("Library")
    see("library", "Nothing here yet")
    tap("New album")
    see("album", "No songs yet")
    tap("New album")
    key("MOVE_END")
    sh("input keyevent" + " KEYCODE_DEL" * len("New album"))
    see("album-untitled", "Album title")
    key("BACK")    # the keyboard
    tap_still("Find songs")
    try:
        online(False)
        tap("Search music")
        sh("input text nujabes")
        key("ENTER")
        see("search-failed", "Can't reach YouTube")
        assert library()["searches"] == [], "only searches that found something"
    finally: online(True)
    tap("History")
    see("history", "Nothing played yet")
    fresh(stocked=False, kept=["dead season"], searches=["nujabes feather", "samurai champloo", "florin"])
    see("recent", "samurai champloo")
    tap("Library")
    tap("Offline")
    tap("Remove")
    see("offline", "Nothing offline")
    fresh(heard=["mystline"])
    tap("Library")
    see("library-stocked", "New album")
    tap("History")
    tap("Search history")
    sh("input text qwxzk")
    see("history-none", "No matches")
    tap("Clear")
    key("BACK")
    tap("Add to album")
    see("add", "Add to")
    back()
    tap("mystline")
    until("sound", lambda: playing("mystline"), 20)
    key("MEDIA_PAUSE")
    open_player()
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

def pauses_for_a_phone_call():
    start()
    emu("gsm call 5551234")
    try: until("a pause", lambda: session()[0] == "PAUSED" and not sounding())
    finally: emu("gsm cancel 5551234")
    until("the song going on", lambda: playing("mystline"))
    # Android's call banner takes every tap until it is gone, also those of the next case.
    time.sleep(3)

def keep_songs_while_the_offline_page_plays():
    """Keeps an album, plays it without network and keeps a fifth song meanwhile. That can't come, so the music goes
    round without it. With the network back it arrives. A whole album joins while it plays and is let go again."""
    # The song that will play is on top of the history already, so playing it moves no row.
    fresh(heard=["dead season", "nujabes"])
    forget_songs()
    tap("Library", "Champloo", "Keep offline")
    until("four songs", lambda: folder().count(".lyrics") == 4, 60)
    try:
        online(False)
        sh(f"am force-stop {APP}")
        launch()
        tap("Library", "Offline", "dead season")
        until("sound without network", lambda: playing("dead season"), 6)
        tap("History")
        tap(beside("nujabes", "Add to album"))
        unnoticed("Offline")
        back()
        assert waiting() == ["mystline", "silver", "1st", "dead", "nujabes"], waiting()
        tap("Library", "Offline")
        see("Play all")
        open_player()
        until("a cover without network", lambda: colours((200, 700, 900, 1400)) > 100, 1.5)
        tap("Repeat")
        near_the_end(88)
        until("the first song, because the new one can't come", lambda: playing("mystline"), 20)
    finally: online(True)

    tap("Close"); gone()
    # After a long outage test builds try once a minute. Pressing something makes them try at once, but Android needs a
    # few seconds to be back.
    retry = 0
    def arrived():
        nonlocal retry
        if time.monotonic() >= retry:
            tap("Play all")
            retry = time.monotonic() + 3
        return folder().count(".lyrics") == 5
    until("the fifth song to arrive", arrived, 75)
    tap("Play all")
    until("the first song", lambda: playing("mystline") and session()[1] < 2.5)
    key("MEDIA_PREVIOUS")
    until("the fifth song", lambda: playing("nujabes"))
    tap("Library", "Modal Soul")
    unnoticed("Keep offline")
    assert len(waiting()) == 10 and waiting()[5] == "Feather", waiting()
    open_player()
    near_the_end(159)
    until("the first song of the album", lambda: playing("Feather"), 40)
    # Out go the first song on the page, then the whole album with the current song in it.
    tap("Close"); gone()
    tap("Library", "Offline")
    unnoticed(beside("mystline", "Remove"))
    tap("Library", "Modal Soul")
    unnoticed("Remove from this device")
    assert waiting() == ["silver", "1st", "dead", "nujabes", "Feather"], waiting()
    open_player()
    near_the_end(175)
    until("the first song still there", lambda: playing("silver morning"), 20)
    assert len(waiting()) == 4, waiting()
    key("MEDIA_PAUSE")

def saving_survives_being_let_go_a_kill_a_lost_network_and_home():
    fresh()
    forget_songs()
    tap("Library", "Champloo", "Keep offline")
    until("a song on its way", lambda: ".part" in folder(), 20)
    tap("Stop and remove from this device")
    time.sleep(3)
    # A piece that is on its way still comes, and goes then.
    until("nothing left of it", lambda: not library()["kept"] and not re.search(r"\.(part|m4a|lyrics)", folder()), 15)

    tap("Library", "Two", "Keep offline")
    try:
        until("a first song", lambda: ".m4a" in folder(), 40)
        online(False)
        time.sleep(2)
        have = folder()
        assert have.count(".m4a") == 1, "all songs were here before the network went"
        sh(f"am force-stop {APP}")
        launch()
        time.sleep(1)
        assert len(folder().split("\n")) >= len(have.split("\n")), "lost files"
        saving = lambda: ".Saving" in text(f"dumpsys activity services {APP}")
        until("the service", saving)
        key("HOME")
        key("SLEEP")
    finally: online(True)
    until("both songs with the screen off", lambda: folder().count(".lyrics") == 2, 60)
    assert ".part" not in folder(), folder()
    until("the service to stop", lambda: not saving())
    key("WAKEUP")

def albums_move_to_a_fresh_install():
    """Out through Android's save screen and, in an app without any data, back in through its file list."""
    file = "/sdcard/Download/acomusic-albums.json"
    sh(f"rm -f /sdcard/Download/acomusic-albums*; content call --uri content://media --method scan_volume --arg external_primary")
    fresh()
    tap("Library", "Export albums", "Select all")
    until("four ticks", lambda: find("4 albums"))
    tap("Export")
    tap_still(until("Android's save button", lambda: [n for n in names() if n.lower() == "save"])[0])
    until("the library again", lambda: find("New album"))
    until("the file", lambda: '"version": 1' in text(f"cat {file}"))
    out = library()["albums"]
    made = text(f"cat {file}")
    assert [a["title"] for a in json.loads(made)["albums"]] == [a["title"] for a in out]

    sh(f"pm clear {APP}")
    # Android still clears away the save screen, and what starts before that is killed along with it ("remove task" in its log).
    until("the save screen gone", lambda: "PickActivity" not in text("dumpsys activity activities"))
    time.sleep(1)
    launch()
    tap("Library")
    def empty():
        page = list(nodes())
        return find("New album", page) and not find("Two", page)
    until("an empty library", empty)
    tap("Import albums")
    tap_still("acomusic-albums.json")
    until("the albums", lambda: find("Two"))
    strip = lambda albums: [(a["title"], a["songs"]) for a in albums]
    assert strip(library()["albums"]) == strip(out), library()["albums"]

def a_folder_on_the_phone_plays_and_shows_new_files():
    """Chosen on Android's own screen, still there after a restart, and gone when it is removed."""
    there = "/sdcard/Music/Tones"
    files = f"{ROOT}/app/fixtures/folder"
    def put(name, to, times=1):
        # In pieces, because a command line has an end.
        sh("rm -f /data/local/tmp/part")
        packed = base64.b64encode(open(f"{files}/{name}", "rb").read()).decode()
        for i in range(0, len(packed), 60_000): sh(f"echo -n {packed[i:i + 60_000]} >> /data/local/tmp/part")
        sh(f"for i in $(seq {times}); do base64 -d /data/local/tmp/part; done > '{there}/{to}'")
    sh(f"rm -rf {there}; mkdir -p {there}/Disc")
    put("1 cbr.mp3", "1 cbr.mp3")
    put("10 bare.mp3", "Disc/long.mp3", 40)
    put("Disc/opus.opus", "Disc/opus.opus")
    put("Disc/notes.txt", "notes.txt")
    # Nothing asks for a permission any more once it was given, so each run starts without it.
    sh(f"pm clear {APP}")
    launch()
    tap("Library")
    see("Nothing here yet")
    tap_still("Add folder")
    # Android opens where music usually is.
    tap_still("Tones")
    until("inside of it", lambda: find("Disc"))
    tap_still(until("Android's button", lambda: [n for n in names() if n.lower() == "use this folder"])[0])
    tap_still(until("Android's question", lambda: [n for n in names() if n.lower() == "allow"])[0])
    see("3 songs")
    assert find("CBR") and find("long") and find("Opus") and not find("notes")
    shot("folder")
    # The notification has the picture out of the file, or none. The song lasts four seconds, so it has to wait.
    def picture():
        ours = [r for r in text("dumpsys notification --noredact").split("NotificationRecord(") if f"pkg={APP} " in r.split("\n")[0]]
        assert ours, "no notification"
        return re.search(r"largeIcon=.*BITMAP", ours[0])
    tap("CBR")
    until("sound", lambda: playing("CBR"), 20)
    key("MEDIA_PAUSE")
    until("the cover of the file", picture)
    assert session()[2].startswith("CBR") and can_skip()
    key("MEDIA_NEXT"); key("MEDIA_NEXT")
    until("the last one, without a cover", lambda: session()[2].startswith("Opus") and not picture() and not can_skip())
    tap("long")
    until("sound", lambda: playing("long"), 20)
    key("HOME"); time.sleep(3)
    assert playing("long"), session()
    before = session()[1]
    sh(f"am start -W -n {APP}/.Screen")
    # The page is still moving to its place for a moment.
    time.sleep(1.5)
    assert find("Refresh"), "it came back to another page"
    open_player(); seek(0.8)
    until("the jump", lambda: 110 < session()[1] < 145)
    assert before < 30 and not find("Add to album")
    tap("Close")
    put("Disc/flac.flac", "new.flac")
    tap("Refresh")
    see("1 song added"); see("4 songs")
    assert len(library()["queue"]["songs"]) == 4
    # A new file shows without a press after a restart too, so the app may still read the folder.
    sh(f"am force-stop {APP}; rm '{there}/1 cbr.mp3' {there}/new.flac")
    launch()
    tap("Library", "Tones")
    see("2 songs")
    tap("Opus")
    until("sound", lambda: session()[2] == "Opus" and session()[0] == "PLAYING", 20)
    tap("Remove from library")
    time.sleep(1)    # sooner it would be a double press, which counts as one
    tap("Press again to remove")
    see("Nothing here yet")
    assert library()["folders"] == [] and "Tones" not in text(f"dumpsys activity permissions | grep -A3 {APP}")
    assert "opus.opus" in text(f"ls {there}/Disc")
    sh(f"rm -rf {there}")

def find_a_song_and_keep_it():
    """A first run of the app: search for real, play, keep the song in a new album, play the album.

    Works on the shipping APK too. Google blocks an address that asks too often, so not in a loop.
    """
    sh(f"pm clear {APP}")
    launch()
    tap("Search music")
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
    until("the album", lambda: library()["albums"])
    gone()
    if find("Add to"): back()
    tap("Library")
    tap(library()["albums"][0]["title"])
    until("the album", lambda: find("Play album"))
    songs = names()
    print("    the new album:", songs)
    assert songs.count("Remove") == 1 and title in songs
    sh(f"am force-stop {APP}")
    launch()
    tap("Library")
    tap(songs[1])
    tap("Play album")
    until("sound", lambda: playing(title), 20)

def a_playlist_and_an_album_of_youtube():
    """Finds both for real, shuffles the playlist to its end of pages, and keeps the album offline and plays it there.

    A handful of requests. Google blocks an address that asks too often, so not in a loop.
    """
    forget_songs()
    fresh(stocked=False)
    tap("Search music")
    sh("input text nujabes")
    key("ENTER")
    see("Add to album")
    time.sleep(2)
    both("found")
    tiles = lambda kind: [(n, b) for n, b in nodes() if n.split("\n")[0].endswith(f", {kind}")]
    tap("Playlists")
    # Mixes of songs are long, so this one has more pages.
    name, box = until("playlists", lambda: tiles("Playlist"), 20)[0]
    tap(box)
    until("the playlist", lambda: find("Add to album"), 20)
    time.sleep(1)
    both("playlist")
    tap("Shuffle")
    until("sound", playing, 30)
    first = len(library()["queue"]["songs"])
    until("all of the playlist", lambda: not library()["queue"].get("rest"), 60)
    print(f"    {name!r}: {first} songs, then {len(library()['queue']['songs'])}")
    key("MEDIA_PAUSE")
    back()
    until("the same results", lambda: tiles("Playlist")[:1] == [(name, box)])

    tap("Artists")
    until("artists", lambda: tiles("Artist"), 20)
    tap(tiles("Artist")[0][1])
    until("the artist", lambda: find("Show all"), 20)
    time.sleep(1.5)
    both("artist")
    tap("Add to library")
    until("the artist in the library", lambda: library().get("artists"))
    # All of the top songs are more than one page.
    tap("Show all", "Shuffle")
    until("sound", playing, 30)
    first = len(library()["queue"]["songs"])
    until("all of the top songs", lambda: not library()["queue"].get("rest"), 60)
    print(f"    top songs: {first}, then {len(library()['queue']['songs'])}")
    key("MEDIA_PAUSE")
    back()
    until("the artist again", lambda: find("Show all"))
    back()
    until("the artists again", lambda: tiles("Artist"))

    tap("Albums")
    name, box = until("albums", lambda: tiles("Album"), 20)[0]
    tap(box)
    until("the album", lambda: find("Remove from album") or find("Add to album"), 20)
    time.sleep(1)
    both("album-found")
    tap("Keep offline")
    songs = until("the album in the library", lambda: library()["albums"])[0]["songs"]
    print(f"    {name!r}: {len(songs)} songs")
    until("a few songs to be here", lambda: folder().count(".m4a") > 2, 60)
    both("album-keeping")
    until("the album offline", lambda: folder().count(".m4a") >= len(songs), 120)
    try:
        online(False)
        sh(f"am force-stop {APP}")
        launch()
        tap("Library", library()["albums"][0]["title"], "Play album")
        until("sound without a network", lambda: playing(songs[0]["title"]), 20)
        both("album-offline")
        key("MEDIA_NEXT")
        until("the next song", lambda: playing(songs[1]["title"]), 20)
    finally: online(True)
    key("MEDIA_PAUSE")

def pictures():
    """README pictures with a song really playing. No search."""
    fresh()
    tap("Library")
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
    tap("Library")
    tap("Export albums")
    tap("Modal Soul")
    tap("Two")
    time.sleep(0.7)
    both("export")
    open_player()
    time.sleep(1)
    seek(0.3)
    time.sleep(1.5)
    both("now-playing")
    tap("Lyrics")
    time.sleep(4)
    both("lyrics")
    fresh("Modal Soul", tune=(-3, 125))
    page = open_player()
    tap(find("Play", page) or "Play")
    until("sound", lambda: playing("Feather"), 20)
    tap("Pitch, speed and loop"); see("Start here")
    seek(0.3); time.sleep(1)
    tap("Start here")
    seek(0.45); time.sleep(1)
    tap("End here")
    time.sleep(1.5)
    both("tune")

ASKED = [find_a_song_and_keep_it, a_playlist_and_an_album_of_youtube, pictures, blank_pages, rests_after_a_long_outage, rests_when_the_next_song_never_comes]
# The long ones first, so neither emulator is left with one at the end. Android's call banner stays for a moment, so that case is last.
CASES = [keep_songs_while_the_offline_page_plays, network_lost_mid_song, an_album_changes_while_it_plays, a_loop_repeats_with_the_screen_off,
         a_folder_on_the_phone_plays_and_shows_new_files, ends_and_replays, repeat_one_at_another_pitch_and_speed, lyrics_pitch_and_speed_go_along,
         lyrics_in_latin_letters_with_and_without_a_network, the_notification_shows_and_does_all_it_can, network_lost_and_back,
         nothing_behind_the_player_or_the_sheet_can_be_reached, plays_from_the_library_turned_and_from_the_lock_screen, paused_stays_paused,
         saving_survives_being_let_go_a_kill_a_lost_network_and_home, next_song_with_the_screen_off, albums_move_to_a_fresh_install,
         back_closes_one_thing_at_a_time, pauses_for_a_phone_call]

def work(todo, at, bad):
    """Takes the next case until there are none. `at` and `bad` are shared with the other emulator."""
    line = connect()
    sh("logcat -c")
    online(True)
    # Rune then shows changes at once. Fading out takes this emulator up to a second, and swallows taps meanwhile.
    sh("settings put global animator_duration_scale 0")
    # A banner of Android's own, like the one about used data, may lie over the buttons at the top.
    sh("settings put global heads_up_notifications_enabled 0")
    while True:
        with at: i = at.value; at.value += 1
        if i >= len(todo): break
        case, began = globals()[todo[i]], time.time()
        try: case(); result = "pass"
        # Anything else is mostly an answer from the emulator that got lost, which must not cost the cases after this one.
        except Exception as e:
            with bad: bad.value += 1
            result = f"FAIL {e if isinstance(e, AssertionError) else repr(e)}"
            shot(f"fail-{case.__name__}")
        print(f"{case.__name__:34} {result}  ({time.time() - began:.1f} s, emulator-{PORT})", flush=True)
    online(True)
    # Android has room for one like Look, so `uiautomator` fails as long as it runs.
    sh(f"svc wifi enable; settings put global animator_duration_scale 1; settings put global heads_up_notifications_enabled 1; pkill -f '[L]ook {LOOK}'")
    # Commands can be slow on a busy computer, so a real freeze or crash is looked up here.
    trouble = re.findall(rf"^.*(?:ANR in {APP}|FATAL EXCEPTION|Process {APP} .* has died).*$", text("logcat -d"), re.M)
    if trouble:
        with bad: bad.value += 1
        print("FAIL froze or crashed:", *trouble[-5:], sep="\n  ")
    line.terminate()

if __name__ == "__main__":
    order = [case.__name__ for case in CASES]
    todo, began = sys.argv[1:] or order.copy(), time.time()
    # A subset can leave one phone doing the longest case by itself at the end.
    if len(PORTS) > 1 and all(name in order for name in todo):
        todo.sort(key=order.index)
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
