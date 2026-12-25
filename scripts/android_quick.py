#!/usr/bin/env python3
"""Ten quick presses of Next on songs that are on the phone, three times over, in the emulator. About a minute.

  scripts/android-emu.sh; ACOMUSIC_OPEN=1 scripts/build-android.sh --install; scripts/android_quick.py

Such a song starts at once, so each press makes a player and drops it again. Afterwards the last song has to play
on, alone, and none of the ones passed over may be in the history.
"""
import base64, importlib, json, os, re, time

t = importlib.import_module(os.environ.get("ACOMUSIC_ANDROID_TESTS", "test_android"))
SONGS = [s for s in json.load(open(f"{t.ROOT}/app/fixtures/songs.json")) if s["title"] in ("dead season", "nujabes", "mystline", "silver morning")]


def tracks():
    """How many sounds Android's mixer gets from the app right now."""
    pid = t.text(f"pidof {t.APP}").strip()
    return len(re.findall(rf"^\s*\d+\s+yes\s+{pid}\b", t.text("dumpsys media.audio_flinger"), re.M))


def ten_presses(pause):
    at, app = t.library()["queue"]["at"], t.text(f"pidof {t.APP}").strip()
    began = time.time()
    # With a pause each song passed over gets a player that is dropped again. Without one most never get that far.
    said = t.text(f"input keyevent --delay {pause}" + " KEYCODE_MEDIA_NEXT" * 10)
    assert "rror" not in said, said
    took = time.time() - began
    want = (at + 10) % len(SONGS)
    t.until("all ten presses", lambda: t.library()["queue"]["at"] == want, 5)
    t.until("the last song", lambda: t.playing(SONGS[want]["title"]), 5)
    first = t.session()[1]
    time.sleep(2)
    state, now, title = t.session()
    assert state == "PLAYING" and now > first + 1, f"stuck at {now:.1f} s, {state}"
    assert title.startswith(SONGS[want]["title"]), f"plays {title}"
    assert tracks() == 1, f"{tracks()} songs sound at once"
    assert t.text(f"pidof {t.APP}").strip() == app, "the app was restarted"
    print(f"    ten presses in {took:.1f} s, {title!r} plays on")


line = t.connect()
assert len(SONGS) == 4
lib = {"queue": {"songs": SONGS, "at": 0, "repeat": "all"}, "next_id": 1, "albums": [], "kept": SONGS}
packed = base64.b64encode(json.dumps(lib).encode()).decode()
t.sh("svc wifi enable; svc data enable")
t.sh(f"am force-stop {t.APP}; run-as {t.APP} mkdir -p {t.DATA}; run-as {t.APP} rm -f {t.DATA}/history.json; "
     f"echo {packed} | base64 -d | run-as {t.APP} sh -c 'cat > {t.DATA}/library.json'")
t.launch()
t.until("the songs saved", lambda: t.folder().count(".lyrics") == len(SONGS), 90)
t.online(False)
try:
    t.tap("Play")
    t.until("sound", lambda: t.playing(), 10)
    for pause in (150, 0, 250): ten_presses(pause)
    history = t.text(f"run-as {t.APP} cat {t.DATA}/history.json 2>/dev/null")
    # The first and third song were left playing, the other two only passed over.
    heard = [s["title"] for s in SONGS if s["id"] in history]
    assert set(heard) <= {SONGS[0]["title"], SONGS[2]["title"]}, f"history has {heard}"
    assert history.count('"at_ms"') <= 3, history
    print(f"pass, history has {heard}")
finally:
    t.online(True)
    t.key("MEDIA_PAUSE")
    line.terminate()
