//! Named screens for headless screenshots: `acomusic --snap out.png --scene results`.
//! The songs are a saved YouTube Music reply, so pictures don't depend on (or bother) its search.
//! Everything else goes through the same core calls as the app. The Mac's test builds can show them too,
//! see `scene` in drive.rs. Left out of shipped builds.

use crate::{App, Load, Page, Sheet, Side, core::{self, Change, Found, Song, Source}};
#[cfg(feature = "dev")]
use std::io::Write;

fn songs() -> Vec<Song> {
    core::read_songs(include_str!("../fixtures/songs.json"))
}

/// What a test run gets instead of YouTube: `1.json` in the folder `ACOMUSIC_SEARCHES` for the first
/// search or page, `2.json` for the second. A reply says how long to wait for it in `wait_ms`. What was
/// asked is written next to it as `1.asked`.
#[cfg(feature = "dev")]
pub fn saved_reply(req: &rune_json::Value) -> Option<String> {
    static ASKED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(1);
    let dir = std::env::var("ACOMUSIC_SEARCHES").ok()?;
    let n = ASKED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let _ = std::fs::write(format!("{dir}/{n}.asked"), rune_json::to_string(req).unwrap_or_default());
    Some(late(&format!("{dir}/{n}.json")))
}

/// The same for the lyrics of a song: `lyrics/ID.json`. Each time they are asked for adds a line to `lyrics/asked`.
#[cfg(feature = "dev")]
pub fn saved_lyrics(id: &str) -> Option<String> {
    let dir = std::env::var("ACOMUSIC_SEARCHES").ok()? + "/lyrics";
    if let Ok(mut asked) = std::fs::File::options().append(true).create(true).open(format!("{dir}/asked")) { let _ = writeln!(asked, "{id}"); }
    Some(late(&format!("{dir}/{id}.json")))
}

/// A saved reply, once its time is over.
#[cfg(feature = "dev")]
fn late(file: &str) -> String {
    let reply = std::fs::read_to_string(file).unwrap_or(r#"{"err":"nothing saved"}"#.into());
    let wait = rune_json::parse(&reply).ok().and_then(|d| d.root().get("wait_ms")?.as_u64()).unwrap_or(0);
    std::thread::sleep(std::time::Duration::from_millis(wait));
    reply
}

/// Three albums made the way a person would, once per data folder.
fn stocked(s: &mut App) {
    if !s.library.albums.is_empty() { return }
    let songs = songs();
    for (title, albums) in [("Modal Soul", ["Modal Soul", ""]), ("Champloo", ["samurai champloo music record departure", "samurai champloo music record impression"]), ("Late night", ["Spiritual State", "Child's Attraction / Yes"])] {
        s.change(Change::CreateAlbum(title.into()));
        let Some(id) = s.library.albums.last().map(|a| a.id) else { return };
        for song in songs.iter().filter(|x| albums.contains(&x.album.as_str())) {
            s.change(Change::AddSong(id, song.clone()));
        }
    }
    for song in songs.iter().take(7).rev() {
        s.change(Change::Play { songs: vec![song.clone()], at: 0 });
        let _ = core::played();
    }
}

fn results(s: &mut App) {
    stocked(s);
    s.query = rune::TextEdit::new("nujabes feather");
    s.results = Load::Ready(Found { songs: songs(), next: None });
}

fn playing(s: &mut App) {
    results(s);
    if let Some(id) = s.library.albums.first().map(|a| a.id) { s.change(Change::PlayList(Source::Album(id), 0)) }
}

/// The first album kept offline: two songs are there, the third is on its way.
fn saved(s: &mut App) {
    playing(s);
    let Some(a) = s.library.albums.first() else { return };
    s.change(Change::Keep(a.songs.clone()));
    s.library.saved.extend(s.library.kept.iter().take(2).map(|x| x.id.clone()));
    s.saver.now = s.library.kept.get(2).map(|x| (x.id.clone(), 0.43));
}

fn now(s: &mut App) {
    playing(s);
    s.open = true;
}

/// One song from the search page, so it is alone in the queue.
fn one_song(s: &mut App) {
    s.change(Change::Play { songs: vec![songs()[0].clone()], at: 0 });
    s.open = true;
}

fn lyrics(s: &mut App, source: fn(&Song) -> Result<core::Lyrics, core::Trouble>) {
    one_song(s);
    s.side = Side::Lyrics;
    s.words.source = source;
}

fn tune(s: &mut App, semitones: i64, percent: i64) {
    now(s);
    s.side = Side::Tune;
    s.change(Change::Tune(core::Tune { semitones, percent }));
}

const DOWN: &str = "can't reach YouTube";

pub const ALL: &[(&str, fn(&mut App))] = &[
    ("empty", |_| {}),
    ("recent", |s| for query in ["florin", "samurai champloo", "nujabes feather"] { s.change(Change::Searched(query.into())) }),
    ("recent-clear", |s| {
        for query in ["florin", "samurai champloo", "nujabes feather"] { s.change(Change::Searched(query.into())) }
        s.clearing = Some(std::time::Instant::now());
    }),
    ("busy", |s| s.results = Load::Busy),
    ("results", results),
    ("playing", playing),
    ("now", now),
    ("lyrics", |s| {
        now(s);
        s.side = Side::Lyrics;
    }),
    ("tune", |s| tune(s, 0, 100)),
    ("tune-on", |s| tune(s, 3, 125)),
    ("tune-type", |s| {
        tune(s, -3, 85);
        crate::tune::type_in(s, crate::tune::Dial::Speed);
    }),
    ("tune-cover", |s| {
        tune(s, 3, 125);
        s.side = Side::Cover;
    }),
    ("tune-bar", |s| {
        tune(s, 3, 125);
        s.open = false;
    }),
    ("queue", |s| {
        now(s);
        s.side = Side::Queue;
    }),
    ("library", |s| {
        playing(s);
        s.go(Page::Library);
    }),
    ("album", |s| {
        playing(s);
        if let Some(id) = s.library.albums.first().map(|a| a.id) { s.go(Page::Album(id)) }
    }),
    ("offline", |s| {
        saved(s);
        s.go(Page::Offline);
    }),
    ("export", |s| {
        playing(s);
        s.go(Page::Export);
        s.picked = s.library.albums.iter().take(2).map(|a| a.id).collect();
    }),
    ("offline-album", |s| {
        saved(s);
        if let Some(id) = s.library.albums.first().map(|a| a.id) { s.go(Page::Album(id)) }
    }),
    ("offline-library", |s| {
        saved(s);
        s.go(Page::Library);
    }),
    ("offline-now", |s| {
        saved(s);
        s.open = true;
    }),
    ("history", |s| {
        playing(s);
        s.go(Page::History);
    }),
    ("add", |s| {
        playing(s);
        s.sheet = Sheet::AddTo(songs()[4].clone());
    }),
    ("message", |s| {
        playing(s);
        s.say("a message as long as they get, because a song's title comes first: can't reach YouTube".into());
    }),
    // What someone sees before there is anything to show, and when nothing comes back.
    ("first-library", |s| s.go(Page::Library)),
    ("first-album", |s| {
        s.change(Change::CreateAlbum("New album".into()));
        if let Some(id) = s.library.albums.first().map(|a| a.id) { s.go(Page::Album(id)) }
    }),
    ("first-offline", |s| s.go(Page::Offline)),
    ("first-history", |s| s.go(Page::History)),
    ("first-add", |s| {
        s.results = Load::Ready(Found { songs: songs(), next: None });
        s.sheet = Sheet::AddTo(songs()[4].clone());
    }),
    ("search-none", |s| {
        s.query = rune::TextEdit::new("qwxzk");
        s.results = Load::Ready(Found::default());
    }),
    ("search-failed", |s| {
        s.query = rune::TextEdit::new("nujabes");
        s.results = Load::Failed(DOWN.into());
    }),
    ("history-none", |s| {
        playing(s);
        s.history_query = rune::TextEdit::new("qwxzk");
        s.go(Page::History);
    }),
    ("album-untitled", |s| {
        playing(s);
        if let Some(id) = s.library.albums.first().map(|a| a.id) { s.go(Page::Album(id)) }
        s.album_title = rune::TextEdit::new("");
    }),
    ("queue-one", |s| {
        one_song(s);
        s.side = Side::Queue;
    }),
    ("lyrics-busy", |s| lyrics(s, |_| loop { std::thread::park() })),
    ("lyrics-none", |s| lyrics(s, |_| Ok(core::Lyrics::default()))),
    ("lyrics-failed", |s| lyrics(s, |_| Err(DOWN.into()))),
];
