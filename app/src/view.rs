//! The screens. One layout that adapts: icons run down the side on wide windows and along the
//! bottom on phones.

use crate::core::{Change, Repeat, Song};
use crate::ui::*;
use crate::{App, Load, Page, Sheet, Side, icons};
use rune::{Cx, Drag, El, Icon, Phase, ScrollSpec, Tx, col, el, icon, row, text};

const WIDE: f32 = 720.0;

struct Frame {
    t: Theme,
    wide: bool,
    scale: f32,
    /// Room the system needs at the top, right, bottom and left.
    safe: [f32; 4],
    width: f32,
    height: f32,
}

pub fn root(s: &App, cx: &mut Cx<App>) -> El {
    let (width, height) = cx.window_size();
    let [top, right, bottom, left] = cx.safe_area();
    let bar = if cx.titlebar_inset() > 0.0 { S * 4.0 } else { 0.0 };
    let f = Frame {
        t: theme(cx),
        wide: width >= WIDE,
        scale: cx.env().scale,
        safe: [top + bar, right, bottom.max(cx.keyboard_inset()), left],
        width,
        height,
    };
    let page = match s.page {
        Page::Search => search(s, &f),
        Page::Library => library(s, &f),
        Page::Album(id) => album(s, &f, id),
        Page::History => history(s, &f),
    };
    let page = col().key("page").grow(1.0).min_h(0.0).min_w(0.0).items_center().child(page);
    let playing = s.song().is_some();
    let body = if f.wide {
        let main = row().w_full().grow(1.0).min_h(0.0).child(nav(s, &f)).child(page);
        let body = col().w_full().h_full().child(main);
        if playing { body.child(bar_wide(s, &f)) } else { body }
    } else {
        let body = col().w_full().h_full().child(page);
        if playing { body.child(bar_small(s, &f)).child(nav(s, &f)) } else { body.child(nav(s, &f)) }
    };
    let mut root = el().w_full().h_full().fill(f.t.bg)
        .child(body.pt(f.safe[0]).pr(f.safe[1]).pb(f.safe[2]).pl(f.safe[3]));
    if s.open && playing { root = root.child(now_playing(s, &f)) }
    if let Sheet::AddTo(song) = &s.sheet { root = root.child(add_to(s, &f, song)) }
    root
}

fn nav(s: &App, f: &Frame) -> El {
    let tab = |key: &str, label: &str, i: &'static Icon, page: Page, on: bool| {
        button(f.t, key, label, i, on).on_press(move |s: &mut App| s.go(page))
    };
    let tabs = [
        tab("nav-search", "Search", &icons::SEARCH, Page::Search, s.page == Page::Search),
        tab("nav-library", "Library", &icons::LIBRARY, Page::Library, matches!(s.page, Page::Library | Page::Album(_))),
        tab("nav-history", "History", &icons::HISTORY, Page::History, s.page == Page::History),
    ];
    if f.wide {
        col().key("nav").w(HIT + M * 2.0).h_full().pt(L).items_center().gap(S).children(tabs)
    } else {
        row().key("nav").w_full().h(HIT + S * 2.0).px(XL).center_y().justify_between().children(tabs)
    }
}

/// The scrolling column every page shares.
fn page(f: &Frame, key: &str, head: El, body: Vec<El>) -> El {
    let side = if f.wide { XL } else { M };
    col().w_full().max_w(COLUMN + side * 2.0).h_full()
        .child(el().w_full().px(side).pt(L).pb(M).child(head))
        .child(
            col().key(key.to_owned()).w_full().grow(1.0).min_h(0.0).px(side - S).pb(L).scroll(ScrollSpec::default())
                .children(body),
        )
}

/// Song rows where a tap plays the whole list from there.
fn songs(s: &App, f: &Frame, list: &[Song], end: impl Fn(usize, &Song) -> El) -> Vec<El> {
    let now = s.song().map(|x| x.id.as_str());
    list.iter().enumerate().map(|(i, song)| {
        let art = s.art(song, COVER, f.scale);
        song_row(f.t, format!("{}-{i}", song.id), song, art.as_ref(), now == Some(&song.id), end(i, song))
    }).collect()
}

fn play_from(list: &[Song], at: usize) -> impl Fn(&mut App) + 'static {
    let list = list.to_vec();
    move |s: &mut App| s.change(Change::Play { songs: list.clone(), at })
}

fn add_button(f: &Frame, i: usize, song: &Song) -> El {
    let song = song.clone();
    button(f.t, &format!("add-{i}"), "Add to album", &icons::PLUS, false)
        .on_press(move |s: &mut App| s.sheet = Sheet::AddTo(song.clone()))
}

fn length(f: &Frame, song: &Song) -> El {
    let shown = if song.secs > 0 { time(song.secs) } else { String::new() };
    text(shown).font(SMALL).color(f.t.dim)
}

fn search(s: &App, f: &Frame) -> El {
    let head = field(f.t, "search", "Search songs", &icons::SEARCH, &s.query, |s| &mut s.query, |s, _| s.search());
    let body = match &s.results {
        Load::Idle => vec![empty(f.t, &icons::SEARCH)],
        Load::Busy => skeleton(f),
        Load::Failed => vec![retry(f, |s| s.search())],
        Load::Ready(found) if found.is_empty() => vec![empty(f.t, &icons::CLOSE)],
        Load::Ready(found) => songs(s, f, found, |i, song| {
            row().center_y().gap(S).child(length(f, song)).child(add_button(f, i, song))
        }).into_iter().zip(found).map(|(r, song)| {
            // One tap plays one song. The queue is just that song.
            r.on_press(play_from(std::slice::from_ref(song), 0))
        }).collect(),
    };
    page(f, "results", head, body)
}

fn skeleton(f: &Frame) -> Vec<El> {
    (0..8).map(|i| {
        let line = |w: f32| el().h(S + 2.0).w(w).radius(S / 2.0).fill(f.t.raised);
        row().key(format!("wait-{i}")).w_full().h(ROW).px(S).gap(M).center_y()
            .child(el().size(COVER, COVER).radius(RADIUS).fill(f.t.raised))
            .child(col().gap(S).child(line(160.0 + (i * 37 % 80) as f32)).child(line(96.0)))
    }).collect()
}

fn retry(f: &Frame, again: fn(&mut App)) -> El {
    el().w_full().grow(1.0).center().child(button(f.t, "retry", "Try again", &icons::RETRY, true).on_press(again))
}

fn library(s: &App, f: &Frame) -> El {
    let side = if f.wide { XL } else { M };
    let columns = if f.wide { 4.0 } else { 2.0 };
    let room = f.width.min(COLUMN + side * 2.0 + if f.wide { HIT + M * 2.0 } else { 0.0 }) - side * 2.0
        - if f.wide { HIT + M * 2.0 } else { 0.0 };
    let size = ((room - M * (columns - 1.0)) / columns).floor();
    let mut tiles: Vec<El> = s.library.albums.iter().map(|a| {
        let id = a.id;
        let art = a.songs.first().and_then(|x| s.art(x, size, f.scale));
        col().key(format!("album-{id}")).role("button").label(a.title.clone()).focusable(true).w(size).gap(S)
            .child(cover(f.t, art.as_ref(), size).press_scale(0.98))
            .child(names(f.t, &a.title, "").grow(0.0))
            .on_press(move |s: &mut App| s.go(Page::Album(id)))
    }).collect();
    tiles.push(
        el().key("album-new").role("button").label("New album").focusable(true).size(size, size).radius(RADIUS)
            .border(1.0, f.t.line).hover_fill(f.t.raised).center().child(icon(&icons::PLUS, ICON).color(f.t.dim))
            .on_press(|s: &mut App| new_album(s)),
    );
    let grid = row().w_full().px(S).flex_wrap().gap(M).children(tiles);
    page(f, "albums", el(), vec![grid])
}

/// Makes an album and opens it with the title ready to be typed over.
fn new_album(s: &mut App) {
    s.change(Change::CreateAlbum("New album".into()));
    if let Some(id) = s.library.albums.last().map(|a| a.id) { s.go(Page::Album(id)) }
}

fn album(s: &App, f: &Frame, id: u64) -> El {
    let Some(a) = s.library.albums.iter().find(|a| a.id == id) else { return empty(f.t, &icons::DISC) };
    let title = rune::text_input(&s.album_title, TITLE).key("album-title").label("Album title").single_line()
        .color(f.t.text).grow(1.0).min_w(0.0)
        .on_edit(|s: &mut App| &mut s.album_title);
    let mut head = row().w_full().center_y().gap(S)
        .child(button(f.t, "back", "Back", &icons::BACK, true).on_press(|s: &mut App| s.go(Page::Library)))
        .child(title)
        .child(button(f.t, "delete", "Delete album", &icons::TRASH, false).on_press(move |s: &mut App| {
            s.change(Change::DeleteAlbum(id));
            s.go(Page::Library);
        }));
    if !a.songs.is_empty() {
        head = head.child(primary(f.t, "play-album", "Play album", &icons::PLAY).on_press(play_from(&a.songs, 0)));
    }
    let body = if a.songs.is_empty() { vec![empty(f.t, &icons::DISC)] } else {
        songs(s, f, &a.songs, |i, song| {
            let song_id = song.id.clone();
            row().center_y().gap(S).child(length(f, song)).child(
                button(f.t, &format!("remove-{i}"), "Remove", &icons::CLOSE, false)
                    .on_press(move |s: &mut App| s.change(Change::RemoveSong(id, song_id.clone()))),
            )
        }).into_iter().enumerate().map(|(i, r)| r.on_press(play_from(&a.songs, i))).collect()
    };
    page(f, "album", head, body)
}

fn history(s: &App, f: &Frame) -> El {
    let head = field(f.t, "history", "Search history", &icons::HISTORY, &s.history_query, |s| &mut s.history_query, |_, _| {});
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    let list: Vec<Song> = s.history.iter().map(|p| p.song.clone()).collect();
    let body = if list.is_empty() { vec![empty(f.t, &icons::HISTORY)] } else {
        songs(s, f, &list, |i, song| {
            row().center_y().gap(S)
                .child(text(ago(now.saturating_sub(s.history[i].at_ms) / 1000)).font(SMALL).color(f.t.dim))
                .child(add_button(f, i, song))
        }).into_iter().enumerate().map(|(i, r)| r.on_press(play_from(&list[i..=i], 0))).collect()
    };
    page(f, "plays", head, body)
}

fn ago(secs: u64) -> String {
    match secs {
        0..60 => "now".into(),
        60..3600 => format!("{}m", secs / 60),
        3600..86400 => format!("{}h", secs / 3600),
        _ => format!("{}d", secs / 86400),
    }
}

fn play_icon(s: &App) -> (&'static str, &'static Icon) {
    if s.playback.has_failed() { ("Try again", &icons::RETRY) }
    else if s.playback.is_playing() || s.playback.is_loading() { ("Pause", &icons::PAUSE) }
    else { ("Play", &icons::PLAY) }
}

fn transport(s: &App, f: &Frame, prefix: &str) -> El {
    let (label, i) = play_icon(s);
    let k = |name: &str| format!("{prefix}-{name}");
    let (r_icon, r_next) = match s.library.repeat {
        Repeat::Off => (&icons::REPEAT, Repeat::All),
        Repeat::All => (&icons::REPEAT, Repeat::One),
        Repeat::One => (&icons::REPEAT_ONE, Repeat::Off),
    };
    let side = if s.side == Side::Lyrics && s.open { Side::Lyrics } else { Side::Cover };
    row().center_y().gap(S)
        .child(button(f.t, &k("repeat"), "Repeat", r_icon, s.library.repeat != Repeat::Off)
            .on_press(move |s: &mut App| s.change(Change::Repeat(r_next))))
        .child(button(f.t, &k("prev"), "Previous", &icons::PREV, true).on_press(|s: &mut App| s.previous()))
        .child(primary(f.t, &k("play"), label, i).on_press(|s: &mut App| s.toggle()))
        .child(button(f.t, &k("next"), "Next", &icons::NEXT, true).on_press(|s: &mut App| s.change(Change::Next)))
        .child(button(f.t, &k("lyrics"), "Lyrics", &icons::LYRICS, side == Side::Lyrics).on_press(|s: &mut App| {
            if s.open { s.show(Side::Lyrics) } else {
                s.open = true;
                if s.side != Side::Lyrics { s.show(Side::Lyrics) }
            }
        }))
}

/// A draggable line. Fills whatever width it is given.
fn scrubber(s: &App, f: &Frame, key: &str) -> El {
    let (now, all) = (s.playback.time(), s.playback.duration());
    let part = if all > 0.0 { (now / all).clamp(0.0, 1.0) as f32 } else { 0.0 };
    el().key(key.to_owned()).role("slider").label("Position").range_value(now, 0.0, all.max(1.0))
        .w_full().h(L).center_y()
        .on_drag(|s: &mut App, d: &mut Drag, tx: &mut Tx| {
            let to = f64::from((d.x / d.w.max(1.0)).clamp(0.0, 1.0)) * s.playback.duration();
            if d.phase == Phase::Up && !d.cancelled() { s.playback.seek(to) }
            tx.instant();
        })
        .child(
            row().w_full().h(4.0).radius(2.0).fill(f.t.line)
                .child(el().h(4.0).w_frac(part).radius(2.0).fill(f.t.text)),
        )
}

fn bar_wide(s: &App, f: &Frame) -> El {
    let Some(song) = s.song() else { return el() };
    let art = s.art(song, COVER, f.scale);
    let left = row().key("bar-song").w(280.0).gap(M).center_y()
        .role("button").label("Now playing")
        .child(cover(f.t, art.as_ref(), COVER)).child(names(f.t, &song.title, &song.artist))
        .on_press(|s: &mut App| s.open = !s.open);
    let clock = |secs: f64| text(time(secs as u64)).font(SMALL).color(f.t.dim);
    let middle = row().grow(1.0).min_w(0.0).gap(M).center_y()
        .child(clock(s.playback.time())).child(scrubber(s, f, "bar-seek").shrink().min_w(0.0)).child(clock(s.playback.duration()));
    row().key("bar").w_full().h(COVER + M * 2.0).px(L).gap(XL).center_y().child(left).child(transport(s, f, "bar")).child(middle)
}

fn bar_small(s: &App, f: &Frame) -> El {
    let Some(song) = s.song() else { return el() };
    let art = s.art(song, COVER, f.scale);
    let (label, i) = play_icon(s);
    el().w_full().px(S).child(
        row().key("bar").w_full().h(ROW).pl(S).pr(S).gap(M).center_y().radius(RADIUS).fill(f.t.raised)
            .role("button").label("Now playing")
            .child(cover(f.t, art.as_ref(), COVER)).child(names(f.t, &song.title, &song.artist))
            .child(button(f.t, "bar-play", label, i, true).on_press(|s: &mut App| s.toggle()))
            .on_press(|s: &mut App| s.open = true),
    )
}

fn now_playing(s: &App, f: &Frame) -> El {
    let Some(song) = s.song() else { return el() };
    let side = if f.wide { XL } else { L };
    let head = row().w_full().justify_between()
        .child(button(f.t, "close", "Close", &icons::DOWN, true).on_press(|s: &mut App| s.open = false))
        .child(row().gap(S)
            .child(button(f.t, "queue", "Queue", &icons::QUEUE, s.side == Side::Queue).on_press(|s: &mut App| s.show(Side::Queue)))
            .child({
                let song = song.clone();
                button(f.t, "add", "Add to album", &icons::PLUS, false).on_press(move |s: &mut App| s.sheet = Sheet::AddTo(song.clone()))
            }));
    let size = (f.width - side * 2.0).min(f.height - f.safe[0] - f.safe[2] - 320.0).clamp(120.0, 400.0);
    let middle = match s.side {
        Side::Cover => el().w_full().grow(1.0).min_h(0.0).center().child(cover(f.t, s.art(song, 400.0, f.scale).as_ref(), size)),
        Side::Lyrics => lyrics(s, f),
        Side::Queue => queue(s, f),
    };
    let clock = |secs: f64| text(time(secs as u64)).font(SMALL).color(f.t.dim);
    let foot = col().w_full().max_w(400.0).gap(M)
        .child(names(f.t, &song.title, &song.artist).grow(0.0))
        .child(col().w_full()
            .child(scrubber(s, f, "seek"))
            .child(row().w_full().justify_between().child(clock(s.playback.time())).child(clock(s.playback.duration()))))
        .child(transport(s, f, "now").w_full().justify_between());
    col().key("now").absolute(0.0, 0.0).w_full().h_full().fill(f.t.bg).items_center().gap(L)
        .pt(f.safe[0] + S).pb(f.safe[2] + L).px(side)
        .child(head).child(middle).child(foot)
}

fn lyrics(s: &App, f: &Frame) -> El {
    let lines = match &s.lyrics {
        Load::Ready(l) if !l.lines.is_empty() => l,
        Load::Idle | Load::Busy => return el().w_full().grow(1.0),
        _ => return empty(f.t, &icons::LYRICS),
    };
    let now = s.line();
    col().key("lyrics").w_full().max_w(COLUMN).grow(1.0).min_h(0.0).gap(M).scroll(ScrollSpec::default())
        .children(lines.lines.iter().enumerate().map(|(i, (ms, words))| {
            let at = *ms as f64 / 1000.0;
            let line = text(words.clone()).key(format!("line-{i}")).font(TITLE).wrap().w_full()
                .color(if !lines.synced || now == Some(i) { f.t.text } else { f.t.faint });
            if lines.synced { line.on_press(move |s: &mut App| s.playback.seek(at)) } else { line }
        }))
}

fn queue(s: &App, f: &Frame) -> El {
    col().key("queue-list").w_full().max_w(COLUMN).grow(1.0).min_h(0.0).scroll(ScrollSpec::default()).children(
        songs(s, f, &s.library.queue, |_, song| length(f, song)).into_iter().enumerate()
            .map(|(i, r)| r.on_press(move |s: &mut App| s.change(Change::Jump(i)))),
    )
}

/// Tap an album to put the song in or take it out. The last row makes a new one.
fn add_to(s: &App, f: &Frame, song: &Song) -> El {
    let rows = s.library.albums.iter().map(|a| {
        let (id, has) = (a.id, a.songs.iter().any(|x| x.id == song.id));
        let (song, art) = (song.clone(), a.songs.first().and_then(|x| s.art(x, COVER, f.scale)));
        row().key(format!("pick-{id}")).role("button").label(a.title.clone()).focusable(true)
            .w_full().h(ROW).px(S).gap(M).center_y().radius(RADIUS).hover_fill(f.t.hover)
            .child(cover(f.t, art.as_ref(), COVER)).child(names(f.t, &a.title, ""))
            .child(el().size(HIT, HIT).center().child(if has { icon(&icons::CHECK, ICON).color(f.t.text) } else { el() }))
            .on_press(move |s: &mut App| s.change(
                if has { Change::RemoveSong(id, song.id.clone()) } else { Change::AddSong(id, song.clone()) },
            ))
    });
    let new = {
        let song = song.clone();
        row().key("pick-new").role("button").label("New album").focusable(true)
            .w_full().h(ROW).px(S).center_y().radius(RADIUS).hover_fill(f.t.hover)
            .child(el().size(COVER, COVER).radius(RADIUS).border(1.0, f.t.line).center().child(icon(&icons::PLUS, ICON).color(f.t.dim)))
            .on_press(move |s: &mut App| {
                s.change(Change::CreateAlbum(if song.album.is_empty() { song.title.clone() } else { song.album.clone() }));
                if let Some(id) = s.library.albums.last().map(|a| a.id) { s.change(Change::AddSong(id, song.clone())) }
            })
    };
    let card = col().key("sheet").w((f.width - M * 2.0).min(400.0)).max_h(f.height * 0.6).padding(S).radius(RADIUS)
        .fill(f.t.raised).border(1.0, f.t.line).scroll(ScrollSpec::default())
        .children(rows).child(new)
        .modal(true, |s: &mut App| s.sheet = Sheet::None);
    el().key("scrim").absolute(0.0, 0.0).w_full().h_full().fill(rune::Color::srgba(0x00000099)).center()
        .pb(f.safe[2]).child(card)
}
