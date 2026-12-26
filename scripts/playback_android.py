#!/usr/bin/env python3
"""The short playback check for Android, about 2 minutes on two emulators. Nothing here may take longer than 5.

  ACOMUSIC_EMU_PORT=5582,5592 scripts/playback_android.py [whole] [jumps]

  whole   "dead season" (88 s) streamed from start to natural end, then into the next song by itself
  jumps   a saved song with the network off: its start, a jump near the end, its natural end, the next song.
          Then a 42 minute song streamed: a quick start, a jump near the end, its natural end.

Every song is judged by Android's own log, which has the exact time and position of each change, so slow or
lost connections to the emulator don't count. Trouble in the middle of a long song isn't seen here.
Needs a build made with ACOMUSIC_OPEN=1.
"""
import base64, datetime, importlib, json, os, re, subprocess, sys, time

# The same helpers, or a copy of them for other emulators.
t = importlib.import_module(os.environ.get("ACOMUSIC_ANDROID_TESTS", "test_android"))
SHORT, NORMAL, LONG = json.load(open(f"{t.ROOT}/app/fixtures/marathon.json"))


def put_in(songs, kept=False):
    """Opens the app on these songs, with none of them on the device."""
    lib = {"queue": {"songs": songs, "at": 0, "repeat": "off"}, "next_id": 1, "albums": [], "kept": songs if kept else []}
    packed = base64.b64encode(json.dumps(lib).encode()).decode()
    t.sh(f"am force-stop {t.APP}; run-as {t.APP} mkdir -p {t.DATA}; run-as {t.APP} rm -rf {t.DATA}/songs; "
         f"echo {packed} | base64 -d | run-as {t.APP} sh -c 'cat > {t.DATA}/library.json'")
    t.launch()


def name(song):
    """The title as far as Android's media session tells it."""
    return song["title"].split(", ")[0]


def play(song, open_player=False):
    """Presses play on this song. Returns the time on the emulator's clock, just before."""
    if open_player: t.open_player()
    button = t.until("the play button", lambda: t.find("Play"))
    began = t.text("date '+%m-%d %H:%M:%S.%N'").strip()[:18]
    t.tap(button)
    t.until("sound", lambda: t.playing(), 20)
    assert t.playing(name(song)), f"{name(song)} was passed over for {t.session()[2]}"
    return began


def changes(since):
    """(time, state, position, clock speed) of every change after `since`, as Android logged them."""
    form = r"^(\d\d-\d\d [\d:.]+).*state=(\w+)\(\d\), position=(\d+).*speed=([\d.]+)"
    seen = [m.groups() for m in re.finditer(form, t.text("logcat -d -s MediaSessionService"), re.M) if m[1] >= since]
    return [(datetime.datetime.strptime("2000-" + at, "%Y-%m-%d %H:%M:%S.%f"), state, int(pos) / 1000, float(speed)) for at, state, pos, speed in seen]


def judge(what, since, song, jump, last):
    """Whether `song` ran to its end. Prints what the log says."""
    seen = changes(since)
    pressed = datetime.datetime.strptime("2000-" + since[:18], "%Y-%m-%d %H:%M:%S.%f")
    runs = [c for c in seen if c[1] == "PLAYING" and c[3] == 1]
    assert runs, "it never ran"
    began = (runs[0][0] - pressed).total_seconds()
    # The next song begins at 0 again. After the last one the player pauses.
    after = [c for c in seen if c[0] > runs[0][0] + datetime.timedelta(seconds=5) and (c[1] == "PAUSED" if last else c[2] == 0)]
    assert after, "no end"
    end = after[0][0]
    waits = [c for c in seen if runs[0][0] < c[0] < end and c[3] == 0]
    here = [c for c in runs if c[0] < end]
    left, ran = song["secs"] - here[-1][2], (end - here[-1][0]).total_seconds()
    print(f"    {what}: sound after {began:.1f} s, from {here[-1][2]:.1f} s on it had {left:.1f} s left and ran {ran:.1f} s"
          + (f", waited for bytes {len(waits)} times" if waits else ""))
    # YouTube rounds lengths up, by up to a second.
    assert began < 6, "a slow start"
    assert abs(ran - left) < 1.5, "it ended early or stood still"
    assert (here[-1][2] > 1) == jump, "it jumped by itself" if not jump else "it never jumped"
    if not last:
        gap = next((c for c in runs if c[0] >= end), None)
        assert gap and (gap[0] - end).total_seconds() < 1.5, "the next song came late"


# Android gets the new title just before the new position, so right after a change the old song's position still shows.
def whole():
    put_in([SHORT, NORMAL])
    since = play(SHORT)
    time.sleep(SHORT["secs"] - 5)
    t.until("the next song", lambda: t.playing(name(NORMAL)) and 2 < t.session()[1] < 30, 40)
    judge("streamed whole", since, SHORT, jump=False, last=False)


def jumps():
    put_in([NORMAL, SHORT], kept=True)
    t.until("both songs saved", lambda: t.folder().count(".lyrics") == 2, 60)
    t.online(False)
    try:
        since = play(NORMAL, open_player=True)
        time.sleep(4)
        t.seek(0.96)
        t.until("the next song", lambda: t.playing(name(SHORT)) and 2 < t.session()[1] < 30, 40)
        judge("saved, no network", since, NORMAL, jump=True, last=False)
    finally: t.online(True)
    t.key("MEDIA_PAUSE")
    put_in([LONG])
    since = play(LONG, open_player=True)
    time.sleep(2)
    t.seek(0.996)
    t.until("the end", lambda: t.session()[0] == "PAUSED", 90)
    judge("42 minutes", since, LONG, jump=True, last=True)


if __name__ == "__main__":
    names, began = sys.argv[1:] or ["whole", "jumps"], time.time()
    if len(names) > 1 and len(t.PORTS) > 1:
        runs = [subprocess.Popen([sys.executable, "-u", __file__, n], env={**os.environ, t.VAR: port}) for n, port in zip(names, t.PORTS)]
        bad = sum(r.wait() != 0 for r in runs)
    else:
        bad, line = 0, t.connect()
        t.online(True)
        for n in names:
            try: globals()[n](); print(f"pass  {n}")
            except AssertionError as e: bad += 1; t.shot(f"fail-{n}"); print(f"FAIL  {n}: {e}")
        t.sh("svc wifi enable")
        line.terminate()
        sys.exit(bad)
    print(f"{len(names)} parts, {bad} failed, {time.time() - began:.0f} s")
    sys.exit(bad)
