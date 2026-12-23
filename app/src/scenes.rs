//! Named screens for headless screenshots: `pulse --snap out.png --scene results`.
//! They call the same core as the app, so the pictures show real data.

use crate::{App, Load, Page, Sheet, Side, core::{self, Change, Song}};

fn found(s: &mut App) -> Vec<Song> {
    let query = std::env::var("PULSE_QUERY").unwrap_or_else(|_| "nujabes".into());
    s.query = rune::TextEdit::new(&query);
    core::search(&query).unwrap_or_default()
}

fn results(s: &mut App) {
    let songs = found(s);
    s.results = Load::Ready(songs);
}

fn playing(s: &mut App) {
    results(s);
    if let Load::Ready(songs) = &s.results && !songs.is_empty() {
        let songs = songs.clone();
        s.change(Change::Play { songs, at: 0 });
    }
}

fn now(s: &mut App) {
    playing(s);
    s.open = true;
}

pub const ALL: &[(&str, fn(&mut App))] = &[
    ("empty", |_| {}),
    ("results", results),
    ("playing", playing),
    ("now", now),
    ("lyrics", |s| {
        now(s);
        s.side = Side::Lyrics;
        if let Some(song) = s.song().cloned() {
            s.lyrics = core::lyrics(&song).map_or(Load::Failed, Load::Ready);
        }
    }),
    ("queue", |s| {
        now(s);
        s.side = Side::Queue;
    }),
    ("library", |s| s.go(Page::Library)),
    ("album", |s| {
        if let Some(id) = s.library.albums.first().map(|a| a.id) { s.go(Page::Album(id)) }
    }),
    ("history", |s| s.go(Page::History)),
    ("add", |s| {
        results(s);
        if let Load::Ready(songs) = &s.results && let Some(song) = songs.first() { s.sheet = Sheet::AddTo(song.clone()) }
    }),
];
