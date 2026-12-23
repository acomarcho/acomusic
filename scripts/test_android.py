#!/usr/bin/env python3
"""Uses the real app in the Android emulator with real taps and checks what it does.

Buttons are found by the names a screen reader gets. Playback is checked in Android's own media session
and audio mixer. The songs are real, put in library.json beforehand, so YouTube's search is left alone.

  scripts/android-emu.sh; PULSE_QUICK=1 scripts/build-android.sh --install; scripts/test_android.py [case ...]

Cases share one emulator, so they run one after another. Screenshots go to ~/bloodtube-work/android-shots.
"""
import base64, json, os, re, subprocess, sys, time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
WORK = os.path.expanduser("~/bloodtube-work")
SHOTS = f"{WORK}/android-shots"
HOST, PORT = os.environ.get("PULSE_ANDROID_HOST", "macbook"), os.environ.get("PULSE_EMU_PORT", "5582")
APP, DATA = "dev.pulse.app", "files/data/dev.pulse.app"
SSH = ["ssh", "-o", f"ControlPath={WORK}/scratch/ssh-%C", HOST]


def sh(command):
    """Runs a command line on the emulator."""
    p = subprocess.run([*SSH, f"~/Library/Android/sdk/platform-tools/adb -s emulator-{PORT} exec-out {json.dumps(command)}"],
                       stdin=subprocess.DEVNULL, capture_output=True, timeout=20)
    return p.stdout

def emu(command):
    subprocess.run([*SSH, f"~/Library/Android/sdk/platform-tools/adb -s emulator-{PORT} emu {command}"],
                   stdin=subprocess.DEVNULL, capture_output=True, timeout=20)

def text(command): return sh(command).decode(errors="replace")

def shot(name):
    open(f"{SHOTS}/{name}.png", "wb").write(sh("screencap -p"))

def nodes():
    xml = text("uiautomator dump /data/local/tmp/w.xml > /dev/null; cat /data/local/tmp/w.xml")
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

def find(name, last=False):
    hits = [b for n, b in nodes() if n == name or n.startswith(name + "\n") or n.startswith(name + ",")]
    return hits and hits[-1 if last else 0]

def tap(name, last=False):
    x0, y0, x1, y1 = until(f"{name!r} on screen", lambda: find(name, last))
    sh(f"input tap {(x0 + x1) // 2} {(y0 + y1) // 2}")

def key(name): sh(f"input keyevent KEYCODE_{name}")

def library(): return json.loads(text(f"run-as {APP} cat {DATA}/library.json"))

def session():
    """(state, position in seconds, title) of pulse's media session, as the lock screen sees it."""
    s = text("dumpsys media_session; echo; cat /proc/uptime")
    s, _, up = s.rpartition("\n\n")
    part = s[s.find("pulse " + APP):] if "pulse " + APP in s else ""
    m = re.search(r"state=PlaybackState \{state=(\w+)\(?(\d)?\)?, position=(\d+).*?speed=([\d.]+), updated=(\d+)", part)
    if not m: return None, 0.0, ""
    t = re.search(r"description=(.*?), ", part)
    at = int(m[3]) / 1000
    if m[1] == "PLAYING": at += float(up.split()[0]) - int(m[5]) / 1000
    return m[1], at, t[1] if t else ""

def sounding():
    """Whether Android's mixer has a running track from the app."""
    pid = text(f"pidof {APP}").strip()
    return bool(pid) and re.search(rf"^\s*\d+\s+yes\s+{pid}\b", text("dumpsys media.audio_flinger"), re.M) is not None

def playing(title=None):
    s = session()
    return s[0] == "PLAYING" and (title is None or s[2].startswith(title)) and sounding()

def seek(part):
    """Drags along the big player's position line."""
    x0, y0, x1, y1 = until("the position line", lambda: find("Position", last=True))
    y, x = (y0 + y1) // 2, int(x0 + (x1 - x0) * part)
    sh(f"input swipe {x0 + 20} {y} {x} {y} 250")

def fresh(at=None):
    """Closes the app, puts the prepared library in and opens it."""
    songs = json.load(open(f"{ROOT}/app/fixtures/songs.json"))
    albums = [("Modal Soul", ["Modal Soul", ""]),
              ("Champloo", ["samurai champloo music record departure", "samurai champloo music record impression"])]
    lib = {"queue": {"songs": [], "at": None, "repeat": "off"}, "next_id": 3, "albums": [
        {"id": i + 1, "title": t, "songs": [s for s in songs if s["album"] in a]} for i, (t, a) in enumerate(albums)]}
    sh(f"am force-stop {APP}; logcat -c; run-as {APP} rm -f {DATA}/history.json")
    packed = base64.b64encode(json.dumps(lib).encode()).decode()
    sh(f"echo {packed} | base64 -d | run-as {APP} sh -c 'cat > {DATA}/library.json'")
    launch()

def launch():
    sh(f"input keyevent KEYCODE_WAKEUP; wm dismiss-keyguard; am start -W -n {APP}/.Screen")
    until("the first screen", lambda: find("Library"))

def start_album(name="Champloo", title="mystline"):
    fresh()
    tap("Library")
    tap(name)
    tap("Play album")
    until("sound", lambda: playing(title), 20)


def play_from_library():
    start_album()
    shot("20-album-playing")
    assert library()["queue"]["at"] == 0
    tap("Now playing")
    until("the big player", lambda: find("Close"))
    time.sleep(1)
    shot("21-now-playing")

def next_song_with_the_screen_off():
    start_album()
    tap("Now playing")
    seek(0.96)
    until("the jump", lambda: session()[1] > 200)
    key("SLEEP")
    until("the screen to go off", lambda: "Asleep" in text("dumpsys power | grep mWakefulness="))
    until("the next song", lambda: playing("silver morning"), 25)
    assert "Asleep" in text("dumpsys power | grep mWakefulness=")
    before = session()[1]
    time.sleep(3)
    assert session()[1] > before + 2 and sounding(), "stopped again"
    assert library()["queue"]["at"] == 1

def plays_on_after_home():
    start_album()
    key("HOME")
    time.sleep(4)
    assert playing("mystline"), session()
    sh("cmd statusbar expand-notifications")
    time.sleep(1.5)
    shot("22-notification")
    sh("cmd statusbar collapse")

def lock_screen_buttons():
    start_album()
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
    start_album("Modal Soul", "Feather")
    tap("Lyrics")
    until("lyrics or the reason there are none", lambda: len(names()) > 12)
    time.sleep(2)
    shot("23-lyrics")

def back_closes_one_thing_at_a_time():
    start_album()
    tap("Now playing")
    until("the big player", lambda: find("Close"))
    key("BACK")
    until("the album", lambda: find("Play album"))
    sh("input swipe 2 1200 500 1200 150")
    until("the library, by the edge swipe", lambda: find("Modal Soul"))
    assert playing("mystline")

def turning_the_phone():
    start_album()
    tap("Now playing")
    until("the big player", lambda: find("Close"))
    sh("settings put system accelerometer_rotation 0; settings put system user_rotation 1")
    try:
        time.sleep(2.5)
        shot("24-turned")
        assert playing("mystline") and find("Pause"), session()
    finally:
        sh("settings put system user_rotation 0")
    time.sleep(2)
    assert playing("mystline")

def comes_back_after_being_killed():
    start_album()
    sh(f"am force-stop {APP}")
    assert not sounding()
    launch()
    until("the song", lambda: find("mystline") or find("Now playing"))
    shot("25-reopened")
    assert len(library()["queue"]["songs"]) == 4
    tap("Play")
    until("sound", lambda: playing("mystline"), 20)

def a_phone_call_pauses():
    start_album()
    emu("gsm call 5551234")
    try: until("silence", lambda: not sounding())
    finally: emu("gsm cancel 5551234")
    until("the pause to show", lambda: session()[0] == "PAUSED")

CASES = [play_from_library, next_song_with_the_screen_off, plays_on_after_home, lock_screen_buttons, lyrics,
         back_closes_one_thing_at_a_time, turning_the_phone, comes_back_after_being_killed, a_phone_call_pauses]

if __name__ == "__main__":
    os.makedirs(SHOTS, exist_ok=True)
    wanted = sys.argv[1:]
    bad = 0
    # One connection for everything, so each command doesn't have to log in again.
    line = subprocess.Popen([*SSH[:-1], "-NM", "-o", "ServerAliveInterval=5", HOST],
                            stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    for case in CASES:
        if wanted and case.__name__ not in wanted: continue
        began = time.time()
        try: case(); result = "pass"
        except (AssertionError, subprocess.TimeoutExpired) as e:
            bad += 1; result = f"FAIL {e}"; shot(f"fail-{case.__name__}")
        print(f"{case.__name__:34} {result}  ({time.time() - began:.0f} s)", flush=True)
    line.terminate()
    sys.exit(bad)
