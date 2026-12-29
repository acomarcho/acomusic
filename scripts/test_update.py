#!/usr/bin/env python3
"""Updates the real app on Linux, headlessly, from a folder of releases, and starts the new version.

The new version is a script that writes down how it was started. Each case has its own copy of the app.

  cargo build --manifest-path app/Cargo.toml && scripts/test_update.py
"""
import io, json, os, platform, re, subprocess, sys, tarfile, tempfile, time
from concurrent.futures import ThreadPoolExecutor

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
TARGET = os.environ.get("CARGO_TARGET_DIR", f"{ROOT}/app/target") + "/debug"
VERSION = re.search(r'^version = "(.*)"', open(f"{ROOT}/app/Cargo.toml").read(), re.M)[1]
KIND = f"linux-{platform.machine()}.tar.gz"


def update(script="#!/bin/sh\n", version="9.9.9", readonly=False, restart=False):
    """Presses the row in the settings, twice with `restart`. Gives the words on screen, what is in the app's place now, and
    how the new one was started."""
    with tempfile.TemporaryDirectory(dir=TARGET, prefix="update-") as d:
        for folder in ["bin", "releases"]: os.mkdir(f"{d}/{folder}")
        with tarfile.open(f"{d}/releases/acomusic-{version}-{KIND}", mode="w:gz") as tar:
            info = tarfile.TarInfo(f"acomusic-{version}/bin/acomusic")
            info.size, info.mode = len(script), 0o755
            tar.addfile(info, io.BytesIO(script.encode()))
        # Another name for the same file costs no room, and giving that name away leaves the first one alone.
        os.link(f"{TARGET}/acomusic", f"{d}/bin/acomusic")
        if readonly: os.chmod(f"{d}/bin", 0o555)
        taps = [{"t": t, "type": "tap", "key": key} for t, key in [(2, "nav-settings"), (3, "version"), (6, "version")][:3 if restart else 2]]
        json.dump(taps, open(f"{d}/script.json", "w"))
        p = subprocess.run([f"{d}/bin/acomusic", "--tree", f"{d}/tree.json", "--size", "390x844", "--script", f"{d}/script.json", "--at", "7", "--realtime"],
            env=os.environ | {"RUNE_DIRS_ROOT": f"{d}/data", "ACOMUSIC_RELEASES": f"{d}/releases", "STARTED": f"{d}/started"}, capture_output=True, text=True, timeout=50)
        if readonly: os.chmod(f"{d}/bin", 0o755)
        assert p.returncode == 0, p.stderr[-600:]
        for _ in range(30):
            if not restart or os.path.exists(f"{d}/started"): break
            time.sleep(0.1)
        assert os.listdir(f"{d}/bin") == ["acomusic"], os.listdir(f"{d}/bin")
        read = lambda name: open(f"{d}/{name}").read() if os.path.exists(f"{d}/{name}") else ""
        return read("tree.json"), None if os.path.samefile(f"{d}/bin/acomusic", f"{TARGET}/acomusic") else read("bin/acomusic"), read("started")


def a_new_version_takes_the_place_of_this_one():
    script = '#!/bin/sh\n[ "$1" = --version ] || echo "after $RUNE_RELAUNCH_AFTER" > "$STARTED"\n'
    words, now, _ = update(script)
    assert "Restart to use 9.9.9" in words and now == script, words[-300:]
    started = update(script, restart=True)[2]
    assert re.fullmatch(r"after \d+\n", started), started


def one_that_does_not_start_changes_nothing():
    words, now, _ = update(script="#!/bin/sh\nexit 1\n")
    assert now is None and "Download 9.9.9" in words, words[-300:]


def without_the_right_to_change_it_there_is_the_page():
    words, now, _ = update(readonly=True)
    assert now is None and "Download 9.9.9" in words, words[-300:]


def the_newest_has_nothing_to_offer():
    words, now, _ = update(version=VERSION)
    assert now is None and "Up to date" in words, words[-300:]


CASES = [a_new_version_takes_the_place_of_this_one, one_that_does_not_start_changes_nothing, without_the_right_to_change_it_there_is_the_page, the_newest_has_nothing_to_offer]


def check(case):
    try:
        case()
        return f"pass  {case.__name__}", True
    except Exception as e:
        return f"FAIL  {case.__name__}: {type(e).__name__} {str(e)[:500]}", False


if __name__ == "__main__":
    with ThreadPoolExecutor() as pool: out = list(pool.map(check, CASES))
    print("\n".join(line for line, _ in out))
    sys.exit(not all(ok for _, ok in out))
