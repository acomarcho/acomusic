#!/usr/bin/env python3
"""Plays the songs in app/fixtures/marathon.json from start to natural end in the Android emulator.

  scripts/marathon_android.py streamed|saved [part of parts]     like: streamed 1 2

It watches Android's own media session (what the lock screen shows) and its audio mixer twice a second or
so. For `saved` the songs are kept offline first, then the emulator loses its network. Writes one line per
song and goes on, so it can be stopped at any time. Needs a build made with ACOMUSIC_OPEN=1.
"""
import base64, json, sys, time
import test_android as t

SONGS = json.load(open(f"{t.ROOT}/app/fixtures/marathon.json"))


def split(songs, parts):
    groups = [[] for _ in range(parts)]
    for s in sorted(songs, key=lambda s: -s["secs"]):
        min(groups, key=lambda g: sum(x["secs"] for x in g)).append(s)
    # Short ones first, so results come early.
    return [g[::-1] for g in groups]


def prepare(songs, kept):
    lib = {"queue": {"songs": songs, "at": 0, "repeat": "off"}, "next_id": 1, "albums": [], "kept": songs if kept else []}
    packed = base64.b64encode(json.dumps(lib).encode()).decode()
    t.sh(f"am force-stop {t.APP}; run-as {t.APP} rm -rf {t.DATA}/songs; run-as {t.APP} mkdir -p {t.DATA}")
    for i in range(0, len(packed), 60000):
        t.sh(f"echo {packed[i:i + 60000]} | run-as {t.APP} sh -c 'cat {'>' if i == 0 else '>>'} {t.DATA}/l.b64'")
    t.sh(f"run-as {t.APP} sh -c 'base64 -d {t.DATA}/l.b64 > {t.DATA}/library.json; rm {t.DATA}/l.b64'")
    t.launch()


def watch(songs):
    good, at, rows = 0, 0, []
    asked = time.time()
    while at < len(songs):
        now = time.time()
        try: state, pos, title = t.session()
        except Exception: continue  # The connection hiccuped, not the app.
        # Android tells the title up to its first comma.
        now_at = next((i for i, s in enumerate(songs) if title and s["title"].startswith(title)), at)
        if now_at != at or state == "PAUSED" and rows and rows[-1][1] > songs[at]["secs"] - 3:
            song = songs[at]
            heard = [r for r in rows if r[1] > 0]
            if not heard or now_at not in (at, at + 1):
                print(f"BAD skipped from {song['id']} to {title}", flush=True)
                at, rows, asked = max(now_at, at + 1), [], now
                continue
            end, length = heard[-1][1], song["secs"]
            # The last look was up to two looks before the end.
            slack = min(2 * max(b[0] - a[0] for a, b in zip(heard, heard[1:])) + 1, 5)
            lost = (heard[-1][0] - heard[0][0]) - (end - heard[0][1])
            quiet = sum(not r[2] for r in heard[1:-1])
            ok = length - end < slack and lost < 1.5 and quiet == 0
            good += ok
            print(f"{'ok ' if ok else 'BAD'} {song['id']} began after {heard[0][0] - heard[0][1] - asked:4.1f} s, last seen at {end:7.1f} of {length}, "
                  f"stood still {max(lost, 0):.1f} s, silent looks {quiet} of {len(heard)}  {song['title'][:40]}", flush=True)
            at, rows, asked = at + 1, [], now
            continue
        if state == "PLAYING": rows.append((now, pos, t.sounding()))
        time.sleep(0.4)
    print(f"{good} of {len(songs)} played whole", flush=True)


if __name__ == "__main__":
    kind = sys.argv[1]
    part, parts = (int(x) for x in sys.argv[2:4]) if len(sys.argv) > 3 else (1, 1)
    songs = split(SONGS, parts)[part - 1]
    line = t.connect()
    try:
        prepare(songs, kind == "saved")
        if kind == "saved":
            t.until("every song saved", lambda: t.folder().count(".lyrics") == len(songs), 600)
            t.online(False)
        t.tap("Play")
        watch(songs)
    finally:
        t.online(True)
        line.terminate()
