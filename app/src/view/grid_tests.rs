//! A library with more albums than covers are held at once.
use super::*;
use crate::tests::Alone;
use rune::{Env, Runtime};
use std::{collections::HashMap, time::Instant};

const SIZES: [(f32, f32); 2] = [(412.0, 892.0), (1080.0, 760.0)];
const MANY: usize = 300;

/// Every album has a cover of its own, at an address that turns everyone away.
fn stocked(size: (f32, f32), count: usize) -> (App, Alone) {
    let (mut app, one) = crate::tests::app(size);
    let song = crate::core::read_songs(include_str!("../../fixtures/songs.json"))[0].clone();
    app.library = Default::default();
    app.library.albums = (0..count).map(|i| {
        let mut x = song.clone();
        (x.id, x.art) = (format!("song{i}"), format!("https://127.0.0.1:1/{i:04}=w544-h544-l90-rj"));
        Album { id: i as _, title: format!("Album {i}"), songs: vec![x], ..Default::default() }
    }).collect();
    app.page = Page::Library;
    (app, one)
}

fn draw(rt: &mut Runtime<App>, frames: usize) {
    for _ in 0..frames {
        rt.invalidate();
        rt.frame(1.0 / 60.0);
    }
}

fn asked(s: &App) -> HashMap<(String, u32), Instant> { s.held.borrow().iter().map(|(key, (_, at))| (key.clone(), *at)).collect() }

/// Draws a few more times and says how many covers were asked for again. One that failed long enough ago may be.
fn asked_again(rt: &mut Runtime<App>) -> usize {
    let first = asked(&rt.state);
    draw(rt, 5);
    asked(&rt.state).iter().filter(|(key, at)| first.get(*key).is_none_or(|was| was != *at && at.duration_since(*was) < crate::RETRY)).count()
}

fn started(app: App, size: (f32, f32)) -> Runtime<App> {
    let mut rt = Runtime::new(app, root, size, Env::new(true, 2.0));
    draw(&mut rt, 60);
    rt
}

#[test]
fn covers_in_sight_are_asked_for_once_however_many_albums_there_are() {
    for size in SIZES {
        for (name, page) in [("library", Page::Library), ("export", Page::Export)] {
            let (mut app, _one) = stocked(size, MANY);
            app.page = page;
            let mut rt = started(app, size);
            let first = asked(&rt.state);
            assert!((6..=100).contains(&first.len()), "{size:?}, {name}: {} covers", first.len());
            assert_eq!(asked_again(&mut rt), 0, "{size:?}, {name}");
        }
    }
}

#[test]
fn choosing_an_album_for_a_song_asks_for_covers_once_too() {
    for size in SIZES {
        let (mut app, _one) = stocked(size, MANY);
        app.sheet = Sheet::AddTo(app.library.albums[0].songs[0].clone());
        let mut rt = started(app, size);
        assert_eq!(asked_again(&mut rt), 0, "{size:?}");
        assert!(rt.find("pick-0").is_some());
    }
}

/// The offline songs, 300 albums and "New album", all in their places and all in reach.
#[test]
fn every_tile_has_its_place_and_can_be_reached() {
    for size in SIZES {
        let (mut app, _one) = stocked(size, MANY);
        app.library.kept = vec![app.library.albums[0].songs[0].clone()];
        let mut rt = started(app, size);
        let columns = if size.0 >= WIDE { 4 } else { 2 };
        let place = |rt: &Runtime<App>, key: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}")).rect;
        let origin = place(&rt, "offline");
        for i in 1..columns * 2 {
            let at = place(&rt, &format!("album-{}", i - 1));
            let want = [origin[0] + (i % columns) as f32 * (origin[2] + M), origin[1] + (i / columns) as f32 * (origin[3] + M)];
            assert!((at[0] - want[0]).abs() < 0.6 && (at[1] - want[1]).abs() < 0.6, "{size:?}, tile {i}: {at:?}, not {want:?}");
        }
        for key in ["album-150", "album-299", "album-new", "offline"] {
            rt.update(|_, tx| tx.scroll_into_view(key));
            draw(&mut rt, 90);
            let seen = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("{size:?}: no {key}"));
            assert!(seen.visible[3] > HIT, "{size:?}: {key} is out of sight, {:?}", seen.visible);
        }
    }
}

/// Presses a tile in the part of the page that shows.
fn press(rt: &mut Runtime<App>, key: &str) {
    let [x, y, w, _] = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}")).rect;
    rt.pointer_move(x + w / 2.0, y + w / 2.0);
    rt.pointer_down(x + w / 2.0, y + w / 2.0);
    rt.pointer_up(x + w / 2.0, y + w / 2.0);
    draw(rt, 30);
}

fn show(rt: &mut Runtime<App>, key: &'static str) {
    rt.update(|_, tx| tx.scroll_into_view(key));
    draw(rt, 90);
}

#[test]
fn albums_stay_ticked_while_they_are_out_of_sight() {
    for size in SIZES {
        let (mut app, _one) = stocked(size, MANY);
        app.page = Page::Export;
        let mut rt = started(app, size);
        press(&mut rt, "album-1");
        show(&mut rt, "album-299");
        assert!(rt.find("album-1").is_none(), "{size:?}: album 1 was never away");
        press(&mut rt, "album-299");
        assert_eq!(rt.state.picked, [1, 299], "{size:?}");
        show(&mut rt, "album-0");
        press(&mut rt, "album-1");
        assert_eq!(rt.state.picked, [299], "{size:?}: a second press takes the tick away");
    }
}

/// A screen reader is told of the tiles that are built, and scrolls to the others by itself.
#[test]
fn a_screen_reader_comes_past_every_album() {
    use rune::rune_a11y::Action;
    for size in SIZES {
        let (app, _one) = stocked(size, MANY);
        let mut rt = started(app, size);
        let mut told = std::collections::HashSet::new();
        for _ in 0..200 {
            let tree = rt.accessibility_json().to_string();
            told.extend((0..MANY).filter(|i| tree.contains(&format!("\"album-{i}\""))));
            if !rt.accessibility_action("albums", Action::ScrollDown, None) { break }
            draw(&mut rt, 30);
        }
        assert_eq!(told.len(), MANY, "{size:?}");
    }
}

/// The player's queue and the sheet are in front of the library, and together they show more covers than are held otherwise.
#[test]
fn covers_in_sight_stay_when_there_are_more_than_are_held() {
    for size in [(1500.0, 1400.0), (1200.0, 2600.0)] {
        let (mut app, _one) = stocked(size, MANY);
        let other = |from: usize| (from..from + MANY).map(|i| {
            let mut x = app.library.albums[0].songs[0].clone();
            (x.id, x.art) = (format!("queue{i}"), format!("https://127.0.0.1:1/{i:04}=w544-h544-l90-rj"));
            x
        }).collect::<Vec<_>>();
        app.library.queue = other(1000);
        app.library.at = Some(150);
        (app.open, app.side) = (true, Side::Queue);
        app.sheet = Sheet::AddTo(app.library.queue[0].clone());
        let mut rt = started(app, size);
        show(&mut rt, "album-150");
        let count = asked(&rt.state).len();
        assert!(count > 100, "{size:?}: only {count} covers");
        assert_eq!(asked_again(&mut rt), 0, "{size:?}: of {count}");
    }
}

/// Scrolling through everything doesn't keep it all, once something is drawn anew.
#[test]
fn covers_out_of_sight_are_let_go() {
    for size in SIZES {
        let (app, _one) = stocked(size, MANY);
        let mut rt = started(app, size);
        for key in ["album-50", "album-100", "album-150", "album-200", "album-250", "album-299"] {
            rt.update(|_, tx| tx.scroll_into_view(key));
            for _ in 0..90 { rt.frame(1.0 / 60.0); }
        }
        draw(&mut rt, 2);
        let held = asked(&rt.state).len();
        assert!(held <= 150, "{size:?}: {held}");
    }
}
