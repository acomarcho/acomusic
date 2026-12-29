#!/usr/bin/env python3
"""Clicks through the real app headlessly and checks what the Blood core saved.

Each case opens a screen with saved songs (app/src/scenes.rs), taps real buttons by their key, then
looks at library.json, history.json and the words on screen. Cases run side by side, each with its own
data folder. No sound is involved, and searches are answered from saved replies.

  cargo build --manifest-path app/Cargo.toml && scripts/test_ui.py
"""
import json, os, re, shutil, subprocess, sys, tempfile, threading, time
from contextlib import nullcontext
from concurrent.futures import ThreadPoolExecutor
from functools import partial
from threading import Semaphore

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
APP = os.environ.get("CARGO_TARGET_DIR", f"{ROOT}/app/target") + "/debug/acomusic"
# In memory where that is possible: at most 10 MB, gone after the run. The app waits for the disk each time it saves, and on
# a disk that others are writing to that took over 2 s, so taps came too late and cases failed at random.
WORK = f"/dev/shm/acomusic-ui-tests-{os.getuid()}" if os.path.isdir("/dev/shm") else os.environ.get("ACOMUSIC_WORK", os.path.expanduser("~/.cache/acomusic-build")) + "/ui-tests"

SONGS = json.load(open(f"{ROOT}/app/fixtures/songs.json"))
MORE = json.load(open(f"{ROOT}/app/fixtures/more.json"))
YOUTUBE = json.load(open(f"{ROOT}/app/fixtures/youtube.json"))
ROW = 64
READINGS = "japanese-1.bin"
# Many cases wait on a real clock for saved replies. More at once on computers with more threads, but with a limit, as a busy
# one draws too late for the next tap.
SIDE = min(16, max(9, len(os.sched_getaffinity(0)) if hasattr(os, "sched_getaffinity") else os.cpu_count() or 1))
REAL_CLOCKS = Semaphore(max(10, SIDE))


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
        names = sorted(n[:-6] for n in os.listdir(f"{folder}/../searches") if n.endswith(".asked"))
        self.asked = [json.load(open(f"{folder}/../searches/{n}.asked")) for n in names if n.isdigit()]
        # Pages, and more songs of a list, by what they were asked with.
        self.opened = [n for n in names if not n.isdigit()]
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
        return {e["path"]: e["rect"] for e in self.all if e["focusable"] or e.get("role") in ("button", "tab", "checkbox", "slider", "textbox") or e.get("key") == "loop-line"}


def words(id, line="line"):
    """Lyrics no other song has, with a line every 10 seconds from the 5th on."""
    return {"synced": True, "source": "a test", "lines": [{"ms": 5000 + 10_000 * i, "text": f"{id} {line} {i}"} for i in range(40)]}

def run(scene, *steps, size="1080x760", searches=(), pages={}, library=None, slow={}, down=(), here=(), live=False, window=None, line="line", readings=False, sung=None, again=False):
    """A step is a key to tap, ("double-tap", key), ("type", text), ("key", name), ("scroll", points) in
    the results, ("drag", key, points) from its middle to the right,
    ("flick", key, other) pressing on one and letting go on the other without a move between, ("focus", key), ("file", path) to answer the system's file window with (None cancels), ("wait", seconds), or a dict: an event as
    Rune's scripts have it.
    `library` is what an earlier run left in library.json.
    `searches` answers each search or page of one in turn, and `pages` what is asked for by name: "top" for the best matches,
    a page by its id, more songs of a list by its `next`. The lyrics of a song are `words(id)`: after the milliseconds `slow` has for
    it, not at all for those in `down`, and from the phone, with the song itself, for those in `here`. With `live` the clock is a real one. `line` is what
    each line of the lyrics says, and `readings` puts the file on the phone that Japanese is read with. `window` is the key of a window other than the main one."""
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
            answer = {"err": "can't reach YouTube"} if song["id"] in down else {"ok": words(song["id"], line)}
            # Without a real clock nobody can tell when they would arrive.
            json.dump(answer | {"wait_ms": slow.get(song["id"], 0) if live else 60_000}, open(f"{d}/searches/lyrics/{song['id']}.json", "w"))
        os.makedirs(f"{d}/data/dev.acomusic.app/songs")
        for id in here:
            shutil.copy(f"{ROOT}/app/fixtures/stairs.m4a", f"{d}/data/dev.acomusic.app/songs/{id}.m4a")
            json.dump(words(id, line), open(f"{d}/data/dev.acomusic.app/songs/{id}.lyrics", "w"))
        if readings: shutil.copy(f"{ROOT}/app/romanize/data/{READINGS}", f"{d}/data/dev.acomusic.app/")
        if sung: open(f"{d}/data/dev.acomusic.app/songs/{SONGS[0]['id']}.sung", "w").write(sung)
        for name, reply in [*enumerate(searches, 1), *pages.items()]:
            json.dump(reply, open(f"{d}/searches/{name}.json", "w"))
        if library: json.dump(library, open(f"{d}/data/dev.acomusic.app/library.json", "w"))
        real = live or bool(searches or pages) or any(s[0] == "file" for s in steps if not isinstance(s, dict))
        with REAL_CLOCKS if real else nullcontext():
            began = time.time()
            p = subprocess.run(
                [APP, "--tree", f"{d}/tree.json", "--scene", scene, "--size", size, "--script", f"{d}/script.json", "--at", str(t)] + ["--realtime"] * real + (["--window", window] if window else []),
                env=os.environ | {"RUNE_DIRS_ROOT": d, "ACOMUSIC_OFFLINE": "1", "ACOMUSIC_SEARCHES": f"{d}/searches"}, capture_output=True, text=True, timeout=50)
            late = time.time() - began - t
        said = "\n".join(line for line in p.stderr.splitlines() if "unkeyed sibling" not in line and not line.startswith("ALSA"))
        assert p.returncode == 0, f"exit {p.returncode}: {said[-600:]}"
        # GStreamer, which only plays on Linux, sometimes hangs for up to 15 s as it opens a song. The steps then come all at once.
        # Once more, but only once: an app that freezes each time still fails.
        if real and not again and late > 5:
            print(f"    the app stood still, {late:.0f} s late. Once more: {scene} {steps}")
            return run(scene, *steps, size=size, searches=searches, pages=pages, library=library, slow=slow, down=down, here=here, live=live, window=window, line=line, readings=readings, sung=sung, again=True)
        return Run(f"{d}/data", open(f"{d}/tree.json").read())


def play_from_search():
    r = run("results", row(4, "mystline"))
    assert r.queue == ["mystline"] and r.at == 0, r.queue
    assert r.plays[0]["song"]["title"] != "mystline", "only counts after a few seconds of listening"

def play_an_album_and_skip():
    r = run("album", "play-album", "bar-next", "bar-next", "bar-prev")
    assert r.queue == r.albums["Modal Soul"] and r.at == 1, (r.queue, r.at)

def the_small_panel_controls_the_music():
    panel = partial(run, size="320x172", window="tray")
    r = panel("tray")
    names = {k.split("/")[-1] for k in r.controls()}
    assert names == {"tray-song", "tray-open", "tray-seek", "tray-prev", "tray-play", "tray-next"}, names
    assert panel("tray", "tray-next", "tray-next", "tray-prev").at == 1
    assert "0:00" not in r.words and "0:00" in panel("tray", ("drag", "tray-seek", -400)).words, "it didn't jump to the start"
    assert "Nothing playing" in run("tray-empty", size="320x88", window="tray").words
    # A message takes the place of the artist.
    assert "Can't reach YouTube" in panel("tray-failed").words

def repeat_goes_round():
    assert run("playing", "bar-repeat").lib["queue"]["repeat"] == "all"
    assert run("playing", "bar-repeat", "bar-repeat").lib["queue"]["repeat"] == "one"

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

def songs_taken_out_while_an_album_plays_leave_it():
    # The one that plays stays until the music moves on.
    r = run("library", *LATE, *add(0, 1), "nav-library", "album-3", "remove-1", "remove-0")
    assert len(r.queue) == 4 and r.at == 0 and r.queue[1:] == r.albums["Late night"], r.queue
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

def typing_finds_songs_and_never_reaches_the_player():
    # A space plays or pauses anywhere else.
    button = lambda r: next(e["label"] for e in r.all if e.get("key") == "bar-play")
    r = run("history", "history", ("type", "sea of"), ("key", " "), ("type", "cloud"))
    assert "sea of cloud" in r.words and "Florin" not in r.words and button(r) == button(run("history", "history")), button(r)
    r = run("history", "history", ("type", "florin"))
    assert "Florin" in r.words and "Cassette" not in r.words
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

def music():
    """A folder with music, and its number in the app."""
    path = tempfile.mkdtemp(dir=FILES) + "/My music"
    shutil.copytree(f"{ROOT}/app/fixtures/folder", path)
    id = 0x811c9dc5
    for b in path.encode(): id = (id ^ b) * 0x01000193 & 0xffffffff
    return path, id

def a_folder_plays_and_nothing_of_it_is_exported():
    path, id = music()
    add = ["nav-library", "add-folder", ("file", path), ("wait", 1.5)]
    r = run("empty", *add)
    assert "My music" in r.words and "13 songs" in r.words and "CBR" in r.words and "Someone" in r.words
    assert r.lib["folders"] == [{"id": id, "title": "My music", "place": path}], r.lib["folders"]
    # The rows are in the order people count in, and a press plays the folder from there.
    r = run("empty", *add, f"1-file:{id}/2 vbr.mp3", ("wait", 1))
    assert r.at == 1 and len(r.queue) == 13 and r.queue[:3] == ["CBR", "VBR", "10 bare"], r.queue
    assert "0:04" in r.words, "its player doesn't know its length"
    r = run("empty", *add, "shuffle-folder")
    assert len(r.queue) == 13 and r.queue[:3] != ["CBR", "VBR", "10 bare"], r.queue
    r = run("empty", *add, "play-folder", "add-1")
    assert r.queue[-1] == "VBR" and len(r.queue) == 14 and "Added to queue" in r.words
    # The player has no buttons for what only songs of YouTube can do.
    r = run("empty", *add, "play-folder", "bar-song", ("wait", 1))
    assert r.box("queue") and not r.box("keep") and not r.box("add")
    out = tempfile.mktemp(".json", dir=FILES)
    r = run("library", *add, "back", "export", "pick-all", "export-picked", ("file", out))
    assert len(r.lib["folders"]) == 1 and "file:" not in open(out).read() and "My music" not in open(out).read()

def a_folder_shows_new_files():
    path, id = music()
    add = ["nav-library", "add-folder", ("file", path), ("wait", 1.5)]
    before = run("empty", *add, "play-folder")
    new = lambda name: shutil.copy(f"{path}/2 vbr.mp3", f"{path}/{name}")
    new("0 new.mp3"); os.remove(f"{path}/10 bare.mp3")
    # Opening it is enough, and what plays hears of it too.
    r = run("empty", "nav-library", f"folder-{id}", ("wait", 1.5), library=before.lib, live=True)
    assert "13 songs" in r.words and "10 bare" not in r.words and r.box(f"0-file:{id}/0 new.mp3"), r.words[:600]
    assert "added" not in r.words, "only the button tells what is new"
    # A file comes while the page is open.
    threading.Timer(3.5, new, ["00 newer.mp3"]).start()
    r = run("empty", *add, "play-folder", ("wait", 3), "refresh", ("wait", 1.5))
    assert "1 song added" in r.words and "14 songs" in r.words and len(r.queue) == 14, r.queue
    r = run("empty", *add, "refresh", ("wait", 1))
    assert "Nothing new" in r.words

def a_folder_leaves_the_library_and_its_files_stay():
    path, id = music()
    add = ["nav-library", "add-folder", ("file", path), ("wait", 1.5)]
    assert "Your files stay" in run("empty", *add, "remove-folder").words
    assert len(run("empty", *add, ("double-tap", "remove-folder")).lib["folders"]) == 1
    r = run("empty", *add, "play-folder", "remove-folder", "remove-folder")
    # What plays goes on until the next song.
    assert r.lib["folders"] == [] and r.queue == ["CBR"] and r.box("add-folder") and not r.box(f"folder-{id}"), r.queue
    assert len(os.listdir(path)) == 5
    # Twice the same one is one.
    r = run("empty", *add, "back", "add-folder", ("file", path), ("wait", 1))
    assert len(r.lib["folders"]) == 1 and "13 songs" in r.words
    assert run("empty", "nav-library", "add-folder", ("file", None)).lib.get("folders", []) == []
    old = run("empty", *add).lib
    shutil.move(path, path + " elsewhere")
    r = run("empty", "nav-library", f"folder-{id}", ("wait", 1), library=old, live=True)
    assert "Can't open this folder" in r.words

def exported(*picks):
    """Exports these albums from the library and returns the path of the file, its content and the run."""
    path = tempfile.mktemp(".json", dir=FILES)
    r = run("library", "export", *picks, "export-picked", ("file", path))
    return path, json.load(open(path)), r

def export_one_some_or_all_albums():
    titles = lambda picks: [a["title"] for a in exported(*picks)[1]["albums"]]
    assert titles(["album-3", "album-1"]) == ["Modal Soul", "Late night"]
    assert titles(["pick-all", "album-1"]) == ["Champloo", "Late night"]
    # Nothing ticked: no file window opens, so the next tick still lands.
    assert "1 album" in run("library", "export", "pick-all", "pick-all", "export-picked", "album-1").words

def albums_move_to_a_fresh_install():
    path, file, old = exported("pick-all")
    assert "Exported 3 albums" in old.words and "pick-all" not in old.words
    new = run("empty", "nav-library", "import", ("file", path))
    assert "Added 3 albums" in new.words
    content = lambda r: [(a["title"], a["songs"]) for a in r.lib["albums"]]
    assert content(new) == content(old) == [(a["title"], a["songs"]) for a in file["albums"]]
    assert "export" in new.words and len(new.albums["Modal Soul"]) == 5

# An app without data that just got the albums of a file. Nothing plays there, so no other notice gets in the way.
def moved(path, *steps): return run("empty", "nav-library", "import", ("file", path), *steps)

def importing_again_doubles_nothing():
    path, _, old = exported("pick-all")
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
    assert "This isn't an acomusic album file" in r.words and r.lib == before
    r = moved(path, "import", ("file", f"{ROOT}/app/fixtures/song-head.m4a"))
    assert "Couldn't read the file" in r.words and r.lib == before
    assert moved(path, "import", ("file", None)).lib == before
    r = moved(path, "export", "album-1", "export-picked", ("file", "/nowhere/albums.json"))
    assert "Couldn't save the file" in r.words and "1 album" in r.words, "the ticks stay, to try again"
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

def looped(r):
    """What the loop's two values and its summary say, or None when it is off."""
    if not r.box("loop-off"): return None
    return tuple(next(e["label"].split()[2].rstrip(",") for e in r.all if e.get("key") == f"loop-{end}-value") for end in ("from", "to"))

def a_loop_is_set_by_ear_by_hand_and_by_typing():
    # The song is 175 s long. Its line has 324 points between the two letters on a desktop.
    assert looped(run("tune")) is None and "loop-off" not in run("tune").words
    # By ear: the start where the music is, and then the end, which begins it again.
    r = run("tune", ("drag", "seek", 40), "loop-from-here", ("drag", "seek", 80), "loop-to-here")
    start, end = looped(r)
    assert "0:00" < start < end < "2:56", (start, end)
    assert start.split(".")[0] in [e.get("text") for e in r.all if "/loop-" not in e["path"]], start
    # By hand.
    a, b = looped(run("tune", ("drag", "loop-from-slider", 60)))
    assert a != "0:00" and b == "2:56", (a, b)
    a, b = looped(run("loop", ("drag", "loop-to-slider", 60)))
    assert a == "1:02" and b > "1:30", (a, b)
    # By typing, in either order.
    r = run("tune", "loop-from-value", ("type", "1:23"), ("key", "Enter"), "loop-to-value", ("type", "1:40.5"), ("key", "Enter"))
    assert looped(r) == ("1:23", "1:40.5"), looped(r)
    # Leaving the box takes the value too, Escape doesn't, and nonsense changes nothing.
    assert looped(run("loop", "loop-from-value", ("type", "70"), "loop-to-value", ("key", "Escape"))) == ("1:10", "1:23.4")
    assert looped(run("loop", "loop-to-value", ("type", "2:00"), ("key", "Escape"))) == ("1:02", "1:23.4")
    for typed in "soon", "-3", "1:2:3:4":
        assert looped(run("loop", "loop-to-value", ("type", typed), ("key", "Enter"))) == ("1:02", "1:23.4"), typed

def a_loop_always_makes_sense():
    typed = lambda end, what: looped(run("loop", f"loop-{end}-value", ("type", what), ("key", "Enter")))
    # A start after the end, an end before the start, too short, and further than the song goes.
    assert typed("from", "1:50") == ("1:50", "2:56")
    assert typed("to", "0:30") == ("0:00", "0:30")
    assert typed("to", "1:02.1") == ("1:01.6", "1:02.1")
    assert typed("to", "9:00") == ("1:02", "2:56")
    assert typed("from", "9:00") == ("2:55.5", "2:56")
    r = run("loop", ("focus", "loop-from-slider"), ("key", "ArrowRight"), ("key", "ArrowRight"), ("focus", "loop-to-slider"), ("key", "ArrowLeft"))
    assert looped(r) == ("1:04", "1:22.4"), looped(r)
    r = run("loop", ("focus", "loop-to-slider"), ("key", "Home"))
    assert looped(r) == ("1:02", "1:02.5"), looped(r)

def a_loop_goes_with_its_song_or_when_it_is_off():
    assert looped(run("loop", "now-next")) is None
    assert looped(run("loop", "loop-off")) is None and looped(run("loop", "tune-reset")) is None
    # Neither pitch nor speed goes with it.
    r = run("loop-tune", "loop-off")
    assert looped(r) is None and tune(r) == (3, 125)
    assert looped(run("loop-tune", "speed-up", ("drag", "seek", 100), "now-play")) == ("1:02", "1:23.4")
    # It shows beside the artist when the panel is closed.
    assert "1:02\u20131:23" in run("loop-cover").words and "\u2013" not in run("loop-cover", "tune", "loop-off", "tune").words

def loudness(scene, *steps):
    """The volume after these steps. It is saved at once when the player opens or closes, which needs no real clock."""
    r = run(scene, *steps, "bar-song" if scene == "playing" else ("key", "Escape"))
    return r.lib["volume"]["level"], r.lib["volume"]["muted"]

def the_volume_slider_comes_and_goes():
    away = {"type": "move", "x": 400, "y": 300}
    for scene, key in ("playing", "bar-volume"), ("now", "volume"):
        over = {"type": "move", "key": key}
        assert not run(scene).box("volume-card")
        x, y, w, h = run(scene, over).box("volume-card")
        assert x >= 0 and y >= 0 and x + w <= 1080 and y + h <= 760
        # Dragged from its middle.
        assert 25 <= loudness(scene, over, ("drag", "volume-slider", -28))[0] <= 35
    # From the button onto the slider, and there it stays. Only a real clock takes it away.
    on = {"type": "move", "key": "bar-volume"}, {"type": "move", "key": "volume-slider"}
    assert run("playing", *on, ("wait", 2), live=True).box("volume-card")
    assert not run("playing", *on, away, ("wait", 2), live=True).box("volume-card")

def the_volume_has_a_wheel_keys_and_mute():
    for scene, key in ("playing", "bar-volume"), ("now", "volume"):
        after = partial(loudness, scene)
        wheel = lambda dy: {"type": "wheel", "key": key, "dy": dy}
        assert after(key) == (100, True) and after(key, key) == (100, False)
        # Less than one hundredth adds up.
        assert after(*[wheel(-15)] * 3) == (85, False) and after(*[wheel(-2)] * 3) == (98, False)
        assert after(("focus", key), ("key", "ArrowDown"), ("key", "ArrowLeft"), ("key", "ArrowUp")) == (95, False)
        # Muted, only turning it up brings the sound back.
        muted = ("focus", key), ("key", "ArrowDown"), key
        assert after(*muted, ("key", "ArrowDown"), wheel(0), wheel(-30)) == (95, True)
        assert after(*muted, ("key", "ArrowUp")) == (100, False)
        # A press on nothing brings some back.
        assert after(("focus", key), ("key", "Home")) == (0, False) and after(("focus", key), ("key", "Home"), key) == (50, False)
    # The next song is as loud, and it is saved even when the pointer stays.
    r = run("playing", "bar-next", {"type": "wheel", "key": "bar-volume", "dy": -15}, "bar-volume", ("wait", 2), live=True)
    assert r.lib["volume"] == {"level": 95, "muted": True}, r.lib["volume"]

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

def nothing_behind_the_player_can_be_reached():
    for size in WIDE, PHONE:
        nothing_gets_through("now", size, "now")
        for side in "now-lyrics", "queue", "tune": nothing_gets_through("now", size, "now", side, ways=["a press"], keys=[["Shift+Tab"]])

def no_page_can_be_reached_behind_the_player():
    # All pages lie in the same box, so two do. Offline has songs that are still on their way, and their progress stands in the page.
    for size, scene, *bar in (WIDE, "album", "bar-tune", "tune"), (PHONE, "offline", "bar"):
        nothing_gets_through("now", size, scene, *bar, ways=["a press", "a swipe"], keys=[["Shift+Tab"], ["End"]])

def nothing_behind_the_sheet_can_be_reached():
    for size, scene, *steps in (WIDE, "add"), (PHONE, "now", "queue", "add"):
        nothing_gets_through("scrim", size, scene, *steps, ways=["a swipe", "a wheel", "the pointer", "a middle press"])
        # These close it, and do no more than that.
        nothing_gets_through("scrim", size, scene, *steps, ways=["a press", "a double press", "a right press", "a long press"], keys=None, closes=True)

def nothing_behind_a_message_can_be_reached():
    # Over the page, over the top of the big player, and over the sheet and what that covers.
    for size, opens in (WIDE, "bar-lyrics"), (PHONE, "bar"):
        for steps in [], [opens], ["add-3"]:
            r = run("message", *steps, size=size)
            x, y, w, h = r.box("notice-words")
            for what, how in WAYS.items():
                after = run("message", *steps, {"x": x + w / 2, "y": y + h / 2} | how, ("wait", 1), size=size)
                same(r, after, "notice", f"{what} on a message over {steps} {size}")
                gone = what in ("a press", "a double press", "a long press")
                # On a slow computer the song has failed by now too, and says so in a message of its own.
                there = "a message as long as they get" in after.words.lower() if gone else after.box("notice-words")
                assert gone != bool(there), f"{what} on a message over {steps} {size}: is it there?"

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
    return {"ok": {"songs": songs, "links": [], "next": next}, "wait_ms": wait_ms}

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
    slow = [found(SONGS, "2"), found(MORE[0], "3", 2500)]
    before = run("results", *SEARCH, ("scroll", 3000), ("scroll", -90), ("scroll", 30), searches=slow)
    after = run("results", *SEARCH, ("scroll", 3000), ("scroll", -90), ("scroll", 30), ("wait", 2.5), searches=slow)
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

def recent_searches_clear_on_a_second_press():
    for size in "1080x760", "360x560":
        r = run("recent", ("double-tap", "clear-recent"), size=size)
        assert len(r.lib["searches"]) == 3 and "Clear all" in r.words, "a double tap only asks"
        r = run("recent", "clear-recent", ("wait", 1), "clear-recent", size=size, live=True)
        assert r.lib["searches"] == [] and "Find music" in r.words, r.lib["searches"]
        r = run("recent", "clear-recent", ("wait", 5), "clear-recent", size=size, live=True)
        assert len(r.lib["searches"]) == 3, "the first press is forgotten after a while"
    r = run("recent", "forget-0", ("wait", 1), "forget-0")
    assert len(r.lib["searches"]) == 1 and "clear-recent" not in r.words, "one search has its own button"

def every_blank_page_says_what_to_do():
    says = {"empty": "Find music", "visit-failed": "Can't reach YouTube", "visit-empty": "No songs in it", "playlists-none": "No playlists found", "search-none": "No songs found", "search-failed": "Can't reach YouTube", "first-library": "Nothing here yet", "folder-empty": "No music here", "folder-lost": "Can't open this folder",
            "first-album": "No songs yet", "first-offline": "Nothing offline", "first-history": "Nothing played yet", "history-none": "No matches",
            "queue-one": "Press + on any song", "roman-failed": "Couldn't get the Japanese dictionary", "lyrics-none": "No lyrics for this song", "lyrics-failed": "Can't reach YouTube"}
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
    for scene in "recent", "results", "visit", "artist", "library", "export", "album", "folder", "folder-now", "offline", "history", "now", "queue", "roman", "roman-failed", "tune-on", "tune-type", "loop":
        icons = [e for e in json.loads(run(scene).words)["elements"] if e.get("role") == "button" and e["rect"][2:] == [44, 44] and e["key"] not in ("volume", "bar-volume")]
        # The volume has its slider instead.
        assert len(icons) > 2 and all(e.get("help") for e in icons), (scene, [e["path"] for e in icons if not e.get("help")])

def together(*jobs):
    """Runs these side by side."""
    with ThreadPoolExecutor(8) as pool: list(pool.map(lambda job: job(), jobs))

# What a search for each kind finds, and the pages behind some of it.
KINDS = {k: {"ok": YOUTUBE[k] | {"next": None}} for k in ("top", "albums", "artists", "playlists", "videos")}
ALBUM_LINK, OTHER_LINK = (l["id"] for l in YOUTUBE["albums"]["links"][:2])
ARTIST = YOUTUBE["top"]["links"][0]["id"]
LINES = YOUTUBE["list"]["songs"]

def opened(songs, next=None, wait_ms=0, **more):
    return {"ok": {"title": "", "by": "", "info": "", "art": "", "total": 0, "songs": songs, "next": next, "list": None, "shelves": []} | more, "wait_ms": wait_ms}

# An album of nine songs that come three at a time, with one of them twice.
PARTS = {"top": KINDS["top"], ALBUM_LINK: opened(LINES[:3], "p2", total=9), "p2": found(LINES[2:6], "p3"), "p3": found(LINES[6:9])}
line = lambda i: f"{i}-{LINES[i]['id']}"
NINE = [s["title"] for s in LINES[:9]]
# Finds that album and opens it.
OPEN = [*FIRST_SEARCH, ("wait", 1), "link-" + ALBUM_LINK, ("wait", 1)]
visit = partial(run, "empty", *OPEN, searches=[found(SONGS)])

def every_kind_has_a_tab_and_is_asked_for_once():
    steps = [*FIRST_SEARCH, "tab-Albums", "tab-Artists", "tab-Playlists", "tab-Videos", ("wait", 1), "tab-All", "tab-Albums", ("wait", 1)]
    r = run("empty", *steps, searches=[found(SONGS), KINDS["albums"], KINDS["artists"], KINDS["playlists"], KINDS["videos"]], pages=PARTS)
    assert [a["kind"] for a in r.asked] == ["songs", "albums", "artists", "playlists", "videos"] and r.opened == ["top"], r.asked
    assert r.box("link-" + ALBUM_LINK) and "Nujabes · 2015" in r.words
    # A new search stays with the tab, and doesn't look for the others.
    r = run("empty", *FIRST_SEARCH, "tab-Artists", "search", ("type", " two"), ("key", "Enter"), ("wait", 1), searches=[found(SONGS), KINDS["artists"], KINDS["artists"]], pages=PARTS)
    assert [(a["kind"], a["query"]) for a in r.asked] == [("songs", "nujabes"), ("artists", "nujabes"), ("artists", "nujabes two")], r.asked
    r = run("empty", *FIRST_SEARCH, "tab-Albums", ("wait", 1), ("scroll", 5000), ("wait", 1), searches=[found(SONGS), {"ok": YOUTUBE["albums"]}, DOWN], pages=PARTS)
    assert r.asked[2]["next"] == "to-2" and "load-more" in r.words, r.asked

def the_best_matches_stand_above_the_songs():
    r = run("empty", *FIRST_SEARCH, ("wait", 1), searches=[found(SONGS)], pages=PARTS)
    assert r.box("link-" + ARTIST)[1] < r.box("results")[1] + 200 and r.count == 20
    # Without them, and while they are late, the songs are there all the same.
    for top in DOWN, KINDS["top"] | {"wait_ms": 5000}, found([]):
        r = run("empty", *FIRST_SEARCH, ("wait", 1), searches=[found(SONGS)], pages={"top": top})
        assert r.count == 20 and not r.box("link-" + ARTIST)

def a_list_plays_on_while_its_songs_arrive():
    r = visit("play-visit", ("wait", 2.5), pages=PARTS)
    assert r.queue == NINE and r.at == 0 and r.lib["queue"]["rest"] is None and not r.lib["albums"], r.queue
    assert r.opened == sorted([ALBUM_LINK, "p2", "p3", "top"]), r.opened
    r = visit(line(1), "bar-next", "bar-prev", "bar-next", ("wait", 2), pages=PARTS)
    assert r.queue == NINE and r.at == 2, (r.at, r.queue)
    # At the end of what is here the music waits, and goes on by itself.
    late = PARTS | {"p2": found(LINES[2:6], "p3", 5000)}
    r = visit(line(2), "bar-next", pages=late)
    assert r.at == 2, r.at
    r = visit(line(2), "bar-next", ("wait", 5), pages=late)
    assert r.at == 3 and len(r.queue) >= 6, r.at
    # Unless someone paused or went back into the song meanwhile, or closed the app.
    def interrupted(step):
        r = visit(line(2), "bar-next", step, ("wait", 5), pages=late)
        assert r.at == (2 if step == "bar-play" else 1) and len(r.queue) >= 6, (step, r.at)
    together(partial(interrupted, "bar-play"), partial(interrupted, "bar-prev"))
    left = visit(line(2), "bar-next", pages=PARTS | {"p2": DOWN}).lib
    r = run("empty", ("wait", 2.5), library=left, pages=PARTS)
    assert r.at == 2 and r.queue == NINE, (r.at, r.queue)

def shuffle_plays_every_song_once():
    orders = [visit("shuffle-visit", ("wait", 2.5), pages=PARTS).queue for _ in range(2)]
    assert all(sorted(q) == sorted(NINE) for q in orders) and any(q != NINE for q in orders), orders
    q = run("album", "shuffle-album")
    assert sorted(q.queue) == sorted(q.albums["Modal Soul"]) and q.lib["queue"]["source"] == {"kind": "album", "id": 1}
    assert len(run("offline", "shuffle-offline").queue) == 5

def something_else_ends_a_list():
    late = PARTS | {"p2": found(LINES[3:6], "p3", 3000)}
    # Back to the results, and a song from there.
    r = visit("play-visit", "back", row(0, SONGS[0]["title"]), ("wait", 3), pages=late)
    assert r.queue == [SONGS[0]["title"]] and r.lib["queue"]["rest"] is None, r.queue
    # A song from the queue button goes behind what is here, and the rest of the list behind that.
    r = visit("play-visit", "add-0", "pick-queue", ("wait", 3), pages=PARTS)
    assert len(r.queue) == 10 and r.queue.count(NINE[0]) == 2, r.queue

def a_list_is_saved_once_and_grows_by_itself():
    r = visit("save", ("wait", 2.5), pages=PARTS)
    assert r.albums == {"Luv(sic) Hexalogy": NINE} and not r.lib["kept"], r.albums
    a = r.lib["albums"][0]
    assert a["from"] == ALBUM_LINK and a["by"] == "Nujabes" and a["art"] and a["rest"] is None
    r = visit(("double-tap", "save"), ("wait", 1), pages=PARTS)
    assert not r.box("album-title") and len(r.lib["albums"]) == 1, "a double press adds it, and stays here"
    # The button now leads to the album, and back leads here again.
    r = visit("save", ("wait", 1), "save", pages=PARTS)
    assert r.box("album-title") and len(r.lib["albums"]) == 1
    r = visit("save", ("wait", 1), "save", "back", pages=PARTS)
    assert r.box("save") and not r.box("album-title") and len(r.lib["albums"]) == 1
    # Saved while it plays, so what is done to the album is done to the queue.
    r = visit("play-visit", "save", ("wait", 2), "save", "remove-1", pages=PARTS)
    assert r.queue == r.albums["Luv(sic) Hexalogy"] == NINE[:1] + NINE[2:], r.queue
    # Deleting it stops what was still to come.
    def delete_saved():
        r = visit("save", "save", "delete", ("wait", 0.8), "delete", ("wait", 3), pages=PARTS | {"p2": found(LINES[3:6], "p3", 4500)})
        assert not r.albums, r.albums
    def delete_playing():
        r = visit("play-visit", "save", "save", "delete", ("wait", 0.8), "delete", ("wait", 3), pages=PARTS | {"p2": found(LINES[3:6], "p3", 4500)})
        assert not r.albums and r.queue == NINE[:1], r.queue
    together(delete_saved, delete_playing)

def a_whole_list_is_kept_offline():
    r = visit("keep-visit", ("wait", 2.5), pages=PARTS)
    assert [s["title"] for s in r.lib["kept"]] == NINE == r.albums["Luv(sic) Hexalogy"]
    assert "0 of 9" in r.words
    assert "Added to your library" in visit("keep-visit", pages=PARTS).words
    # Let go of half way.
    r = visit("keep-visit", "keep-visit", ("wait", 2), pages=PARTS | {"p2": found(LINES[3:6], "p3", 2000)})
    assert not r.lib["kept"] and len(r.albums["Luv(sic) Hexalogy"]) == 9, r.lib["kept"]
    # From the album itself.
    r = visit("save", ("wait", 1.5), "save", "keep-album", ("wait", 1), pages=PARTS)
    assert len(r.lib["kept"]) == 9

def back_leads_to_the_same_place():
    down = [*FIRST_SEARCH, ("wait", 1), ("scroll", 400)]
    pages = PARTS | {ARTIST: {"ok": YOUTUBE["artist"]}}
    before = run("empty", *down, searches=[found(SONGS)], pages=pages)
    # The tab leads to where one was, and a second press to the start.
    again = run("empty", *down, "nav-library", "nav-search", ("wait", 1), searches=[found(SONGS)], pages=pages)
    assert before.rows == again.rows, (before.rows, again.rows)
    shelf = [e["id"] for e in YOUTUBE["artist"]["shelves"][0]["links"]][0]
    deep = [*FIRST_SEARCH, ("wait", 1), "link-" + ARTIST, ("wait", 1), {"type": "scroll", "key": "visit", "dy": -500}]
    place = lambda r: r.box("all-0")
    pages[shelf] = opened(LINES[:3])
    was = run("empty", *deep, searches=[found(SONGS)], pages=pages)
    assert place(was)
    now = run("empty", *deep, "link-" + shelf, ("wait", 1), ("key", "Escape"), ("wait", 1), searches=[found(SONGS)], pages=pages)
    assert place(was) == place(now), (place(was), place(now))
    r = run("empty", *deep, "nav-library", "nav-search", ("wait", 1), searches=[found(SONGS)], pages=pages)
    assert place(r) == place(was)
    r = run("empty", *deep, "nav-search", ("wait", 1), searches=[found(SONGS)], pages=pages)
    assert r.count == 20 and not r.box("visit")

def an_artist_has_songs_and_shelves_and_a_place_in_the_library():
    pages = PARTS | {ARTIST: {"ok": YOUTUBE["artist"]}, YOUTUBE["artist"]["shelves"][0]["all"]: {"ok": YOUTUBE["releases"]}}
    go = partial(run, "empty", *FIRST_SEARCH, ("wait", 1), "link-" + ARTIST, ("wait", 1), searches=[found(SONGS)], pages=pages)
    all = [s["title"] for s in YOUTUBE["artist"]["songs"]]
    r = go()
    assert len([e for e in r.all if (e.get("key") or "").startswith("top-")]) == 5 and not r.box("keep-visit")
    assert go("top-2").queue == all and go("top-2").at == 2
    r = go("all-songs", ("wait", 0.5), "save")
    assert list(r.albums) == ["Top songs"] and r.albums["Top songs"] == all, r.albums
    r = go({"type": "scroll", "key": "visit", "dy": -500}, "all-0", ("wait", 1))
    assert YOUTUBE["artist"]["shelves"][0]["all"] in r.opened and r.box("tiles")
    assert [a["id"] for a in go("save").lib["artists"]] == [ARTIST] and go("save", "save").lib["artists"] == []
    # From the library, and back there.
    r = go("save", "nav-library", "link-" + ARTIST, ("wait", 1))
    assert r.box("top-0")
    assert go("save", "nav-library", "link-" + ARTIST, ("wait", 1), "back").box("link-" + ARTIST)

def a_list_that_fails_can_be_asked_for_again():
    r = visit(pages={"top": KINDS["top"], ALBUM_LINK: DOWN})
    assert "Can't reach YouTube" in r.words and r.box("retry") and "Luv(sic) Hexalogy" in r.words
    assert visit("play-visit", "save", "shuffle-visit", "keep-visit", pages={"top": KINDS["top"], ALBUM_LINK: DOWN}).lib["queue"]["songs"] == []
    # The songs that are here play. The others stay wanted, for when the network is back.
    r = visit("play-visit", "save", ("wait", 1), pages=PARTS | {"p2": DOWN})
    assert r.queue == NINE[:3] and r.lib["queue"]["rest"] == r.lib["albums"][0]["rest"] == "p2" and "load-more" in r.words
    # Nobody else waits for them any more, so a tap on the page asks itself.
    own = {"queue": {"songs": [], "at": None, "repeat": "off"}, "next_id": 2, "albums": [{"id": 1, "title": "Own", "songs": SONGS[:2]}]}
    r = visit("play-visit", ("wait", 1), "nav-library", "album-1", "play-album", "nav-search", ("wait", 0.5), "load-more", ("wait", 1.5), library=own, pages=PARTS | {"p2": DOWN})
    assert r.queue == [s["title"] for s in SONGS[:2]] and r.box("load-more"), r.queue
    # YouTube no longer knows the rest.
    r = visit("save", ("wait", 1), pages=PARTS | {"p2": DOWN | {"refused": True}})
    assert r.albums["Luv(sic) Hexalogy"] == NINE[:3] and r.lib["albums"][0]["rest"] is None and "couldn't be loaded" in r.words

def a_saved_list_goes_on_after_a_restart():
    left = visit("play-visit", "save", ("wait", 1), pages=PARTS | {"p2": DOWN}).lib
    r = run("empty", ("wait", 2.5), library=left, pages=PARTS)
    assert r.queue == NINE == r.albums["Luv(sic) Hexalogy"] and r.at == 0, r.queue
    # And a library from before there were such lists.
    old = {"queue": {"songs": SONGS[:2], "at": 1, "repeat": "off"}, "next_id": 2, "albums": [{"id": 1, "title": "Old", "songs": SONGS[:2]}], "kept": SONGS[:1]}
    r = run("empty", "bar-prev", library=old)
    assert r.at == 0 and r.albums["Old"] == [s["title"] for s in SONGS[:2]] and len(r.lib["kept"]) == 1 and r.lib["artists"] == []

def a_list_that_is_stuck_does_not_hold_up_the_others():
    album = lambda id, rest: {"id": id, "title": f"List {id}", "songs": LINES[:1], "from": f"VL{id}", "rest": rest}
    left = {"queue": {"songs": SONGS[:2], "at": 0, "repeat": "off"}, "next_id": 5, "albums": [album(1, "bad"), album(2, "p2"), album(3, "worse"), album(4, "p4")]}
    pages = {"bad": DOWN, "worse": DOWN, "p2": found(LINES[1:3], "p3"), "p3": found(LINES[3:5]), "p4": found(LINES[1:4])}
    r = run("empty", ("wait", 7), library=left, pages=pages)
    assert [len(a["songs"]) for a in r.lib["albums"]] == [1, 5, 1, 4], {t: len(x) for t, x in r.albums.items()}
    assert [a["rest"] for a in r.lib["albums"]] == ["bad", None, "worse", None]
    # Also when the stuck one is what plays.
    r = run("empty", ("wait", 7), library=left | {"queue": left["queue"] | {"rest": "bad"}}, pages=pages)
    assert [len(a["songs"]) for a in r.lib["albums"]] == [1, 5, 1, 4], {t: len(x) for t, x in r.albums.items()}

def missing_songs_can_be_had_later():
    left = visit("keep-visit", ("wait", 1), "nav-library", "album-1", ("wait", 1), "remove-1", pages=PARTS | {"p2": DOWN | {"refused": True}}).lib
    a = left["albums"][0]
    assert a["cut"] and a["rest"] is None and len(a["songs"]) == 2, a
    whole = [NINE[0], *NINE[2:]]
    # From its own page, once.
    open_it = ["nav-library", "album-1", ("wait", 1)]
    r = run("empty", *open_it, "fill", ("wait", 3), library=left, pages=PARTS)
    assert list(r.albums.values()) == [whole] and not r.lib["albums"][0]["cut"] and not r.box("fill"), r.albums
    assert len(r.lib["kept"]) == 9, "the others are for offline too"
    # YouTube can't be reached now, so the button stays.
    r = run("empty", *open_it, "fill", ("wait", 1), library=left, pages={ALBUM_LINK: DOWN})
    assert r.box("fill") and "reach YouTube" in r.words
    # From the page of the list.
    r = run("empty", *OPEN, "save", ("wait", 3), searches=[found(SONGS)], library=left, pages=PARTS)
    assert list(r.albums.values()) == [whole] and not r.box("album-title"), r.albums

def lists_of_one_name_say_whose_they_are():
    album = lambda id, by: {"id": id, "title": "Top songs", "songs": LINES[:1], "from": f"VL{id}", "by": by}
    left = {"queue": {"songs": [], "at": None, "repeat": "off"}, "next_id": 3, "albums": [album(1, "Nujabes"), album(2, "Mac Miller")]}
    for steps in ["nav-library"], ["nav-library", "export"], [*FIRST_SEARCH, "add-0"]:
        r = run("empty", *steps, ("wait", 0.5), library=left, searches=[found(SONGS)])
        assert "Mac Miller" in r.words and "Top songs, Nujabes" in [e.get("label") for e in r.all], steps

def the_tab_in_view_says_so():
    r = run("empty", *FIRST_SEARCH, "tab-Artists", ("wait", 1), searches=[found(SONGS), KINDS["artists"]], pages=PARTS)
    tabs = {e["label"]: e.get("itemSelected", False) for e in r.all if (e.get("key") or "").startswith(("tab-", "nav-"))}
    assert tabs == {k: k in ("Artists", "Search") for k in ("All", "Albums", "Artists", "Playlists", "Videos", "Search", "Library", "History", "Settings")}, tabs

def the_name_stays_in_sight():
    for scene, key in ("visit", "visit"), ("artist", "visit"), ("album", "album"):
        # An album of five songs only scrolls on a phone.
        for size in ["1080x760", "360x560"][scene == "album":]:
            go = lambda *dy: run(scene, *({"type": "scroll", "key": key, "dy": y} for y in dy), size=size)
            top, down, up = go(), go(-300), go(-300, 300)
            assert down.box("small-name") and not top.box("small-name") and not up.box("small-name"), (scene, size)
            assert down.box("back") == top.box("back"), (scene, size)

def an_album_has_numbers_instead_of_its_cover():
    r = run("visit-playing")
    # The one with someone else says so. The others say what the top of the page says.
    rows = lambda r: [[e["text"] for e in r.all if e.get("text") and f"/{i}-{LINES[i]['id']}" in e["path"]] for i in range(5)]
    seen = rows(r)
    assert seen[0][0] == "1" and "Nujabes" not in seen[0] and "Nujabes & Cise Starr" in seen[3] and "3" not in seen[2], seen
    assert "Nujabes" in rows(run("visit"))[0], "a playlist names the artists"

def a_double_press_opens_a_page_and_nothing_on_it():
    twice = lambda r, key: [{"type": "tap", "x": r.box(key)[0] + 20, "y": r.box(key)[1] + 20, "gap": gap} for gap in (0.1, 1)]
    steps = [*FIRST_SEARCH, ("wait", 1)]
    go = lambda *more: run("empty", *steps, *more, searches=[found(SONGS)], pages=PARTS)
    r = go(*twice(go(), "link-" + ALBUM_LINK))
    assert r.box("play-visit") and not r.queue and not r.albums, r.queue
    # The button that opens the album is where that one has another.
    steps += ["link-" + ALBUM_LINK, ("wait", 1), "save", ("wait", 2.5)]
    r = go(*twice(go(), "save"))
    assert r.box("album-title") and not r.lib["kept"] and len(r.albums) == 1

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
    together(*(partial(sing, "now", "now-lyrics", *steps, song=song) for steps, song in ways),
             # On a phone, with the songs saved.
             *(partial(sing, "now", "now-lyrics", *steps, song=song, size=PHONE, here=ALBUM) for steps, song in (ways[0], ways[3])))

def lyrics_follow_a_song_picked_on_any_page():
    third = SONGS[3]
    # Some are saved, and the others' lyrics have to come.
    picks = (("results", [row(4, "mystline")], "mystline", [], WIDE), ("album", ["row-2"], "Thank you (feat. Apani B)", ALBUM, PHONE),
             ("library", ["album-2", "play-album"], "mystline", [id("mystline")], WIDE), ("offline", ["row-1"], "sea of cloud", [], PHONE),
             ("history", [f"3-{third['id']}"], third["title"], [third["id"]], WIDE))
    def pick(scene, steps, song, here, size):
        # The player was left with the lyrics open, and is opened again after another song was picked.
        bar = "bar-song" if size == WIDE else "bar"
        sing(scene, *([row(0, SONGS[0]["title"])] if scene == "results" else []), bar, "now-lyrics", "close", *steps, bar, song=song, size=size, here=here)
    together(*(partial(pick, *p) for p in picks),
             # Skipped in the small player, and opened again by its own lyrics button.
             *(partial(sing, "playing", "bar-lyrics", "close", "bar-next", again, song="sea of cloud") for again in ("bar-lyrics", "bar-song")))

def late_lyrics_never_land_on_the_next_song():
    a, b, c = ALBUM[:3]
    # The first song's come long after the second's.
    r = sing("now", "now-lyrics", "now-next", ("wait", 2.2), slow={a: 2000})
    assert r.at == 1 and a in r.asked_lyrics, (r.at, r.asked_lyrics)
    # Back at a song that was left while its lyrics were on their way.
    sing("now", "now-lyrics", "now-next", "now-prev", ("wait", 1.5), slow={a: 1200, b: 1200}, song=SONGS[0]["title"])
    # While the second's are on their way, the first's are gone.
    r = run("now", "now-lyrics", "now-next", ("wait", 1), slow={b: 9000}, live=True)
    assert "line 0" not in r.words, "the lyrics of the song before"

def lyrics_that_failed_are_asked_for_again():
    first = ALBUM[0]
    r = run("now", "now-lyrics", "retry", ("wait", 1), down=[first], live=True)
    assert r.asked_lyrics == [first] * 2, r.asked_lyrics
    sing("now", "now-lyrics", "now-next", down=[first], song="sea of cloud")
    r = run("now", "now-lyrics", "now-next", "now-prev", ("wait", 1), down=[first], live=True)
    assert r.asked_lyrics == [first, ALBUM[1], first], r.asked_lyrics

def songs_skipped_past_are_never_asked_for_lyrics():
    # Pressed within 0.4 s of each other they count as skipped, also when a busy computer draws late.
    r = sing("now", "now-lyrics", *[{"type": "key", "name": "MediaTrackNext", "gap": 0.05}] * 4, song="Light on the land")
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

def latin_letters_only_where_there_is_something_to_write():
    assert "a test" in run("now", "now-lyrics", ("wait", 1), live=True).words, "nobody is credited"
    for line in "line", "señor, déjà vu", "मैं तुमसे":
        assert not run("now", "now-lyrics", ("wait", 1), live=True, line=line).box("roman"), line
    # Off until someone turns it on. Then it stays on, for the next song and after a restart, and says nothing where it isn't needed.
    r = run("now", "now-lyrics", ("wait", 1), live=True, line="사랑해")
    assert r.box("roman") and "saranghae" not in r.words and not r.lib["roman"]
    r = sing_in_latin("now-lyrics", ("wait", 1), "roman", "now-next", line="사랑해")
    assert "saranghae 3" in r.words and r.lib["roman"] and r.at == 1
    r = sing_in_latin("now-lyrics", line="我爱你", library=r.lib)
    assert "wǒ ài nǐ 3" in r.words
    r = sing_in_latin("now-lyrics", ("wait", 1), "roman", line="我爱你", library=r.lib)
    assert "wǒ ài nǐ" not in r.words and not r.lib["roman"]

def sing_in_latin(*steps, **more): return run("now", *steps, ("wait", 1.5), live=True, **more)

def japanese_waits_for_its_readings():
    on = ["now-lyrics", ("wait", 1), "roman"]
    # Not there, and this computer is offline.
    r = sing_in_latin(*on, line="今日は")
    assert "Couldn't get the Japanese dictionary" in r.words and "kyō" not in r.words and r.box("line-0") and r.box("roman-retry")
    # Pressing it again tries again, and so does turning it off and on.
    assert sing_in_latin(*on, "roman-retry", line="今日は").box("roman-retry")
    assert not sing_in_latin(*on, "roman", line="今日は").box("roman-why")
    # What needs no readings is written all the same.
    r = sing_in_latin(*on, line="今日は 사랑해")
    assert "saranghae" in r.words and r.box("roman-why")
    # A kept song, with nothing from the network at all.
    r = sing_in_latin(*on, line="今日は", here=ALBUM, down=ALBUM, readings=True)
    assert "kyō wa 0" in r.words and not r.box("roman-why") and not r.asked_lyrics, r.asked_lyrics
    # Nobody can tell from the word which of the two it is. When someone heard the song, theirs counts, and they are named.
    r = sing_in_latin(*on, line="明日よ もう来ないでよ", readings=True)
    assert "ashita/asu yo mō konaide yo 0" in r.words and "VocaDB" not in r.words
    r = sing_in_latin(*on, line="明日よ もう来ないでよ", readings=True, sung=f"{SONGS[0]['id']} asu yo mou konaide yo")
    assert " asu yo mō konaide yo 0" in r.words and "ashita" not in r.words and "Readings from VocaDB" in r.words
    # While they are on their way it says so.
    assert run("roman-busy", ("wait", 1), live=True).box("roman-why")
    # However many wait for them, the lyrics of the next song come.
    r = run("roman-busy", *[("wait", 0.5), "now-next"] * 5, ("wait", 1), live=True)
    assert r.at == 5 and r.box("line-0"), r.at

def latin_letters_keep_the_place_in_the_song():
    for size in WIDE, PHONE:
        far = ["now-lyrics", ("wait", 1), ("drag", "seek", 60), ("wait", 1.5)]
        # Both ways: turned on far into the song, and going far into it while they are on.
        for steps in [*far, "roman"], [far[0], ("wait", 1), "roman", *far[2:]], [*far, "roman", ("wait", 1), "roman"]:
            r = sing_in_latin(*steps, line="사랑해", size=size)
            bright = [i for i in range(40) if (b := r.box(f"line-{i}")) and 150 < b[1] < 500]
            assert r.box("line-0")[1] < 0 and bright, (size, steps, r.box("line-0"))
        # A press on a line, or on what is under it, goes there.
        r = sing_in_latin("now-lyrics", ("wait", 1), "roman", ("wait", 1), "line-2", line="사랑해", size=size)
        assert re.search(r'"0:2[5-9]"', r.words), (size, re.findall(r'"\d:\d\d"', r.words))


def discord_is_off_until_someone_switches_it_on():
    assert not run("library", "nav-settings").lib.get("discord")
    for press in ["discord"], [("focus", "discord"), ("type", " ")]:
        assert run("library", "nav-settings", *press).lib["discord"], press
        assert not run("library", "nav-settings", *press, *press).lib["discord"], press


def new_versions_are_looked_for_until_someone_switches_that_off():
    r = run("library", "nav-settings")
    assert r.lib["updates"] and "acomusic " in r.words
    assert not run("library", "nav-settings", "updates").lib["updates"]
    assert run("library", "nav-settings", "updates", "updates").lib["updates"]


def the_message_about_a_new_version_leads_to_it():
    assert "Update to 9.9.9" in run("update-news", "notice-words").words
    # Any other message only goes away.
    assert "Check for updates" not in run("message", "notice-words").words

# The long ones first, so none is left running alone at the end.
CASES = [latin_letters_keep_the_place_in_the_song, japanese_waits_for_its_readings, latin_letters_only_where_there_is_something_to_write,
         a_folder_plays_and_nothing_of_it_is_exported, a_folder_shows_new_files, a_folder_leaves_the_library_and_its_files_stay,
         a_list_plays_on_while_its_songs_arrive, a_list_is_saved_once_and_grows_by_itself, an_artist_has_songs_and_shelves_and_a_place_in_the_library,
         back_leads_to_the_same_place, a_list_that_fails_can_be_asked_for_again, a_whole_list_is_kept_offline, a_wrong_file_or_none_changes_nothing,
         a_double_press_opens_a_page_and_nothing_on_it, missing_songs_can_be_had_later, every_kind_has_a_tab_and_is_asked_for_once,
         nothing_behind_the_sheet_can_be_reached,
         nothing_behind_the_player_can_be_reached, recent_searches_clear_on_a_second_press, something_else_ends_a_list, the_place_in_the_song_starts_over,
         late_lyrics_never_land_on_the_next_song, importing_again_doubles_nothing, the_best_matches_stand_above_the_songs, shuffle_plays_every_song_once,
         a_list_that_is_stuck_does_not_hold_up_the_others,
         lists_of_one_name_say_whose_they_are, the_tab_in_view_says_so, a_saved_list_goes_on_after_a_restart,
         the_name_stays_in_sight,
         an_album_has_numbers_instead_of_its_cover, songs_skipped_past_are_never_asked_for_lyrics, lyrics_that_failed_are_asked_for_again, nothing_behind_a_message_can_be_reached,
         lyrics_follow_every_way_to_change_the_song_in_the_player, lyrics_follow_a_song_picked_on_any_page, scrolling_loads_more_before_the_end,
         rows_keep_their_place_when_more_arrive, the_list_ends, a_failed_page_waits_for_a_tap, nothing_new_can_be_asked_again,
         a_new_search_never_mixes_with_a_late_page, clearing_the_field_starts_over, recent_searches, every_blank_page_says_what_to_do, blank_pages_lead_on,
         every_icon_button_has_a_tooltip, play_from_search, play_an_album_and_skip, the_small_panel_controls_the_music, repeat_goes_round, add_to_an_album_and_take_out,
         songs_added_while_an_album_plays_join_it, songs_taken_out_while_an_album_plays_leave_it, no_page_can_be_reached_behind_the_player,
         closing_with_a_double_press_reaches_nothing, what_lies_on_top_still_works, add_to_the_queue, take_out_of_the_queue, make_name_and_delete_an_album,
         a_double_tap_removes_no_more_than_one_thing, typing_finds_songs_and_never_reaches_the_player, keep_songs_offline, the_offline_page,
         songs_kept_while_the_offline_page_plays_join_it, export_one_some_or_all_albums, albums_move_to_a_fresh_install,
         sliders_stop_at_semitones_and_twentieths, what_is_changed_shows_beside_the_artist, exact_values_can_be_typed_and_nonsense_changes_nothing,
         a_loop_is_set_by_ear_by_hand_and_by_typing, a_loop_always_makes_sense, a_loop_goes_with_its_song_or_when_it_is_off,
         the_volume_slider_comes_and_goes, the_volume_has_a_wheel_keys_and_mute,
         small_steps_and_keys, back_to_normal_and_kept_for_the_next_song, discord_is_off_until_someone_switches_it_on,
         new_versions_are_looked_for_until_someone_switches_that_off, the_message_about_a_new_version_leads_to_it]

def check(case):
    began = time.monotonic()
    try:
        case()
        return f"pass  {case.__name__}  {time.monotonic() - began:.1f}s", True
    except Exception as e:
        return f"FAIL  {case.__name__}: {type(e).__name__} {str(e)[:400]}", False

if __name__ == "__main__":
    os.makedirs(WORK, exist_ok=True)
    unknown = {*sys.argv[1:]} - {c.__name__ for c in CASES}
    if unknown: sys.exit(f"no such case: {', '.join(unknown)}")
    with tempfile.TemporaryDirectory(dir=WORK) as FILES, ThreadPoolExecutor(SIDE) as pool:
        out = list(pool.map(check, [c for c in CASES if not sys.argv[1:] or c.__name__ in sys.argv[1:]]))
    print("\n".join(line for line, _ in out))
    sys.exit(not all(ok for _, ok in out))
