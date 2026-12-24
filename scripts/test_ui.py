#!/usr/bin/env python3
"""Clicks through the real app headlessly and checks what the Blood core saved.

Each case opens a screen with saved songs (app/src/scenes.rs), taps real buttons by their key, then
looks at library.json, history.json and the words on screen. Cases run side by side, each with its own
data folder. No sound and no YouTube search are involved.

  cargo build --manifest-path app/Cargo.toml && scripts/test_ui.py
"""
import json, os, subprocess, sys, tempfile
from concurrent.futures import ThreadPoolExecutor

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
APP = f"{ROOT}/app/target/debug/acomusic"
WORK = os.path.expanduser("~/bloodtube-work/ui-tests")

SONGS = json.load(open(f"{ROOT}/app/fixtures/songs.json"))


def row(at, title):
    """The key of a song row."""
    return f"{at}-" + next(s["id"] for s in SONGS if s["title"] == title)


class Run:
    def __init__(self, folder, words):
        self.words = words
        load = lambda name: json.load(open(f"{folder}/dev.acomusic.app/{name}"))
        self.lib, self.plays = load("library.json"), load("history.json")
        self.queue = [s["title"] for s in self.lib["queue"]["songs"]]
        self.at = self.lib["queue"]["at"]
        self.albums = {a["title"]: [s["title"] for s in a["songs"]] for a in self.lib["albums"]}


def run(scene, *steps, size="1080x760"):
    """A step is a key to tap, ("double-tap", key), ("type", text) or ("key", name)."""
    events, t = [], 0.4
    for step in steps:
        if isinstance(step, str):
            events.append({"t": t, "type": "tap", "key": step})
        else:
            field = {"type": "text", "key": "name"}.get(step[0], "key")
            events.append({"t": t, "type": step[0], field: step[1]})
        t += 0.7
    with tempfile.TemporaryDirectory(dir=WORK) as d:
        json.dump(events, open(f"{d}/script.json", "w"))
        p = subprocess.run(
            [APP, "--tree", f"{d}/tree.json", "--scene", scene, "--size", size, "--script", f"{d}/script.json", "--at", str(t)],
            env=os.environ | {"RUNE_DIRS_ROOT": d, "ACOMUSIC_OFFLINE": "1"}, capture_output=True, text=True, timeout=50)
        assert p.returncode == 0, p.stderr[-600:]
        return Run(f"{d}/data", open(f"{d}/tree.json").read())


def play_from_search():
    r = run("results", row(4, "mystline"))
    assert r.queue == ["mystline"] and r.at == 0, r.queue
    assert r.plays[0]["song"]["title"] != "mystline", "only counts after a few seconds of listening"

def play_an_album_and_skip():
    r = run("album", "play-album", "bar-next", "bar-next", "bar-prev")
    assert r.queue == r.albums["Modal Soul"] and r.at == 1, (r.queue, r.at)

def next_stops_at_the_end():
    r = run("album", "row-4", "bar-next", "bar-next")
    assert r.at == 4, r.at

def repeat_goes_round():
    assert run("playing", "bar-repeat").lib["queue"]["repeat"] == "all"
    assert run("playing", "bar-repeat", "bar-repeat").lib["queue"]["repeat"] == "one"
    r = run("album", "row-4", "bar-repeat", "bar-next")
    assert r.at == 0, r.at

def add_to_an_album_and_take_out():
    r = run("add", "pick-1")
    assert r.albums["Modal Soul"][-1] == "mystline"
    r = run("add", "pick-2")
    assert "mystline" not in r.albums["Champloo"], r.albums
    r = run("album", "remove-0")
    assert len(r.albums["Modal Soul"]) == 4 and len(r.queue) == 5

def add_to_the_queue():
    r = run("add", "pick-queue")
    assert r.queue[-1] == "mystline" and r.at == 0
    assert "pick-queue" not in r.words

def take_out_of_the_queue():
    r = run("queue", "remove-1")
    assert r.queue == ["Feather (feat. Cise Starr & Akin Yai)", "Thank you (feat. Apani B)", "Music is mine", "Light on the land"] and r.at == 0, r.queue
    assert "remove-0" not in r.words
    assert len(run("queue", ("double-tap", "remove-1")).queue) == 4

def make_name_and_delete_an_album():
    r = run("library", "album-new", "album-title", ("type", "2"))
    assert "New album2" in r.albums, r.albums.keys()
    assert "Modal Soul" in run("album", "delete").albums
    assert "Modal Soul" not in run("album", "delete", "delete").albums

def a_double_tap_removes_no_more_than_one_thing():
    assert "Modal Soul" in run("album", ("double-tap", "delete")).albums
    r = run("album", ("double-tap", "remove-0"))
    assert len(r.albums["Modal Soul"]) == 4, r.albums["Modal Soul"]

def find_in_history():
    r = run("history", "history", ("type", "florin"))
    assert "Florin" in r.words and "Cassette" not in r.words

def typing_never_reaches_the_player():
    r = run("history", "history", ("type", "sea of"), ("type", " cloud"))
    assert "sea of cloud" in r.words and "Florin" not in r.words
    r = run("history", "history", ("type", "florin"), "history-clear")
    assert "Cassette" in r.words and "history-clear" not in r.words

def phone_opens_and_closes_the_player():
    r = run("playing", "bar", size="390x844")
    assert "now-play" in r.words
    r = run("now", "queue", "row-2", size="390x844")
    assert r.at == 2, r.at
    r = run("now", "close", size="390x844")
    assert "now-play" not in r.words


CASES = [play_from_search, play_an_album_and_skip, next_stops_at_the_end, repeat_goes_round, add_to_an_album_and_take_out,
         add_to_the_queue, take_out_of_the_queue, make_name_and_delete_an_album, a_double_tap_removes_no_more_than_one_thing, find_in_history, typing_never_reaches_the_player, phone_opens_and_closes_the_player]

def check(case):
    try:
        case()
        return f"pass  {case.__name__}", True
    except Exception as e:
        return f"FAIL  {case.__name__}: {type(e).__name__} {str(e)[:400]}", False

if __name__ == "__main__":
    os.makedirs(WORK, exist_ok=True)
    with ThreadPoolExecutor(6) as pool:
        out = list(pool.map(check, [c for c in CASES if not sys.argv[1:] or c.__name__ in sys.argv[1:]]))
    print("\n".join(line for line, _ in out))
    sys.exit(not all(ok for _, ok in out))
