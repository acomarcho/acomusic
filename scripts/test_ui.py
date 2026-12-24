#!/usr/bin/env python3
"""Clicks through the real app headlessly and checks what the Blood core saved.

Each case opens a screen with saved songs (app/src/scenes.rs), taps real buttons by their key, then
looks at library.json, history.json and the words on screen. Cases run side by side, each with its own
data folder. No sound is involved, and searches are answered from saved replies.

  cargo build --manifest-path app/Cargo.toml && scripts/test_ui.py
"""
import json, os, subprocess, sys, tempfile
from concurrent.futures import ThreadPoolExecutor

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
APP = os.environ.get("CARGO_TARGET_DIR", f"{ROOT}/app/target") + "/debug/acomusic"
WORK = os.path.expanduser("~/bloodtube-work/ui-tests")

SONGS = json.load(open(f"{ROOT}/app/fixtures/songs.json"))
MORE = json.load(open(f"{ROOT}/app/fixtures/more.json"))
ROW = 64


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
        self.asked = [json.load(open(f"{folder}/../searches/{n}")) for n in sorted(os.listdir(f"{folder}/../searches")) if n.endswith(".asked")]
        # Search rows in view as {key: top}, and how many rows the whole list has.
        found = {e["path"].split("/results/")[1]: e["rect"] for e in json.loads(words)["elements"] if "/results/rows" in e["path"]}
        box = next((e["rect"] for e in json.loads(words)["elements"] if e.get("key") == "results"), None)
        self.rows = {k[5:]: r[1] for k, r in found.items() if k.count("/") == 1 and r[1] + r[3] > box[1] and r[1] < box[1] + box[3]}
        self.count = found["rows"][3] / ROW if found else 0
        self.loading = "more" in self.rows and "load-more" not in words


def run(scene, *steps, size="1080x760", searches=()):
    """A step is a key to tap, ("double-tap", key), ("type", text), ("key", name), ("scroll", points) in
    the results, ("drag", key, points) from its middle to the right,
    ("flick", key, other) pressing on one and letting go on the other without a move between, ("focus", key), ("file", path) to answer the system's file window with (None cancels), or ("wait", seconds).
    `searches` answers each search or page in turn."""
    events, t = [], 0.4
    for step in steps:
        if isinstance(step, str):
            events.append({"t": t, "type": "tap", "key": step})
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
        os.mkdir(f"{d}/searches")
        for i, reply in enumerate(searches, 1):
            json.dump(reply, open(f"{d}/searches/{i}.json", "w"))
        p = subprocess.run(
            [APP, "--tree", f"{d}/tree.json", "--scene", scene, "--size", size, "--script", f"{d}/script.json", "--at", str(t)] + ["--realtime"] * (bool(searches) or any(s[0] == "file" for s in steps)),
            env=os.environ | {"RUNE_DIRS_ROOT": d, "ACOMUSIC_OFFLINE": "1", "ACOMUSIC_SEARCHES": f"{d}/searches"}, capture_output=True, text=True, timeout=50)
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

def found(songs, next=None, wait_ms=0):
    return {"ok": {"songs": songs, "next": next}, "wait_ms": wait_ms}

DOWN = {"err": "can't reach YouTube"}
# Types nothing new, just searches again for what the scene has in the field.
SEARCH = ["search", ("key", "Enter")]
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
    steps = [*SEARCH, ("scroll", 3000), ("scroll", -900), ("scroll", 3000)]
    r = run("results", *steps, searches=pages)
    assert len(r.asked) == 2 and "can't reach YouTube" in r.words, (len(r.asked), r.rows)
    assert r.count == 21 and list(r.rows)[-2].endswith(SONGS[-1]["id"]), r.rows
    r2 = run("results", *steps, "load-more", searches=pages)
    assert len(r2.asked) == 3 and r2.asked[1] == r2.asked[2]
    assert "can't reach YouTube" not in r2.words and r2.count > 21
    assert {k: y for k, y in r.rows.items() if k != "more"}.items() <= r2.rows.items(), (r.rows, r2.rows)

def nothing_new_can_be_asked_again():
    pages = [found(SONGS, "2"), found([], "5"), found(MORE[0], "6")]
    r = run("results", *SEARCH, ("scroll", 3000), ("scroll", -900), ("scroll", 3000), searches=pages)
    assert len(r.asked) == 2 and "load-more" in r.words, len(r.asked)
    r = run("results", *SEARCH, ("scroll", 3000), "load-more", searches=pages)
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


CASES = [scrolling_loads_more_before_the_end, rows_keep_their_place_when_more_arrive, the_list_ends, a_failed_page_waits_for_a_tap,
         nothing_new_can_be_asked_again, a_new_search_never_mixes_with_a_late_page, clearing_the_field_starts_over, recent_searches,
         every_blank_page_says_what_to_do, blank_pages_lead_on, every_icon_button_has_a_tooltip,
         play_from_search, play_an_album_and_skip, next_stops_at_the_end, repeat_goes_round, add_to_an_album_and_take_out,
         songs_added_while_an_album_plays_join_it, songs_taken_out_while_an_album_plays_leave_it,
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
