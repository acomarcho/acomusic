#!/usr/bin/env python3
"""Plays the songs in app/fixtures/marathon.json from start to natural end on the Mac and judges the log.

Several silent copies of a `--features drive` build run side by side, each with its own data folder.
Streamed songs come from YouTube while they play. For `saved`, a first run keeps them offline, then they
play in a process that macOS keeps away from the network.

  OUT=drive scripts/build-mac.sh --features drive
  scripts/marathon.py streamed|saved [copies]     start it, about 45 minutes with 5 copies
  scripts/marathon.py judge streamed|saved        look at it, also while it runs
"""
import json, os, re, subprocess, sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
HOST = os.environ.get("MAC", "macbook")
SONGS = json.load(open(f"{ROOT}/app/fixtures/marathon.json"))
BASE = "acomusic-build/drive"
# The app may only talk to itself, which it does to hand songs to Apple's player.
SANDBOX = """sandbox-exec -p '(version 1)(allow default)(deny network*)(allow network* (local ip "localhost:*"))(allow network* (remote ip "localhost:*"))'"""


def ssh(command, stdin=None):
    p = subprocess.run(["ssh", HOST, command], input=stdin, capture_output=True, text=True, timeout=60)
    assert p.returncode == 0, p.stderr
    return p.stdout


def split(copies):
    """Groups that take about as long as each other."""
    groups = [[] for _ in range(copies)]
    for s in sorted(SONGS, key=lambda s: -s["secs"]):
        min(groups, key=lambda g: sum(x["secs"] for x in g)).append(s)
    return groups


def start(kind, copies):
    lines = [f"set -eu; cd ~/{BASE}; rm -rf run/{kind}-*"]
    for i, songs in enumerate(split(copies)):
        run = f"run/{kind}-{i}"
        lib = {"queue": {"songs": songs, "at": 0, "repeat": "off"}, "albums": [], "next_id": 1}
        lines += [f"mkdir -p {run}/root/data/dev.acomusic.app",
                  f"cat > {run}/root/data/dev.acomusic.app/library.json <<'J'\n{json.dumps(lib)}\nJ",
                  f"printf 'keep\\nuntil saved\\nquit\\n' > {run}/keep.txt",
                  f"printf 'play\\nuntil over\\nwait 2\\nquit\\n' > {run}/play.txt"]
        app = f"env RUNE_OPEN_INACTIVE=1 RUNE_DIRS_ROOT=$PWD/{run}/root %s acomusic.app/Contents/MacOS/acomusic --drive {run}/%s.txt --log {run}/%s.txt 2>>{run}/stderr.txt"
        play = app % (SANDBOX if kind == "saved" else "", "play", "log")
        keep = app % ("", "keep", "keep-log")
        lines.append(f"nohup sh -c {json.dumps((keep + '; ' if kind == 'saved' else '') + play)} > /dev/null 2>&1 < /dev/null &")
    ssh("sh -s", "\n".join(lines) + "\n")


def judge(kind):
    names = {s["id"]: s for s in SONGS}
    good = seen = 0
    for run in ssh(f"ls -d {BASE}/run/{kind}-*").split():
        log = ssh(f"cat {run}/log.txt 2>/dev/null; true")
        errors = ssh(f"grep -v ApplePersistence {run}/stderr.txt | grep -v '^fetch' | tail -3; true").strip()
        if errors: print(f"  {run} said: {errors}")
        songs = {}
        for t, at, id, state, pos, all_ in re.findall(r"^ *([\d.]+) song Some\((\d+)\) (\S+) (\w+) ([\d.]+)/([\d.]+)", log, re.M):
            songs.setdefault(id, []).append((float(t), state, float(pos), float(all_)))
        done = list(songs)[:-1] + (list(songs)[-1:] if "> quit" in log else [])
        for id, rows in songs.items():
            began = next((i for i, r in enumerate(rows) if r[2] > 0), 0)
            heard = rows[began:]
            wait = heard[0][0] - heard[0][2] - rows[0][0]
            end = max(r[2] for r in heard)
            # Wall clock that passed without the song moving on.
            lost = max(0.0, max(r[0] for r in heard if r[2] <= end and r[1] != "still") - heard[0][0] - (end - heard[0][2]))
            failed = sum(r[1] == "failed" for r in rows)
            length = names[id]["secs"]
            whole = abs(end - rows[-1][3]) < 1.2 and abs(rows[-1][3] - length) < 1.6
            state = "playing" if id not in done else "ok" if whole and not failed and lost < 0.6 else "BAD"
            good += state == "ok"; seen += state != "playing"
            print(f"  {state:7} {id} began after {wait:4.1f} s, reached {end:7.1f} of {rows[-1][3]:7.1f} (listed {length}), stood still {lost:.1f} s, failures {failed}  {names[id]['title'][:40]}")
    print(f"{kind}: {good} of {seen} finished songs played whole, {len(SONGS)} in all")


if __name__ == "__main__":
    if sys.argv[1] == "judge": judge(sys.argv[2])
    else: start(sys.argv[1], int(sys.argv[2]) if sys.argv[2:] else 5)
