#!/usr/bin/env python3
"""The short playback check for the Mac, about 2 minutes. Nothing here may take longer than 5.

  ACOMUSIC_QUICK=1 OUT=drive scripts/build-mac.sh --features drive; OUT=drive scripts/playback_mac.py

Three silent copies of the app play side by side, each with its own data folder:

  whole   "dead season" (88 s) streamed from start to natural end, then into the next song by itself
  saved   a song kept offline, in a process that macOS keeps away from the network: its start, a jump near the
          end, its natural end, the next song
  long    a 42 minute song streamed: a quick start, a jump near the end, its natural end

Judged by the app's log, which has the player's position twice a second. Trouble in the middle of a long song
isn't seen here.
"""
import json, os, re, subprocess, sys, time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
HOST = os.environ.get("MAC", "macbook")
SHORT, NORMAL, LONG = json.load(open(f"{ROOT}/app/fixtures/marathon.json"))
# The app may only talk to itself, which it does to hand songs to Apple's player.
SANDBOX = """sandbox-exec -p '(version 1)(allow default)(deny network*)(allow network* (local ip "localhost:*"))(allow network* (remote ip "localhost:*"))'"""
KEEP = ["keep", "until saved", "quit"]
PARTS = {
    "whole": ([SHORT, NORMAL], [("", ["play", "until playing 0", "wait 80", "until playing 1", "wait 3", "quit"])]),
    "saved": ([NORMAL, SHORT], [("", KEEP), (SANDBOX, ["play", "until playing 0", "wait 5", "seek-end 6", "until playing 1", "wait 3", "quit"])]),
    "long": ([LONG], [("", ["play", "until playing 0", "wait 2", "seek-end 8", "until over", "wait 1", "quit"])]),
}


def run():
    out = os.environ.get("OUT", "drive")
    if not re.fullmatch(r"[a-zA-Z0-9_-][a-zA-Z0-9_.-]*", out):
        raise ValueError("OUT needs a folder name")
    lines = [f"set -eu; cd ~/acomusic-build/{out}; rm -rf run/playback-*"]
    for name, (songs, steps) in PARTS.items():
        at, lib = f"run/playback-{name}", {"queue": {"songs": songs, "at": 0, "repeat": "off"}, "albums": [], "next_id": 1}
        lines += [f"mkdir -p {at}/root/data/dev.acomusic.app", f"cat > {at}/root/data/dev.acomusic.app/library.json <<'J'\n{json.dumps(lib)}\nJ"]
        commands = []
        for i, (box, script) in enumerate(steps):
            lines.append(f"cat > {at}/{i}.txt <<'J'\n" + "\n".join(script) + "\nJ")
            commands.append(f"env RUNE_OPEN_INACTIVE=1 RUNE_DIRS_ROOT=$PWD/{at}/root {box} acomusic.app/Contents/MacOS/acomusic --drive {at}/{i}.txt --log {at}/log.txt 2>>{at}/stderr.txt")
        lines.append(f"( {'; '.join(commands)} ) &")
    lines += ["wait"] + [f"echo '== {n}'; cat run/playback-{n}/log.txt" for n in PARTS]
    p = subprocess.run(["ssh", "-o", "ServerAliveInterval=10", HOST, "sh -s"], input="\n".join(lines), capture_output=True, text=True, timeout=300)
    assert p.returncode == 0, p.stderr
    return dict(zip(PARTS, re.split(r"^== \w+\n", p.stdout, flags=re.M)[1:]))


def judge(name, log):
    song = PARTS[name][0][0]
    assert "TIMED OUT" not in log and " failed " not in log, "gave up:\n" + log[-600:]
    rows = [(float(at), id, state, float(pos), float(length)) for at, id, state, pos, length in
            re.findall(r"^ *([\d.]+) song Some\(\d+\) (\S+) (\w+) ([\d.]+)/([\d.]+)", log, re.M)]
    mine = [r for r in rows if r[1] == song["id"] and r[2] == "playing"]
    began = mine[0][0] - mine[0][3]
    # What came after the jump, if there is one.
    jump = next((i for i, (a, b) in enumerate(zip(mine, mine[1:])) if b[3] - a[3] > b[0] - a[0] + 2), None)
    ran = mine[jump + 1:] if jump is not None else mine
    lost = ran[-1][0] - ran[0][0] - (ran[-1][3] - ran[0][3])
    print(f"    {name}: sound after {began:.1f} s, ran from {ran[0][3]:.1f} to {ran[-1][3]:.1f} of {ran[-1][4]:.1f} s, stood still {max(lost, 0):.1f} s")
    assert (jump is None) == (name == "whole"), "a jump that wasn't asked for, or none"
    assert began < 5, "a slow start"
    assert ran[-1][4] - ran[-1][3] < 1 and abs(ran[-1][4] - song["secs"]) < 1.6, "it ended early"
    assert lost < 0.6, "it stood still"
    if name != "long":
        after = next(r for r in rows if r[1] != song["id"] and r[2] == "playing")
        gap = after[0] - after[3] - (ran[-1][0] + ran[-1][4] - ran[-1][3])
        assert gap < 1.5, f"the next song came {gap:.1f} s late"


if __name__ == "__main__":
    began, bad = time.time(), 0
    for name, log in run().items():
        try: judge(name, log); print(f"pass  {name}")
        except AssertionError as e: bad += 1; print(f"FAIL  {name}: {e}")
    print(f"{len(PARTS)} parts, {bad} failed, {time.time() - began:.0f} s")
    sys.exit(bad)
