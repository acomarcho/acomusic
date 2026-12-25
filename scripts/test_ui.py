#!/usr/bin/env python3
"""Clicks through the real app headlessly and checks what the Blood core saved.

Each case opens a screen with saved songs (app/src/scenes.rs), taps real buttons by their key, then
looks at library.json, history.json and the words on screen. Cases run side by side, each with its own
data folder. No sound is involved, and searches are answered from saved replies.

  cargo build --manifest-path app/Cargo.toml && scripts/test_ui.py
"""
import json, os, re, shutil, subprocess, sys, tempfile
from contextlib import nullcontext
from concurrent.futures import ThreadPoolExecutor
from functools import partial
from threading import Semaphore

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
APP = os.environ.get("CARGO_TARGET_DIR", f"{ROOT}/app/target") + "/debug/acomusic"
WORK = os.path.expanduser("~/bloodtube-work/ui-tests")

SONGS = json.load(open(f"{ROOT}/app/fixtures/songs.json"))
MORE = json.load(open(f"{ROOT}/app/fixtures/more.json"))
ROW = 64
# With a real clock, a busy computer draws too late for the next tap.
REAL_CLOCKS = Semaphore(10)


def row(at, title):
    """The key of a song row."""
    return f"{at}-" + next(s["id"] for s in SONGS if s["title"] == title)


class Run:
    def __init__(self, folder, words):
        self.words = words
        # Neither file is there before the first change.
        load = lambda name, empty: json.load(open(f"{folder}/dev.acomusic.app/{name}")) if os.path.exists(f"{folder}/dev.acomusic.app/{name}") else empty
        self.lib = load("library.json", {"queue": {"songs": [], "at": None}, "albums": [], "searches": []})
        self.plays = load("history.json", [])
        self.queue = [s["title"] for s in self.lib["queue"]["songs"]]
        self.at = self.lib["queue"]["at"]
        self.albums = {a["title"]: [s["title"] for s in a["songs"]] for a in self.lib["albums"]}
        asked = f"{folder}/../searches/lyrics/asked"
        self.asked_lyrics = open(asked).read().split() if os.path.exists(asked) else []
        self.asked = [json.load(open(f"{folder}/../searches/{n}")) for n in sorted(os.listdir(f"{folder}/../searches")) if n.endswith(".asked")]
        # Search rows in view as {key: top}, and how many rows the whole list has.
        found = {e["path"].split("/results/")[1]: e["rect"] for e in json.loads(words)["elements"] if "/results/rows" in e["path"]}
        box = next((e["rect"] for e in json.loads(words)["elements"] if e.get("key") == "results"), None)
        self.rows = {k[5:]: r[1] for k, r in found.items() if k.count("/") == 1 and r[1] + r[3] > box[1] and r[1] < box[1] + box[3]}
        self.count = found["rows"][3] / ROW if found else 0
        self.loading = "more" in self.rows and "load-more" not in words
        self.all = json.loads(words)["elements"]

    def box(self, key):
        """Where the element with this key is, or None."""
        return next((e["rect"] for e in self.all if e.get("key") == key), None)

    def inside(self, layer):
        """Tells whether a path belongs to the layer with this key."""
        top = next((e["path"] for e in self.all if e.get("key") == layer), None)
        return lambda path: top is not None and (path + "/").startswith(top + "/")

    def controls(self):
        """All that can be pressed, dragged or typed in, as {path: rect}."""
        return {e["path"]: e["rect"] for e in self.all if e["focusable"] or e.get("role") in ("button", "checkbox", "slider", "textbox")}


def words(id):
    """Lyrics no other song has, with a line every 10 seconds from the 5th on."""
    return {"synced": True, "source": "a test", "lines": [{"ms": 5000 + 10_000 * i, "text": f"{id} line {i}"} for i in range(40)]}

def run(scene, *steps, size="1080x760", searches=(), slow={}, down=(), here=(), live=False):
    """A step is a key to tap, ("double-tap", key), ("type", text), ("key", name), ("scroll", points) in
    the results, ("drag", key, points) from its middle to the right,
    ("flick", key, other) pressing on one and letting go on the other without a move between, ("focus", key), ("file", path) to answer the system's file window with (None cancels), ("wait", seconds), or a dict: an event as
    Rune's scripts have it.
    `searches` answers each search or page in turn. The lyrics of a song are `words(id)`: after the milliseconds `slow` has for
    it, not at all for those in `down`, and from the phone, with the song itself, for those in `here`. With `live` the clock is a real one."""
    # With a real clock the app needs a moment to open, or two taps fall into its first frame.
    events, t = [], 1.2 if live else 0.4
    for step in steps:
        if isinstance(step, str):
            events.append({"t": t, "type": "tap", "key": step})
        elif isinstance(step, dict):
            events.append({"t": t} | step)
            t -= 0.7 - step.get("gap", 0.7)
        elif step[0] == "scroll":
            events.append({"t": t, "type": "scroll", "key": "results", "dy": -step[1]})
        elif step[0] == "drag":
            events.append({"t": t, "type": "drag", "key": step[1], "dx": step[2]})
        elif step[0] == "flick":
            events += [{"t": t, "type": "down", "key": step[1]}, {"t": t + 0.05, "type": "up", "key": step[2]}]
        elif step[0] == "focus":
            events.append({"t": t, "focus_key": step[1]})
        elif step[0] == "wait":
            t += step[1] - 0.7
        elif step[0] == "file":
            events.append({"t": t, "type": "file-dialog", "path": step[1]} if step[1] else {"t": t, "type": "file-dialog-cancel"})
        else:
            field = {"type": "text", "key": "name"}.get(step[0], "key")
            events.append({"t": t, "type": step[0], field: step[1]})
        t += 0.7
    with tempfile.TemporaryDirectory(dir=WORK) as d:
        json.dump(events, open(f"{d}/script.json", "w"))
        os.makedirs(f"{d}/searches/lyrics")
        for song in SONGS:
            answer = {"err": "can't reach YouTube"} if song["id"] in down else {"ok": words(song["id"])}
            # Without a real clock nobody can tell when they would arrive.
            json.dump(answer | {"wait_ms": slow.get(song["id"], 0) if live else 60_000}, open(f"{d}/searches/lyrics/{song['id']}.json", "w"))
        os.makedirs(f"{d}/data/dev.acomusic.app/songs")
        for id in here:
            shutil.copy(f"{ROOT}/app/fixtures/stairs.m4a", f"{d}/data/dev.acomusic.app/songs/{id}.m4a")
            json.dump(words(id), open(f"{d}/data/dev.acomusic.app/songs/{id}.lyrics", "w"))
        for i, reply in enumerate(searches, 1):
            json.dump(reply, open(f"{d}/searches/{i}.json", "w"))
        real = live or bool(searches) or any(s[0] == "file" for s in steps if not isinstance(s, dict))
        with REAL_CLOCKS if real else nullcontext(): p = subprocess.run(
            [APP, "--tree", f"{d}/tree.json", "--scene", scene, "--size", size, "--script", f"{d}/script.json", "--at", str(t)] + ["--realtime"] * real,
            env=os.environ | {"RUNE_DIRS_ROOT": d, "ACOMUSIC_OFFLINE": "1", "ACOMUSIC_SEARCHES": f"{d}/searches"}, capture_output=True, text=True, timeout=50)
        said = "\n".join(line for line in p.stderr.splitlines() if "unkeyed sibling" not in line and not line.startswith("ALSA"))
        assert p.returncode == 0, f"exit {p.returncode}: {said[-600:]}"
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

# "Late night" has three songs. Its tile, then its play button.
LATE = ["album-3", "play-album"]

def add(*rows):
    """Puts these search results in "Late night", or takes them out."""
    return ["nav-search"] + [step for i in rows for step in (f"add-{i}", "pick-3", ("key", "Escape"))]

def songs_added_while_an_album_plays_join_it():
    r = run("library", *LATE, "bar-repeat", *add(0, 1, 2, 3))
    assert len(r.queue) == 7 and r.queue == r.albums["Late night"] and r.at == 0, r.queue
    r = run("library", *LATE, "bar-repeat", *add(0, 1, 2, 3), *["bar-next"] * 6)
    assert r.at == 6, r.at
    r = run("library", *LATE, "bar-repeat", *add(0, 1, 2, 3), *["bar-next"] * 7)
    assert r.at == 0, r.at

def songs_taken_out_while_an_album_plays_leave_it():
    # The one that plays stays until the music moves on.
    r = run("library", *LATE, *add(0, 1), "nav-library", "album-3", "remove-1", "remove-0")
    assert len(r.queue) == 4 and r.at == 0 and r.queue[1:] == r.albums["Late night"], r.queue
    r = run("library", *LATE, *add(0, 1), "nav-library", "album-3", "remove-1", "remove-0", "bar-next")
    assert len(r.queue) == 3 and r.at == 0 and r.queue == r.albums["Late night"], r.queue
    r = run("library", *LATE, "delete", "delete")
    assert r.queue == ["Spiritual State"] and "Late night" not in r.albums, r.queue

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

def keep_songs_offline():
    kept = lambda r: [s["title"] for s in r.lib["kept"]]
    r = run("add", "pick-offline")
    assert kept(r) == ["mystline"], kept(r)
    assert kept(run("add", "pick-offline", "pick-offline")) == []
    r = run("album", "keep-album")
    assert kept(r) == r.albums["Modal Soul"], kept(r)
    assert kept(run("album", "keep-album", "keep-album")) == []
    assert kept(run("now", "keep")) == ["Feather (feat. Cise Starr & Akin Yai)"]

def the_offline_page():
    assert "Offline" not in run("library").words
    r = run("offline-library", "offline", "play-offline")
    assert len(r.queue) == 5 and r.at == 0, r.queue
    r = run("offline", ("double-tap", "remove-0"))
    assert len(r.lib["kept"]) == 4 and len(r.albums["Modal Soul"]) == 5, "only its file goes, not its place in the album"
    r = run("offline", "row-2", size="390x844")
    assert r.at == 2, r.at

def keep(row):
    """Keeps this search result offline, or lets go of it."""
    return ["nav-search", f"add-{row}", "pick-offline", ("key", "Escape")]

def songs_kept_while_the_offline_page_plays_join_it():
    for start, at in ("play-offline", 0), ("row-1", 1):
        r = run("offline", start, "bar-repeat", *keep(4))
        assert len(r.queue) == 6 and r.queue == [s["title"] for s in r.lib["kept"]] and r.at == at, (r.queue, r.at)
    r = run("offline", "row-4", "bar-repeat", *keep(4), "bar-next", "bar-next")
    assert r.at == 0, r.at

def songs_let_go_while_the_offline_page_plays_leave_it():
    r = run("offline", "play-offline", "remove-1", "remove-0")
    assert len(r.queue) == 4 and r.at == 0 and r.queue[1:] == [s["title"] for s in r.lib["kept"]], r.queue
    r = run("offline", "play-offline", "nav-library", "album-1", "keep-album")
    assert len(r.queue) == 1 and r.lib["kept"] == [] and len(r.albums["Modal Soul"]) == 5, r.queue

def exported(*picks, size="1080x760"):
    """Exports these albums from the library and returns the path of the file, its content and the run."""
    path = tempfile.mktemp(".json", dir=FILES)
    r = run("library", "export", *picks, "export-picked", ("file", path), size=size)
    return path, json.load(open(path)), r

def export_one_some_or_all_albums():
    titles = lambda picks: [a["title"] for a in exported(*picks)[1]["albums"]]
    assert titles(["album-2"]) == ["Champloo"]
    assert titles(["album-3", "album-1"]) == ["Modal Soul", "Late night"]
    assert titles(["pick-all"]) == ["Modal Soul", "Champloo", "Late night"]
    assert titles(["pick-all", "album-1"]) == ["Champloo", "Late night"]
    # Nothing ticked: no file window opens, so the next tick still lands.
    assert "1 album" in run("library", "export", "pick-all", "pick-all", "export-picked", "album-1").words

def albums_move_to_a_fresh_install():
    for size in ["1080x760", "390x844"]:
        path, file, old = exported("pick-all", size=size)
        assert "Exported 3 albums" in old.words and "pick-all" not in old.words
        new = run("empty", "nav-library", "import", ("file", path), size=size)
        assert "Added 3 albums" in new.words
        content = lambda r: [(a["title"], a["songs"]) for a in r.lib["albums"]]
        assert content(new) == content(old) == [(a["title"], a["songs"]) for a in file["albums"]]
        assert "export" in new.words and len(new.albums["Modal Soul"]) == 5

# An app without data that just got the albums of a file. Nothing plays there, so no other notice gets in the way.
def moved(path, *steps): return run("empty", "nav-library", "import", ("file", path), *steps)

def importing_again_doubles_nothing():
    path, _, old = exported("pick-all")
    assert run("library", "import", ("file", path)).lib == old.lib
    r = moved(path, "import", ("file", path))
    assert "Nothing new in this file" in r.words and len(r.albums) == len(r.lib["albums"]) == 3
    # One album is gone and one lacks a song.
    r = moved(path, "album-2", "delete", "delete", "album-1", "remove-0", "back", "import", ("file", path))
    assert "Added 1 album, updated 1" in r.words
    assert {t: sorted(s) for t, s in r.albums.items()} == {t: sorted(s) for t, s in old.albums.items()}, r.albums

def a_wrong_file_or_none_changes_nothing():
    path, _, _ = exported("pick-all")
    before = moved(path).lib
    r = moved(path, "import", ("file", f"{ROOT}/app/fixtures/songs.json"))
    assert "this isn't an acomusic album file" in r.words and r.lib == before
    r = moved(path, "import", ("file", f"{ROOT}/app/fixtures/song-head.m4a"))
    assert "couldn't read the file" in r.words and r.lib == before
    assert moved(path, "import", ("file", None)).lib == before
    r = moved(path, "export", "album-1", "export-picked", ("file", "/nowhere/albums.json"))
    assert "couldn't save the file" in r.words and "1 album" in r.words, "the ticks stay, to try again"
    assert "1 album" in moved(path, "export", "album-1", "export-picked", ("file", None)).words

# From end to end the needle has 428 points on a desktop, and 290 on a phone.
SEMITONE, STEP, PHONE_STEP = 428 / 14, 428 / 30, 290 / 30

def tune(r): return r.lib["tune"]["semitones"], r.lib["tune"]["percent"]

def sliders_stop_at_semitones_and_twentieths():
    r = run("playing", "bar-tune", ("drag", "pitch-slider", 3.3 * SEMITONE), ("drag", "speed-slider", 3.2 * STEP))
    assert tune(r) == (3, 140), tune(r)
    # As far as the hand goes, and further.
    r = run("tune", ("drag", "pitch-slider", -500), ("drag", "speed-slider", 500))
    assert tune(r) == (-7, 200), tune(r)
    r = run("tune", ("drag", "speed-slider", -4.8 * PHONE_STEP), size="390x844")
    assert tune(r) == (0, 100), "a tap or a drag that ends at 1 changes nothing"
    r = run("tune", ("flick", "pitch-slider", "pitch-value"))
    assert tune(r)[0] > 3, "a finger too quick for a move still sets where it lets go"

def exact_values_can_be_typed_and_nonsense_changes_nothing():
    r = run("tune", "speed-value", ("type", "1.15"), ("key", "Enter"), "pitch-value", ("type", "-4"), ("key", "Enter"))
    assert tune(r) == (-4, 115) and "speed-typed" not in r.words and "pitch-typed" not in r.words, tune(r)
    # Leaving the box takes the value too.
    assert tune(run("tune", "speed-value", ("type", "0,85"), "pitch-value")) == (0, 85)
    assert tune(run("tune-on", "speed-value", ("type", "1.7"), ("key", "Escape"))) == (3, 125)
    for typed, percent in {"fast": 125, "99": 200, "0": 50, "-3": 50, "1e400": 125}.items():
        r = run("tune-on", "speed-value", ("type", typed), ("key", "Enter"))
        assert tune(r) == (3, percent), (typed, tune(r))

def what_is_changed_shows_beside_the_artist():
    shown = lambda *steps: [w in run("tune-cover", *steps).words.replace("\\u00d7", "×") for w in ("+3", "1.25×")]
    assert shown() == [True, True]
    assert shown("tune", "tune-reset", "tune") == [False, False]

def small_steps_and_keys():
    assert tune(run("tune", "speed-up", "speed-up", "pitch-down")) == (-1, 110), "without opening a text box"
    r = run("tune", "speed-value", "speed-up", "speed-up", "speed-down", "speed-up", "pitch-value", "pitch-down")
    assert tune(r) == (-1, 110), tune(r)
    r = run("tune", ("focus", "speed-slider"), ("key", "ArrowRight"), ("focus", "pitch-slider"), ("key", "ArrowLeft"), ("key", "ArrowDown"))
    assert tune(r) == (-2, 105), tune(r)
    r = run("tune", ("focus", "speed-slider"), ("key", "End"), ("focus", "pitch-slider"), ("key", "Home"))
    assert tune(r) == (-7, 200), tune(r)
    # Typed first, then stepped.
    assert tune(run("tune", "speed-value", ("type", "1.2"), "speed-up")) == (0, 125)

def back_to_normal_and_kept_for_the_next_song():
    r = run("tune-on", "tune-reset")
    assert tune(r) == (0, 100)
    r = run("tune-on", "now-next", "close", "nav-library", "album-3", "play-album")
    assert tune(r) == (3, 125) and r.queue == r.albums["Late night"]

def phone_opens_and_closes_the_player():
    r = run("playing", "bar", size="390x844")
    assert "now-play" in r.words
    r = run("now", "queue", "row-2", size="390x844")
    assert r.at == 2, r.at
    r = run("now", "close", size="390x844")
    assert "now-play" not in r.words

WIDE, PHONE = "1080x760", "390x844"

def holes(r, layer):
    """A point on every control under the layer, where the layer has no control of its own."""
    inside, all = r.inside(layer), r.controls()
    over = lambda rect, x, y: rect[0] <= x < rect[0] + rect[2] and rect[1] <= y < rect[1] + rect[3]
    points = []
    for path, (x, y, w, h) in all.items():
        if inside(path): continue
        spots = [(x + w * i / 8, y + h * j / 8) for j in range(1, 8) for i in range(1, 8)]
        points += [{"x": px, "y": py} for px, py in spots if over(r.all[0]["rect"], px, py) and not any(inside(p) and over(o, px, py) for p, o in all.items())][:1]
    return points

def same(a, b, layer, what):
    """Both runs ended with the same music, library and history, and with the same picture under the layer."""
    assert a.lib == b.lib and [p["song"] for p in a.plays] == [p["song"] for p in b.plays], f"{what} changed what is saved"
    # Without what changes by itself: covers arrive, the clock runs, and the app says that it is offline.
    under = lambda r: [(e["path"], e["rect"], e.get("text")) for e in r.all if (e["path"] in r.controls() or e.get("text")) and not a.inside(layer)(e["path"])
                       and "/notice" not in e["path"] and not e["path"].endswith("seek") and not re.fullmatch(r"\d+:\d\d", e.get("text", ""))]
    assert under(a) == under(b), f"{what} changed what is under {layer}"

def untouched(r, layer, what):
    """The pointer and the keyboard are on nothing under the layer."""
    for e in r.all:
        if not r.inside(layer)(e["path"]) and (e.get("hover") or e.get("press") or e["focused"] or "cursor" in e):
            raise AssertionError(f"{what} reached {e['path']}")

# Every way to use a mouse or a finger. A press can also open a tooltip or a menu.
WAYS = {"a press": {}, "a double press": {"type": "double-tap"}, "a right press": {"type": "secondary-click"}, "a middle press": {"button": "middle"}, "a long press": {"hold": 0.6},
        "a drag": {"type": "drag", "dx": 30, "dy": -120}, "a swipe": {"type": "scroll", "dy": -200}, "a wheel": {"type": "wheel", "dy": -200, "precise": False}, "the pointer": {"type": "move"}}
KEYS = ["Tab"], ["Shift+Tab"], ["PageDown"], ["End"], ["ArrowDown"]

def key(name): return {"type": "key", "name": name.split("+")[-1], "shift": "+" in name}

def nothing_gets_through(layer, size, scene, *steps, ways=WAYS, keys=KEYS, closes=False):
    """Uses the mouse in these ways on all that lies hidden under the layer, and then the keyboard. With `closes` only on a
    few places, each in its own run, because the layer goes away."""
    r = run(scene, *steps, size=size)
    points = holes(r, layer)
    if closes:
        # A press on the card doesn't close it, and neither does one on the strip above it that moves a Mac's window.
        kept = [e["rect"] for e in r.all if e["path"].endswith("/scrim/handle")] + [r.box("sheet")]
        points = [p for p in points if not any(x <= p["x"] < x + w and y <= p["y"] < y + h for x, y, w, h in kept)]
    assert points, f"{scene} {steps} {size}: nothing to reach, so this tests nothing"
    for what in ways:
        name = f"{what} on {scene} {steps} {size}"
        for some in [[p] for p in points[::5]] if closes else [points]:
            after = run(scene, *steps, *[p | WAYS[what] for p in some], ("wait", 1), size=size)
            same(r, after, layer, f"{name} {some}")
            assert closes != bool(after.box(layer)), f"{name} {some}: is {layer} there?"
            if not closes: untouched(after, layer, name)
    for some in [*keys, ["Tab"] * (sum(map(r.inside(layer), r.controls())) + 1)] if keys else []:
        after = run(scene, *steps, *map(key, some), size=size)
        same(r, after, layer, f"{some} on {scene} {steps} {size}")
        untouched(after, layer, f"{some} on {scene} {steps} {size}")

def nothing_behind_the_cover_can_be_reached():
    for size in WIDE, PHONE: nothing_gets_through("now", size, "now")

def nothing_behind_the_lyrics_can_be_reached():
    for size in WIDE, PHONE: nothing_gets_through("now", size, "now", "now-lyrics")

def nothing_behind_the_queue_can_be_reached():
    for size in WIDE, PHONE: nothing_gets_through("now", size, "now", "queue")

def nothing_behind_pitch_and_speed_can_be_reached():
    for size in WIDE, PHONE: nothing_gets_through("now", size, "now", "tune")

def no_page_can_be_reached_behind_the_player():
    for scene in "results", "library", "album", "offline", "export", "history":
        for size, bar in (WIDE, ["bar-tune", "tune"]), (PHONE, ["bar"]):
            # Offline has songs that are still on their way, and their progress stands in the page.
            nothing_gets_through("now", size, scene, *bar, ways=["a press", "a swipe"], keys=[["Shift+Tab"], ["End"]])

def nothing_behind_the_sheet_can_be_reached():
    for size in WIDE, PHONE:
        for scene, steps in ("add", []), ("now", ["queue", "add"]):
            nothing_gets_through("scrim", size, scene, *steps, ways=["a swipe", "a wheel", "the pointer", "a middle press"])
            # These close it, and do no more than that.
            nothing_gets_through("scrim", size, scene, *steps, ways=["a press", "a double press", "a right press", "a long press"], keys=None, closes=True)

def nothing_behind_a_message_can_be_reached():
    # Over the page, over the top of the big player, and over the sheet and what that covers.
    for size, opens in (WIDE, "bar-lyrics"), (PHONE, "bar"):
        for steps in [], [opens], ["add-3"]:
            r = run("message", *steps, size=size)
            x, y, w, h = r.box("notice-words")
            for part in 0.05, 0.5, 0.95:
                for what, how in WAYS.items():
                    after = run("message", *steps, {"x": x + w * part, "y": y + h / 2} | how, ("wait", 1), size=size)
                    same(r, after, "notice", f"{what} on a message over {steps} {size}")
                    gone = what in ("a press", "a double press", "a long press")
                    assert gone != bool(after.box("notice-words")), f"{what} on a message over {steps} {size}: is it there?"

def closing_with_a_double_press_reaches_nothing():
    # Of the player and of the sheet, by its own buttons. The second half lands on what lay behind.
    before = run("library", size=PHONE)
    # The two halves are 0.15 s apart.
    twice = lambda box: {"type": "double-tap", "x": box[0] + box[2] / 2, "y": box[1] + box[3] / 2}
    same(before, run("library", "bar", twice(run("now", size=PHONE).box("close")), size=PHONE), "now", "a double press on Close")
    r = run("add", twice(run("add").box("pick-queue")))
    assert len(r.queue) == 6 and r.at == 0 and not r.box("sheet"), (r.queue, r.at)

def what_lies_on_top_still_works():
    for size, bar in (WIDE, "bar-lyrics"), (PHONE, "bar"):
        # The page is where it was after the player, and can be used again.
        down = run("results", ("scroll", 300), size=size)
        for close in "close", ("key", "Escape"):
            r = run("playing", ("scroll", 300), bar, {"x": 200, "y": 300}, close, size=size)
            assert not r.box("now") and list(r.rows) and r.at == 0, (size, close)
            # The player's bar takes some of the page's height, so fewer rows are in view.
            assert r.rows.items() <= down.rows.items(), (size, close, r.rows, down.rows)
        r = run("playing", ("scroll", 300), bar, "close", row(9, SONGS[9]["title"]), size=size)
        assert r.queue == [SONGS[9]["title"]], r.queue
        # Its own controls, and the keys that always work.
        assert run("now", "now-next", "now-next", "now-prev", size=size).at == 1
        assert run("now", ("key", "MediaTrackNext"), size=size).at == 1
        label = lambda *steps: next(e["label"] for e in run("now", *steps, size=size).all if e.get("key") == "now-play")
        assert label() != label(("key", " ")) == label(("key", "MediaPlayPause")) == label("now-play")
        assert "0:00" in run("now", size=size).words and "0:00" not in run("now", ("drag", "seek", 100), size=size).words
        # Escape closes one thing at a time, and so does a press beside the sheet.
        for close in ("key", "Escape"), {"x": 20, "y": 700}:
            r = run("now", "add", close, size=size)
            assert r.box("now") and not r.box("sheet"), (size, close)
    # The queue scrolls where it doesn't fit.
    top = lambda *steps: next(rect[1] for p, rect in run("now", "queue", *steps, size="360x560").controls().items() if p.endswith("/row-0"))
    assert top({"type": "scroll", "key": "queue-list", "dy": -100}) < top() - 50

def found(songs, next=None, wait_ms=0):
    return {"ok": {"songs": songs, "next": next}, "wait_ms": wait_ms}

DOWN = {"err": "can't reach YouTube"}
# Types nothing new, just searches again for what the scene has in the field.
SEARCH = ["search", ("key", "Enter")]
# The same with no song around, which would say "offline" right over the button at the end of the list.
FIRST_SEARCH = ["search", ("type", "nujabes"), ("key", "Enter")]
FOUR_PAGES = [found(SONGS, "2"), found(MORE[0], "3"), found(MORE[1], "4"), found(MORE[2])]

def scrolling_loads_more_before_the_end():
    r = run("results", *SEARCH, searches=FOUR_PAGES)
    assert len(r.asked) == 1 and r.count == 21, (len(r.asked), r.count)
    r = run("results", *SEARCH, ("scroll", 200), searches=FOUR_PAGES)
    assert len(r.asked) == 2 and r.count == 20 + len(MORE[0]) + 1, (len(r.asked), r.count)
    assert "more" not in r.rows, "the reader saw the end"
    assert r.asked[1] == {"op": "more", "next": "2", "have": [s["id"] for s in SONGS]}, r.asked[1]

def rows_keep_their_place_when_more_arrive():
    for size in ["1080x760", "390x844"]:
        slow = [found(SONGS, "2"), found(MORE[0], "3", 2500)]
        before = run("results", *SEARCH, ("scroll", 3000), ("scroll", -90), ("scroll", 30), size=size, searches=slow)
        after = run("results", *SEARCH, ("scroll", 3000), ("scroll", -90), ("scroll", 30), ("wait", 2.5), size=size, searches=slow)
        assert before.loading and len(before.asked) == 2, "one request however much is scrolled"
        assert after.count > before.count == 21, (before.count, after.count)
        songs = {k: y for k, y in before.rows.items() if k != "more"}
        assert len(songs) > 5 and songs.items() <= after.rows.items(), (songs, after.rows)

def the_list_ends():
    down = [("scroll", 3000)] * 5
    r = run("results", *SEARCH, *down, ("scroll", -500), ("scroll", 900), searches=FOUR_PAGES)
    assert len(r.asked) == 4 and r.count == 20 + sum(map(len, MORE)), (len(r.asked), r.count)
    assert "more" not in r.rows
    assert list(r.rows)[-1].endswith(MORE[2][-1]["id"]), r.rows

def a_failed_page_waits_for_a_tap():
    pages = [found(SONGS, "2"), DOWN, found(MORE[0], "3")]
    steps = [*FIRST_SEARCH, ("scroll", 3000), ("scroll", -900), ("scroll", 3000)]
    r = run("empty", *steps, searches=pages)
    assert len(r.asked) == 2 and "can't reach YouTube" in r.words, (len(r.asked), r.rows)
    assert r.count == 21 and list(r.rows)[-2].endswith(SONGS[-1]["id"]), r.rows
    r2 = run("empty", *steps, "load-more", searches=pages)
    assert len(r2.asked) == 3 and r2.asked[1] == r2.asked[2]
    assert "can't reach YouTube" not in r2.words and r2.count > 21
    assert {k: y for k, y in r.rows.items() if k != "more"}.items() <= r2.rows.items(), (r.rows, r2.rows)

def nothing_new_can_be_asked_again():
    pages = [found(SONGS, "2"), found([], "5"), found(MORE[0], "6")]
    r = run("empty", *FIRST_SEARCH, ("scroll", 3000), ("scroll", -900), ("scroll", 3000), searches=pages)
    assert len(r.asked) == 2 and "load-more" in r.words, len(r.asked)
    r = run("empty", *FIRST_SEARCH, ("scroll", 3000), "load-more", searches=pages)
    assert r.asked[2]["next"] == "5" and r.count == 20 + len(MORE[0]) + 1, r.count

def a_new_search_never_mixes_with_a_late_page():
    pages = [found(SONGS, "2"), found(MORE[0], "3", 3000), found(MORE[1])]
    r = run("results", *SEARCH, ("scroll", 3000), "search", ("type", " two"), ("key", "Enter"), ("wait", 3), searches=pages)
    assert [a["op"] for a in r.asked] == ["search", "more", "search"], r.asked
    assert r.count == len(MORE[1]), r.count
    assert list(r.rows)[0] == f"0-{MORE[1][0]['id']}", "starts at the top"

def clearing_the_field_starts_over():
    pages = [found(SONGS, "2"), found(MORE[0], None, 2000)]
    r = run("results", *SEARCH, ("scroll", 3000), "search-clear", ("wait", 2.5), searches=pages)
    assert len(r.asked) == 2 and r.count == 0, "the late page went nowhere"
    assert "recent-0" in r.words and "search-clear" not in r.words

def recent_searches():
    r = run("recent", "recent-1", ("wait", 1), searches=[found(SONGS)])
    assert r.asked[0]["query"] == "samurai champloo" and r.count == 20, r.asked
    assert r.lib["searches"] == ["samurai champloo", "nujabes feather", "florin"], r.lib["searches"]
    for answer in found([]), DOWN:
        r = run("empty", "search", ("type", "qwxzk"), ("key", "Enter"), ("wait", 1), searches=[answer])
        assert len(r.asked) == 1 and r.lib["searches"] == [], "only searches that found something"
    r = run("recent", ("double-tap", "forget-0"))
    assert r.lib["searches"] == ["samurai champloo", "florin"] and not r.asked, r.lib["searches"]

def every_blank_page_says_what_to_do():
    says = {"empty": "Find a song", "search-none": "No songs found", "search-failed": "Can't reach YouTube", "first-library": "No albums yet",
            "first-album": "No songs yet", "first-offline": "Nothing offline", "first-history": "Nothing played yet", "history-none": "No matches",
            "queue-one": "Press + on any song", "lyrics-none": "No lyrics for this song", "lyrics-failed": "Can't reach YouTube"}
    for scene, words in says.items():
        for size in "1080x760", "360x560":
            assert words in run(scene, size=size).words, (scene, size)

def blank_pages_lead_on():
    assert "New album" in run("first-library", "album-new").albums
    assert "Import albums" in run("first-library").words
    for scene in "first-album", "first-offline", "first-history":
        assert '"search"' in run(scene, "find-songs").words, scene
    r = run("search-failed", "retry", ("wait", 1), searches=[found(SONGS)])
    assert r.asked[0]["query"] == "nujabes" and r.count == 20, r.asked

def every_icon_button_has_a_tooltip():
    for scene in "recent", "results", "library", "export", "album", "offline", "history", "now", "queue", "tune-on", "tune-type":
        icons = [e for e in json.loads(run(scene).words)["elements"] if e.get("role") == "button" and e["rect"][2:] == [44, 44]]
        assert len(icons) > 3 and all(e.get("help") for e in icons), (scene, [e["path"] for e in icons if not e.get("help")])

def together(*jobs):
    """Runs these side by side."""
    with ThreadPoolExecutor(8) as pool: list(pool.map(lambda job: job(), jobs))

def id(title): return next(s["id"] for s in SONGS if s["title"] == title)

def sing(scene, *steps, song=None, line=None, **more):
    """Ends with the lyrics of the current song in view, and no other's."""
    r = run(scene, *steps, ("wait", 1.2), live=True, **more)
    now, seen = r.lib["queue"]["songs"][r.at], set(re.findall(r'"([\w-]{11}) line 0"', r.words))
    assert seen == {now["id"]}, f"{scene} {steps} {more}: {now['title']} plays with the lyrics of {seen or 'nobody'}"
    assert song in (None, now["title"]), now["title"]
    if line is not None:
        # The bright one is the one being sung, and it is in the middle.
        top = r.box(f"line-{line}")[1]
        assert 200 < top < 450, f"{scene} {steps}: line {line} is at {top}"
    return r

ALBUM = [s["id"] for s in SONGS if s["album"] == "Modal Soul"]

def lyrics_follow_every_way_to_change_the_song_in_the_player():
    ways = ((["now-next"], "sea of cloud"), (["now-next", "now-next", "now-prev"], "sea of cloud"), ([("key", "MediaTrackNext")], "sea of cloud"),
            (["queue", "row-2", "now-lyrics"], "Thank you (feat. Apani B)"))
    together(*(partial(sing, "now", "now-lyrics", *steps, song=song, size=size, here=here) for here in ((), ALBUM) for size in (WIDE, PHONE) for steps, song in ways
               # There the message that the song can't come lies over that button for a while.
               if (steps[0], size, here) != ("queue", PHONE, ())))

def lyrics_follow_a_song_picked_on_any_page():
    third = SONGS[3]
    picks = (("results", [row(4, "mystline")], "mystline", [id("mystline")]), ("album", ["row-2"], "Thank you (feat. Apani B)", ALBUM),
             ("library", ["album-2", "play-album"], "mystline", [id("mystline")]), ("offline", ["row-1"], "sea of cloud", ALBUM), ("history", [f"3-{third['id']}"], third["title"], [third["id"]]))
    def pick(scene, steps, song, here, size):
        # The player was left with the lyrics open, and is opened again after another song was picked.
        bar = "bar-song" if size == WIDE else "bar"
        sing(scene, *([row(0, SONGS[0]["title"])] if scene == "results" else []), bar, "now-lyrics", "close", *steps, bar, song=song, size=size, here=here)
    together(*(partial(pick, *p[:3], here, size) for p in picks for here in ((), p[3]) for size in (WIDE, PHONE)),
             # Skipped in the small player, and opened again by its own lyrics button.
             *(partial(sing, "playing", "bar-lyrics", "close", "bar-next", again, song="sea of cloud") for again in ("bar-lyrics", "bar-song")))

def late_lyrics_never_land_on_the_next_song():
    a, b, c = ALBUM[:3]
    # The first song's come long after the second's, also when that one's are saved.
    for here in (), [b]:
        r = sing("now", "now-lyrics", "now-next", ("wait", 2.2), slow={a: 2000}, here=here)
        assert r.at == 1 and a in r.asked_lyrics, (r.at, r.asked_lyrics)
    # Back at a song that was left while its lyrics were on their way.
    sing("now", "now-lyrics", "now-next", "now-prev", ("wait", 1.5), slow={a: 1200, b: 1200}, song=SONGS[0]["title"])
    # While the second's are on their way, the first's are gone.
    r = run("now", "now-lyrics", "now-next", ("wait", 1), slow={b: 9000}, live=True)
    assert "line 0" not in r.words, "the lyrics of the song before"

def lyrics_that_failed_are_asked_for_again():
    first = ALBUM[0]
    r = run("now", "now-lyrics", ("wait", 1), down=[first], live=True)
    assert "Can't reach YouTube" in r.words and r.asked_lyrics == [first], r.asked_lyrics
    r = run("now", "now-lyrics", "retry", ("wait", 1), down=[first], live=True)
    assert r.asked_lyrics == [first] * 2, r.asked_lyrics
    sing("now", "now-lyrics", "now-next", down=[first], song="sea of cloud")
    r = run("now", "now-lyrics", "now-next", "now-prev", ("wait", 1), down=[first], live=True)
    assert r.asked_lyrics == [first, ALBUM[1], first], r.asked_lyrics

def songs_skipped_past_are_never_asked_for_lyrics():
    r = sing("now", "now-lyrics", *[{"type": "tap", "key": "now-next", "gap": 0.15}] * 4, song="Light on the land")
    assert r.asked_lyrics in ([ALBUM[0], ALBUM[4]], [ALBUM[0], ALBUM[1], ALBUM[4]]), r.asked_lyrics
    # Nor are they without a look at them, and once is enough.
    assert run("now", "now-next", ("wait", 1), live=True).asked_lyrics == []
    r = sing("now", "now-lyrics", "queue", "now-lyrics", "close", "bar-lyrics")
    assert r.asked_lyrics == [ALBUM[0]], r.asked_lyrics

def the_place_in_the_song_starts_over():
    # Dragged to the middle of a song of about 3 minutes, a line far down is sung.
    far = [("drag", "seek", 100), ("wait", 1.5)]
    r = run("now", "now-lyrics", *far, live=True)
    assert r.box("line-0")[1] < 0, "it didn't scroll there"
    # A finger still holds the line when the next song begins. Letting go doesn't jump in that one.
    held = [{"type": "down", "key": "seek"}, ("key", "MediaTrackNext")]
    for steps in held, [*held, {"type": "up", "key": "seek"}]:
        r = run("now", *steps)
        assert r.at == 1 and "0:00" in r.words, (steps, "it jumped")
    # The next song starts at its top, and so does the same one again.
    for again in "now-next", "now-prev":
        r = sing("now", "now-lyrics", *far, again, ("wait", 1.5))
        assert r.box("line-0")[1] > 0, (again, r.box("line-0"))


CASES = [lyrics_follow_every_way_to_change_the_song_in_the_player, lyrics_follow_a_song_picked_on_any_page, late_lyrics_never_land_on_the_next_song,
         lyrics_that_failed_are_asked_for_again, songs_skipped_past_are_never_asked_for_lyrics, the_place_in_the_song_starts_over,
         scrolling_loads_more_before_the_end, rows_keep_their_place_when_more_arrive, the_list_ends, a_failed_page_waits_for_a_tap,
         nothing_new_can_be_asked_again, a_new_search_never_mixes_with_a_late_page, clearing_the_field_starts_over, recent_searches,
         every_blank_page_says_what_to_do, blank_pages_lead_on, every_icon_button_has_a_tooltip,
         play_from_search, play_an_album_and_skip, next_stops_at_the_end, repeat_goes_round, add_to_an_album_and_take_out,
         songs_added_while_an_album_plays_join_it, songs_taken_out_while_an_album_plays_leave_it,
         nothing_behind_the_cover_can_be_reached, nothing_behind_the_lyrics_can_be_reached, nothing_behind_the_queue_can_be_reached,
         nothing_behind_pitch_and_speed_can_be_reached, no_page_can_be_reached_behind_the_player, nothing_behind_the_sheet_can_be_reached,
         nothing_behind_a_message_can_be_reached, closing_with_a_double_press_reaches_nothing, what_lies_on_top_still_works,
         add_to_the_queue, take_out_of_the_queue, make_name_and_delete_an_album, a_double_tap_removes_no_more_than_one_thing, find_in_history, typing_never_reaches_the_player, keep_songs_offline, the_offline_page,
         songs_kept_while_the_offline_page_plays_join_it, songs_let_go_while_the_offline_page_plays_leave_it,
         export_one_some_or_all_albums, albums_move_to_a_fresh_install, importing_again_doubles_nothing, a_wrong_file_or_none_changes_nothing,
         sliders_stop_at_semitones_and_twentieths, what_is_changed_shows_beside_the_artist, exact_values_can_be_typed_and_nonsense_changes_nothing, small_steps_and_keys, back_to_normal_and_kept_for_the_next_song, phone_opens_and_closes_the_player]

def check(case):
    try:
        case()
        return f"pass  {case.__name__}", True
    except Exception as e:
        return f"FAIL  {case.__name__}: {type(e).__name__} {str(e)[:400]}", False

if __name__ == "__main__":
    os.makedirs(WORK, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=WORK) as FILES, ThreadPoolExecutor(6) as pool:
        out = list(pool.map(check, [c for c in CASES if not sys.argv[1:] or c.__name__ in sys.argv[1:]]))
    print("\n".join(line for line, _ in out))
    sys.exit(not all(ok for _, ok in out))
