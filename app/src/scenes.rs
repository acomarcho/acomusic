//! Named screens for headless screenshots: `acomusic --snap out.png --scene results`.
//! The songs are a saved YouTube Music reply, so pictures don't depend on (or bother) its search.
//! Everything else goes through the same core calls as the app. Left out of shipped builds.

use crate::{App, Load, Page, Sheet, Side, core::{self, Change, Song}};

fn songs() -> Vec<Song> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/songs.json");
    core::read_songs(&std::fs::read_to_string(path).unwrap_or_default())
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
    s.results = Load::Ready(songs());
}

fn playing(s: &mut App) {
    results(s);
    if let Some(a) = s.library.albums.first() {
        let songs = a.songs.clone();
        s.change(Change::Play { songs, at: 0 });
    }
}

fn now(s: &mut App) {
    playing(s);
    s.open = true;
}

pub const ALL: &[(&str, fn(&mut App))] = &[
    ("empty", |_| {}),
    ("busy", |s| s.results = Load::Busy),
    ("results", results),
    ("playing", playing),
    ("now", now),
    ("lyrics", |s| {
        now(s);
        s.side = Side::Lyrics;
        if let Some(song) = s.song().cloned() {
            s.lyrics = core::lyrics(&song).map_or_else(|t| Load::Failed(t.why), Load::Ready);
        }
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
    ("history", |s| {
        playing(s);
        s.go(Page::History);
    }),
    ("add", |s| {
        playing(s);
        s.sheet = Sheet::AddTo(songs()[4].clone());
    }),
];
