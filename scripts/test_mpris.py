#!/usr/bin/env python3
"""Plays the real Linux app through a desktop's media controls (MPRIS) and reads back what the desktop is told.

It has a D-Bus, a screen and a silent speaker of its own, so it neither sees nor disturbs the ones in use, and its three songs
are the 9 s of app/fixtures/stairs.m4a, saved for offline, so it needs no network. Then come
three songs of a folder. About 10 seconds.
Needs dbus-daemon, busctl, Xvfb and pulseaudio. With playerctl there, that has to understand the app too.

  cargo build --manifest-path app/Cargo.toml && scripts/test_mpris.py
"""
import json, os, shutil, subprocess, sys, tempfile, time
from urllib.parse import unquote, urlparse

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
APP = os.environ.get("APP") or os.environ.get("CARGO_TARGET_DIR", f"{ROOT}/app/target") + "/debug/acomusic"
NAME, PATH = "org.mpris.MediaPlayer2.acomusic", "/org/mpris/MediaPlayer2"
PLAYER = "org.mpris.MediaPlayer2.Player"
SONGS = json.load(open(f"{ROOT}/app/fixtures/songs.json"))[:3]


def bus(*args):
    done = subprocess.run(["busctl", "--user", "--json=short", "--", *map(str, args)], capture_output=True, text=True)
    assert done.returncode == 0, f"{args}: {done.stderr}"
    return json.loads(done.stdout) if done.stdout.strip() else None

def get(what, of=PLAYER): return bus("get-property", NAME, PATH, of, what)["data"]
def put(what, kind, value): bus("set-property", NAME, PATH, PLAYER, what, kind, value)
def call(what, *args, of=PLAYER): bus("call", NAME, PATH, of, what, *args)
def at(): return get("Position") / 1e6
def picture():
    """How the file of the cover begins, once there is one."""
    link = song().get("mpris:artUrl")
    return open(unquote(urlparse(link).path), "rb").read(4) if link else b""
def song(): return {key: value["data"] for key, value in get("Metadata").items()}

def until(what, check, secs=8):
    end = time.time() + secs
    while time.time() < end:
        try:
            if check(): return
        except AssertionError: pass
        time.sleep(0.05)
    raise AssertionError(f"never happened: {what}. {get('PlaybackStatus')} {at():.2f} {song().get('xesam:title')}")

def near(is_, should, by, what): assert abs(is_ - should) <= by, f"{what}: {is_:.2f} should be {should:.2f}"

def pace(speed):
    """The position moves on at this speed, by the clock."""
    a, began = at(), time.time()
    time.sleep(1)
    near(at() - a, (time.time() - began) * speed, 0.25, f"one second at {speed}")


def check(heard):
    until("the app on the bus", lambda: get("Identity", "org.mpris.MediaPlayer2") == "acomusic", 20)
    until("the song from before", lambda: song().get("xesam:title") == SONGS[0]["title"])
    assert get("PlaybackStatus") == "Stopped" and get("CanPlay") and get("CanGoNext")
    call("Play")
    until("music", lambda: get("PlaybackStatus") == "Playing" and at() > 0.3)
    now = song()
    assert (now["xesam:artist"], now["xesam:album"]) == ([SONGS[0]["artist"]], SONGS[0]["album"]), now
    near(now["mpris:length"] / 1e6, 9, 0.1, "length")
    cover = now["mpris:artUrl"]
    assert cover.startswith("file:///") and "%20" in cover, cover
    # A second press of play changes nothing.
    call("Play"); pace(1)

    call("Pause")
    until("a pause", lambda: get("PlaybackStatus") == "Paused")
    a = at(); time.sleep(0.5); near(at(), a, 0.01, "paused")
    call("SetPosition", "ox", now["mpris:trackid"], 6_000_000)
    until("the jump", lambda: abs(at() - 6) < 0.1)
    call("SetPosition", "ox", "/another/song", 1_000_000)
    call("SetPosition", "ox", now["mpris:trackid"], 60_000_000)
    call("Seek", "x", -4_000_000)
    until("the jump back", lambda: abs(at() - 2) < 0.1)
    assert get("PlaybackStatus") == "Paused"
    call("PlayPause"); until("on again", lambda: get("PlaybackStatus") == "Playing" and at() > 2.2)

    put("Rate", "d", 1.5); until("the speed", lambda: get("Rate") == 1.5); time.sleep(0.4); pace(1.5)
    put("Rate", "d", 1)
    call("Next"); until("the second song", lambda: song()["xesam:title"] == SONGS[1]["title"] and at() < 2)
    call("Next"); until("the last one", lambda: song()["xesam:title"] == SONGS[2]["title"])
    assert not get("CanGoNext")
    put("LoopStatus", "s", "Playlist"); until("a next one when all repeats", lambda: get("CanGoNext") and get("LoopStatus") == "Playlist")
    put("LoopStatus", "s", "Track"); until("one to repeat", lambda: get("LoopStatus") == "Track" and not get("CanGoNext"))
    until("music", lambda: at() > 0.3)
    call("Seek", "x", 7_500_000); until("the same song again from its start", lambda: 0.2 < at() < 3)
    put("LoopStatus", "s", "None")
    call("Previous"); until("the song before", lambda: song()["xesam:title"] == SONGS[1]["title"])
    until("music", lambda: at() > 0.5)
    call("Stop"); until("the start", lambda: get("PlaybackStatus") == "Paused" and at() == 0)

    if shutil.which("playerctl"):
        ctl = lambda *args: subprocess.run(["playerctl", "-p", "acomusic", *args], capture_output=True, text=True, check=True).stdout.strip()
        assert ctl("metadata", "--format", "{{title}}|{{artist}}|{{duration(mpris:length)}}") == f"{SONGS[1]['title']}|{SONGS[1]['artist']}|0:09"
        ctl("play-pause"); until("music by playerctl", lambda: ctl("status") == "Playing")
        ctl("position", "5"); until("its jump", lambda: 5 <= float(ctl("position")) < 6)
        ctl("loop", "Playlist"); assert ctl("loop") == "Playlist"
    else: print("no playerctl here, so that wasn't tried")

    told = [json.loads(line) for line in open(heard) if line.startswith("{")]
    told = [m for m in told if m.get("type") == "signal" and m.get("path") == PATH]
    assert sum(m["member"] == "Seeked" for m in told) >= 5, [m["member"] for m in told]
    names = [name for m in told if m["member"] == "PropertiesChanged" for name in m["payload"]["data"][1]]
    assert {"Metadata", "PlaybackStatus", "Rate", "LoopStatus", "CanGoNext"} <= set(names) and "Position" not in names, set(names)
    # Each song has the length from the list first, and then that of its file.
    assert names.count("Metadata") <= 10, f"told {names.count('Metadata')} times about 5 songs"
    call("Quit", of="org.mpris.MediaPlayer2")


def check_folder(_):
    """Songs of the user's own have their picture inside, or none."""
    until("the app on the bus", lambda: song().get("xesam:title") == "CBR", 20)
    call("Play")
    until("music", lambda: get("PlaybackStatus") == "Playing" and at() > 0.3)
    until("the picture out of the file", lambda: picture()[:2] == b"\xff\xd8")
    now = song()
    assert (now["xesam:artist"], now["xesam:album"]) == (["Someone"], "Tones") and get("CanGoNext"), now
    call("Next"); until("the one without a picture", lambda: song()["xesam:title"] == "VBR")
    time.sleep(0.5); assert "mpris:artUrl" not in song(), song()
    call("Next"); until("another picture", lambda: song()["xesam:title"] == "FLAC" and picture() == b"\x89PNG")
    assert not get("CanGoNext")
    call("Previous"); until("none again", lambda: song()["xesam:title"] == "VBR" and "mpris:artUrl" not in song())
    call("Quit", of="org.mpris.MediaPlayer2")


def main():
    work = tempfile.mkdtemp(prefix="mpris-")
    started = []
    def begin(*args, out=None, **more):
        started.append(subprocess.Popen(args, stdout=out or subprocess.DEVNULL, stderr=subprocess.DEVNULL, **more))
        return started[-1]
    try:
        root = f"{work}/my music"
        data = f"{root}/data/dev.acomusic.app"
        os.makedirs(f"{data}/songs"); os.makedirs(f"{work}/run", 0o700)
        for s in SONGS:
            shutil.copy(f"{ROOT}/app/fixtures/stairs.m4a", f"{data}/songs/{s['id']}.m4a")
            for ending in ("jpg", "lyrics"): open(f"{data}/songs/{s['id']}.{ending}", "w").close()
        def library(songs, kept, folders):
            with open(f"{data}/library.json", "w") as file:
                json.dump({"queue": {"songs": songs, "at": 0, "repeat": "off", "source": None, "leaving": False}, "kept": kept, "albums": [], "folders": folders, "next_id": 1}, file)
        library(SONGS, SONGS, [])
        os.environ.update(RUNE_DIRS_ROOT=root, ACOMUSIC_OFFLINE="1", XDG_RUNTIME_DIR=f"{work}/run", HOME=work, PULSE_SERVER=f"unix:{work}/run/sound",
                          DBUS_SESSION_BUS_ADDRESS=f"unix:path={work}/run/bus")
        os.environ.pop("WAYLAND_DISPLAY", None)
        begin("dbus-daemon", "--session", "--nofork", f"--address=unix:path={work}/run/bus")
        begin("pulseaudio", "-n", "--daemonize=no", "--exit-idle-time=-1", "-L", "module-null-sink", "-L", f"module-native-protocol-unix socket={work}/run/sound auth-anonymous=1")
        read, write = os.pipe()
        begin("Xvfb", "-displayfd", str(write), "-screen", "0", "1280x900x24", pass_fds=[write])
        os.environ["DISPLAY"] = ":" + os.read(read, 9).decode().strip()
        end = time.time() + 10
        while not all(os.path.exists(f"{work}/run/{x}") for x in ("bus", "sound")): assert time.time() < end, "no bus or no sound"; time.sleep(0.05)
        heard = f"{work}/heard"
        begin("busctl", "--user", "--json=short", "monitor", "--match", f"type='signal',path='{PATH}'", out=open(heard, "w"))
        def run(steps):
            with open(f"{work}/app.log", "w") as log: app = subprocess.Popen([APP], stdout=log, stderr=log)
            started.append(app)
            try:
                steps(heard)
                assert app.wait(10) == 0, "it didn't quit well"
            except BaseException:
                print(open(f"{work}/app.log").read()[-2000:])
                raise
        run(check)
        # A folder's number is made from its place, as in `local.rs`.
        place, number = f"{ROOT}/app/fixtures/folder", 0x811c9dc5
        for b in place.encode(): number = (number ^ b) * 0x01000193 & 0xffffffff
        files = [("1 cbr.mp3", "CBR", True), ("2 vbr.mp3", "VBR", False), ("Disc/flac.flac", "FLAC", True)]
        own = [{"id": f"file:{number}/{file}", "title": title, "artist": "Someone", "album": "Tones", "secs": 4, "art": f"file:{number}/{file}?1" if art else ""} for file, title, art in files]
        # The app makes this one when it looks into a folder for the first time.
        os.makedirs(f"{data}/folders")
        library(own, [], [{"id": number, "title": "Tones", "place": place}])
        run(check_folder)
    finally:
        for p in reversed(started): p.poll() is None and p.terminate()
        for p in started: p.wait(10)
        shutil.rmtree(work)
    print("ok")

if __name__ == "__main__": main()
