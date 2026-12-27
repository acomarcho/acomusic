//! The screens. One layout that adapts: icons run down the side on wide windows and along the
//! bottom on phones.

use crate::core::{Album, Change, Repeat, Song, Source, Tune};
use crate::ui::*;
use crate::{App, Load, Page, Sheet, Side, albums, icons, local, tune};
use rune::{BackGestureEvent, Cx, Drag, El, GrowthSpec, Icon, Phase, ScrollSpec, Tx, col, el, icon, row, text};

mod found;
mod settings;
#[cfg(all(test, feature = "dev"))]
mod grid_tests;

const WIDE: f32 = 720.0;
/// Height of the player along the bottom of a wide window.
const BAR: f32 = COVER + M * 2.0;

#[derive(Clone, Copy)]
struct Frame {
    t: Theme,
    wide: bool,
    scale: f32,
    /// Room the system needs at the top, right, bottom and left.
    safe: [f32; 4],
    /// The window has no title bar of its own, so the top of the page moves it.
    moves: bool,
    width: f32,
    height: f32,
    /// A phone's keyboard covers the lower half.
    keyboard: bool,
}

pub fn root(s: &App, cx: &mut Cx<App>) -> El {
    s.drop_covers();
    let (width, height) = cx.window_size();
    let [top, right, bottom, left] = cx.safe_area();
    // The window's buttons sit on the page, on the left on a Mac and on the right on Windows, except in full screen.
    let right_buttons = cx.chrome_insets().trailing > 0.0;
    let moves = cx.titlebar_inset() > 0.0 || right_buttons;
    // Those on the right are as tall as the title bar, and stand where a page has its own.
    let bar = if right_buttons { TITLEBAR } else if moves { S * 4.0 } else { 0.0 };
    let f = Frame {
        t: theme(cx),
        wide: width >= WIDE,
        scale: cx.env().scale,
        safe: [top + bar, right, bottom.max(cx.keyboard_inset()), left],
        moves,
        width,
        height,
        keyboard: cx.keyboard_inset() > 0.0,
    };
    let page = match s.page {
        Page::Search => search(s, &f),
        Page::Library => library(s, &f),
        Page::Album(id) => album(s, &f, id),
        Page::Found => found::visit(s, &f),
        Page::Folder(id) => folder(s, &f, id),
        Page::Offline => offline(s, &f),
        Page::Export => export(s, &f),
        Page::History => history(s, &f),
        Page::Settings => settings::page(s, &f),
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
    // A press goes to the topmost thing that listens for one, and a background doesn't. So a page under the player must
    // stop listening, or the player's empty parts hand their presses to it. A screen reader still reads what is inert.
    let body = if s.open && playing { body.inert().a11y_hidden() } else { body };
    let mut root = el().w_full().h_full().fill(f.t.bg)
        .children(handle(&f))
        .child(body.pt(f.safe[0]).pr(f.safe[1]).pb(f.safe[2]).pl(f.safe[3]));
    if s.open && playing { root = root.child(now_playing(s, &f)) }
    if let Sheet::AddTo(song) = &s.sheet { root = root.child(add_to(s, &f, song)) }
    if let Some((words, _)) = &s.notice { root = root.child(notice(&f, words, playing, s.open)) }
    if s.closing.is_some() {
        root = root.child(el().key("closing").absolute(0.0, 0.0).w_full().h_full()
            .modal_exempt(true).on_press(|_: &mut App| {}).hover_passes_below().wheel_passes_below());
    }
    root.on_back_gesture(|s: &mut App, e, _: &mut Tx| match e {
        BackGestureEvent::Committed => s.back(),
        _ => s.open || s.sheet != Sheet::None || s.has_way_back(),
    })
}

/// The empty space at the top, down to the end of a page's header, moves the window, and a double click there zooms
/// it. Goes into a layer before everything else, so buttons and text boxes are above it and keep their presses.
fn handle(f: &Frame) -> Option<El> {
    f.moves.then(|| el().key("handle").absolute(0.0, 0.0).w_full().h(f.safe[0] + L + HIT).window_drag())
}

/// A short message that goes away by itself: above the player, or at the top when the player is open.
fn notice(f: &Frame, words: &str, playing: bool, open: bool) -> El {
    let below = if f.wide { if playing { BAR } else { 0.0 } } else { HIT + S * 2.0 + if playing { ROW } else { 0.0 } };
    let place = col().key("notice").absolute(0.0, 0.0).w_full().h_full().items_center().px(M);
    let place = if open { place.pt(f.safe[0] + S) } else { place.justify_end().pb(f.safe[2] + below + M) };
    place
        .child(row().key("notice-words").min_h(HIT).px(M).center_y().radius(RADIUS).fill(f.t.raised).border(1.0, f.t.line)
            // A press sends it away. Above the sheet too, so that neither closes the sheet nor picks what it covers.
            .modal_exempt(true).on_press(|s: &mut App| s.notice = None)
            .py(S).child(text(words.to_owned()).font(SMALL).color(f.t.text).wrap().shrink().min_w(0.0)))
}

fn nav(s: &App, f: &Frame) -> El {
    let tab = |key: &str, label: &str, i: &'static Icon, page: Page, on: bool| {
        button(f.t, key, label, i, on).role("tab").focus_selected(on).on_press(move |s: &mut App| s.open_tab(page))
    };
    let from = |root: Page| s.page == Page::Found && s.root == root;
    let tabs = [
        tab("nav-search", "Search", &icons::SEARCH, Page::Search, s.page == Page::Search || from(Page::Search)),
        tab("nav-library", "Library", &icons::LIBRARY, Page::Library, matches!(s.page, Page::Library | Page::Album(_) | Page::Folder(_) | Page::Offline | Page::Export) || from(Page::Library)),
        tab("nav-history", "History", &icons::HISTORY, Page::History, s.page == Page::History),
    ];
    // A phone has nothing to set yet.
    let settings = (!cfg!(target_os = "android")).then(|| tab("nav-settings", "Settings", &icons::SETTINGS, Page::Settings, s.page == Page::Settings));
    if f.wide {
        col().key("nav").w(HIT + M * 2.0).h_full().pt(L).pb(M).items_center().gap(S).children(tabs).child(el().grow(1.0)).children(settings)
    } else {
        row().key("nav").w_full().h(HIT + S * 2.0).px(XL).center_y().justify_between().children(tabs).children(settings)
    }
}

/// The column every page shares. `body` fills what the header leaves.
fn page(f: &Frame, head: Option<El>, body: El) -> El {
    let side = if f.wide { XL } else { M };
    let page = col().w_full().max_w(COLUMN + side * 2.0).h_full().pt(L);
    let page = if let Some(head) = head { page.child(el().w_full().px(side).pb(M).child(head)) } else { page };
    // Rows have inner padding for their hover shape, so they reach out by the same amount to line up.
    page.child(col().w_full().grow(1.0).min_h(0.0).px(side - S).child(body))
}

fn scroll(key: &str) -> El {
    col().key(key.to_owned()).w_full().grow(1.0).min_h(0.0).pb(L).scroll(ScrollSpec::default()).scroll_edge_fade(L)
}

#[derive(Clone, Copy)]
enum List {
    Results,
    Album(u64),
    /// The page of YouTube in view.
    Visit,
    Folder(u64),
    Offline,
    History,
    Queue,
}

fn at(s: &App, list: List, i: usize) -> Option<&Song> {
    match list {
        List::Results => match &s.results(s.tab).found { Load::Ready(found) => found.songs.get(i), _ => None },
        List::Album(id) => s.library.albums.iter().find(|a| a.id == id)?.songs.get(i),
        List::Visit => s.opened()?.songs.get(i),
        List::Folder(id) => s.folders.get(&id)?.songs.get(i),
        List::Offline => s.library.kept.get(i),
        List::History => s.history.get(i).map(|p| &p.song),
        List::Queue => s.library.queue.get(i),
    }
}

/// Song rows, below what else is on the page. Only those in view are built, so a long history costs as much as a short one.
/// With `album`, who made it, they are the numbered songs of one.
fn songs(f: &Frame, key: &str, list: List, count: usize, above: Option<El>, album: Option<String>) -> El {
    let f = *f;
    let rows = col().key("rows").w_full().growth(GrowthSpec::default()).virtual_rows(
        count, ROW,
        // Rows that can be removed go by place, so a double tap on "remove" is seen as one even though the songs move up.
        move |s: &App, i| match (list, at(s, list, i)) {
            (List::Album(_) | List::Offline | List::Queue, _) => format!("row-{i}"),
            (_, song) => song.map_or_else(|| "more".into(), |x| format!("{i}-{}", x.id)),
        }.into(),
        move |s: &App, i| match (at(s, list, i), list) {
            (Some(x), _) => song(s, &f, list, i, x, album.as_deref()),
            (None, List::Results) => more(&f, &s.results(s.tab).more, |s| s.find_more()),
            (None, List::Visit) => more(&f, s.visit().map_or(&Load::Idle, |v| &v.more), |s| s.more_songs()),
            // They come by themselves.
            _ => waiting(&f, 0),
        },
    );
    scroll(key).children(above).child(match list {
        List::Results => rows.on_visible_rows(|s: &mut App, seen| s.saw_results(seen.end)),
        List::Visit => rows.on_visible_rows(|s: &mut App, seen| s.saw_songs(seen.end)),
        _ => rows,
    })
}

/// The row under a list while there is more to load.
fn more(f: &Frame, state: &Load<()>, again: fn(&mut App)) -> El {
    let (label, i, why) = match state {
        Load::Busy => return waiting(f, 0),
        Load::Failed(why) => ("Try again", &icons::RETRY, why.as_str()),
        Load::Idle | Load::Ready(()) => ("Load more", &icons::DOWN, ""),
    };
    row().w_full().h(ROW).px(S).center().gap(S)
        .child(button(f.t, "load-more", label, i, true).on_press(again))
        .child(text(why.to_owned()).font(SMALL).color(f.t.dim).wrap().shrink().min_w(0.0))
}

/// Tapping a song of a search or the history plays just that song. Anywhere else the rest of the list follows.
fn song(s: &App, f: &Frame, list: List, i: usize, song: &Song, album: Option<&str>) -> El {
    let art = if album.is_some() { number(f.t, i + 1) } else { cover(f.t, s.art(song, COVER, f.scale).as_ref(), COVER) };
    let under = if album.is_some_and(|by| by == song.artist) { "" } else { &song.artist };
    let playing = match list {
        List::Queue => s.library.at == Some(i),
        List::History => i == 0 && s.song().is_some_and(|now| now.id == song.id),
        _ => s.song().is_some_and(|now| now.id == song.id),
    };
    let side = |words: String| text(words).font(SMALL).color(f.t.dim);
    let length = side(if song.secs > 0 { time(song.secs) } else { String::new() });
    let end = row().center_y().gap(S).child(saved_mark(s, f, list, song));
    let end = match list {
        List::Results | List::Visit => end.child(length).child(add_button(f, &format!("add-{i}"), song)),
        List::Folder(_) => end.child(length).child(queue_button(f, &format!("add-{i}"), song)),
        List::History if local::is_local(&song.id) => end.child(side(ago(s.history[i].at_ms))).child(queue_button(f, &format!("add-{i}"), song)),
        List::History => end.child(side(ago(s.history[i].at_ms))).child(add_button(f, &format!("add-{i}"), song)),
        List::Queue if playing => end.child(length).child(el().size(HIT, HIT)),
        List::Queue => end.child(length).child(button(f.t, &format!("remove-{i}"), "Remove", &icons::CLOSE, false)
            .on_press(move |s: &mut App, tx: &mut Tx| if tx.press_clicks() < 2 { s.change(Change::Dequeue(i)) })),
        List::Offline => {
            let song = song.clone();
            end.child(length).child(button(f.t, &format!("remove-{i}"), "Remove", &icons::CLOSE, false)
                .on_press(move |s: &mut App, tx: &mut Tx| if tx.press_clicks() < 2 { s.keep(vec![song.clone()]) }))
        }
        List::Album(album) => {
            let id = song.id.clone();
            end.child(length).child(button(f.t, &format!("remove-{i}"), "Remove", &icons::CLOSE, false)
                // The next song slides under the finger, so the second half of a double tap would take it too.
                .on_press(move |s: &mut App, tx: &mut Tx| if tx.press_clicks() < 2 { s.change(Change::RemoveSong(album, id.clone())) }))
        }
    };
    let row = song_row(f.t, song, art, under, playing, end);
    match list {
        List::Results | List::History => {
            let song = song.clone();
            row.on_press(move |s: &mut App| s.change(Change::Play { songs: vec![song.clone()], at: 0 }))
        }
        List::Album(id) => row.on_press(move |s: &mut App| s.change(Change::PlayList(Source::Album(id), i))),
        List::Visit => row.on_press(move |s: &mut App| s.play_visit(i, false)),
        List::Folder(id) => row.on_press(move |s: &mut App| s.play_folder(id, i, false)),
        List::Offline => row.on_press(move |s: &mut App| s.change(Change::PlayList(Source::Offline, i))),
        List::Queue => row.on_press(move |s: &mut App| s.change(Change::Jump(i))),
    }
}

/// All songs have the same cover, so they are one album and rows of it needn't repeat that.
fn is_record(songs: &[Song]) -> bool { songs.len() > 1 && !songs[0].art.is_empty() && songs.iter().all(|x| x.art == songs[0].art) }

/// Says that a song is on this device, or how far along it is.
fn saved_mark(s: &App, f: &Frame, list: List, song: &Song) -> El {
    match &s.saver.now {
        _ if !s.is_kept(&song.id) => el(),
        _ if s.library.saved.contains(&song.id) => if matches!(list, List::Offline) { el() } else { icon(&icons::HERE, M).color(f.t.dim) },
        Some((id, part)) if *id == song.id => text(format!("{:.0}%", part * 100.0)).font(SMALL).color(f.t.dim),
        _ => icon(&icons::WAITING, M).color(f.t.dim),
    }
}

/// Keeps songs offline. Its circle is dashed while they are on their way, and filled once all of them are there.
fn keep_toggle(s: &App, f: &Frame, key: &str, songs: &[Song], on: bool) -> El {
    let there = songs.iter().all(|x| s.library.saved.contains(&x.id));
    let (label, i) = match (on, there) {
        (false, _) => ("Keep offline", &icons::DOWNLOAD),
        (true, false) => ("Stop and remove from this device", &icons::WAITING),
        (true, true) => ("Remove from this device", &icons::HERE),
    };
    button(f.t, key, label, i, on)
}

fn add_button(f: &Frame, key: &str, song: &Song) -> El {
    let song = song.clone();
    button(f.t, key, "Add to album", &icons::PLUS, false)
        .on_press(move |s: &mut App| s.sheet = Sheet::AddTo(song.clone()))
}

/// For a file of the user's own. Albums are for songs that play on every device.
fn queue_button(f: &Frame, key: &str, song: &Song) -> El {
    let song = song.clone();
    button(f.t, key, "Add to queue", &icons::PLUS, false).on_press(move |s: &mut App| {
        s.enqueue(song.clone());
        s.say("Added to queue".into());
    })
}

/// The way from a page without songs to the place that has them.
fn find_songs(f: &Frame) -> El {
    action(f.t, "find-songs", "Find songs", &icons::SEARCH).on_press(|s: &mut App| s.go(Page::Search))
}

fn search(s: &App, f: &Frame) -> El {
    let head = field(f.t, "search", "Search music", &icons::SEARCH, &s.query, |s| &mut s.query, |s, tx| {
        // Puts the phone's keyboard away, which would cover half the results.
        tx.blur();
        s.search();
    }, |s| s.clear_search());
    if !s.asked.is_empty() {
        // The tabs aren't part of the header, which stays as it is from page to page.
        return page(f, Some(head), col().key("search-body").w_full().grow(1.0).min_h(0.0).child(found::tabs(s, f)).child(found::results(s, f)));
    }
    let body = if !s.library.searches.is_empty() { recent(s, f) }
        else { blank(f.t, &icons::SEARCH, "Find music", "Songs, albums, artists and playlists.", None) };
    page(f, Some(head), body)
}

const OTHER_WORDS: &str = "Try another title or artist.";

/// The last searches, to do again with one press.
fn recent(s: &App, f: &Frame) -> El {
    let mut head = row().key("recent-head").w_full().h(HIT).pr(S).center_y().child(heading(f.t, "Recent").grow(1.0));
    // A single one has its own button.
    if s.library.searches.len() > 1 { head = head.child(clear_recent(s, f)) }
    scroll("recent").child(head).children(s.library.searches.iter().enumerate().map(|(i, query)| {
        let (again, gone) = (query.clone(), query.clone());
        row().key(format!("recent-{i}")).role("button").label(query.clone()).focusable(true)
            .w_full().h(HIT).px(S).gap(M).center_y().radius(RADIUS).hover_fill(f.t.raised)
            .child(icon(&icons::HISTORY, ICON).color(f.t.dim)).child(names(f.t, query, ""))
            .child(button(f.t, &format!("forget-{i}"), "Remove", &icons::CLOSE, false)
                .on_press(move |s: &mut App, tx: &mut Tx| if tx.press_clicks() < 2 { s.change(Change::ForgetSearch(gone.clone())) }))
            .on_press(move |s: &mut App| {
                s.query = rune::TextEdit::new(again.clone());
                s.search();
            })
    }))
}

/// Clears the list on a second press, since that can't be undone. The tick lands where the first press was.
fn clear_recent(s: &App, f: &Frame) -> El {
    let sure = s.clearing.is_some();
    let label = if sure { "Clear all" } else { "Clear recent searches" };
    let words = sure.then(|| text(label).font(SMALL).color(f.t.text).pl(EDGE));
    let (i, color) = if sure { (&icons::CHECK, f.t.text) } else { (&icons::TRASH, f.t.dim) };
    row().key("clear-recent").role("button").label(label).help(label).focusable(true)
        .h(HIT).center_y().radius(RADIUS).hover_fill(f.t.hover)
        .children(words).child(el().size(HIT, HIT).center().child(icon(i, ICON).color(color)))
        .on_press(|s: &mut App| match s.clearing {
            None => s.clearing = Some(std::time::Instant::now()),
            // A double tap is one press. Counting clicks misses one here, because the button gets wider under the finger.
            Some(since) if since.elapsed().as_secs_f64() < crate::DOUBLE => {}
            Some(_) => {
                s.clearing = None;
                s.change(Change::ForgetSearches);
            }
        })
}

fn skeleton(f: &Frame) -> El {
    col().w_full().grow(1.0).min_h(0.0).clip_y().children((0..8).map(|i| waiting(f, i)))
}

/// The shape of a song that is still loading.
fn waiting(f: &Frame, i: usize) -> El {
    row().key(format!("wait-{i}")).w_full().h(ROW).px(S).gap(M).center_y()
        .child(el().size(COVER, COVER).radius(RADIUS).fill(f.t.raised))
        .child(col().gap(S).child(bar(f, 160.0 + (i * 37 % 80) as f32)).child(bar(f, 96.0)))
}

/// Where a line of words will be.
fn bar(f: &Frame, w: f32) -> El { el().h(S + 2.0).w(w).radius(S / 2.0).fill(f.t.raised) }

/// Something didn't come back: why, and a button to ask again.
fn retry(f: &Frame, i: &'static Icon, why: &str, again: fn(&mut App)) -> El {
    blank(f.t, i, &sentence(why), "", Some(action(f.t, "retry", "Try again", &icons::RETRY).on_press(again)))
}

/// The side of a square in the grid of albums.
fn tile_size(f: &Frame) -> f32 {
    let side = if f.wide { XL } else { M };
    let columns = if f.wide { 4.0 } else { 2.0 };
    let nav = if f.wide { HIT + M * 2.0 } else { 0.0 };
    let room = (f.width - f.safe[1] - f.safe[3]).min(COLUMN + side * 2.0 + nav) - side * 2.0 - nav;
    ((room - M * (columns - 1.0)) / columns).floor()
}

/// An album in the grid. `over` is drawn on its cover.
fn tile(s: &App, f: &Frame, a: &Album, over: El) -> El {
    let size = tile_size(f);
    let art = s.album_art(a, size, f.scale);
    col().key(album_key(a)).role("button").label(album_label(a)).focusable(true).w(size).gap(S)
        .child(cover(f.t, art.as_ref(), size).press_scale(0.98).child(over))
        .child(names(f.t, &a.title, &a.by).grow(0.0).w(size))
}

/// Two artists can have a list of the same name.
fn album_label(a: &Album) -> String { if a.by.is_empty() { a.title.clone() } else { format!("{}, {}", a.title, a.by) } }

/// Only the tiles near the screen are built. Each one loads its cover, and a big library has more than are held at once.
fn grid(f: &Frame, count: usize, key: impl Fn(&App, usize) -> String + 'static, tile: impl Fn(&App, usize) -> El + 'static) -> El {
    let size = tile_size(f);
    let tiles = col().key("tiles").w_full().px(S).gap(M)
        .virtual_grid(count, (size, size + found::WORDS), move |s: &App, i| key(s, i).into(), tile)
        .virtual_overscan(1.0, 0.5);
    scroll("albums").child(tiles).on_scroll_offset_state(|s: &mut App, at, tx: &mut Tx| {
        s.scrolled.insert("library".into(), at.offset[1]);
        tx.live_only();
    })
}

fn album_key(a: &Album) -> String { format!("album-{}", a.id) }

fn library(s: &App, f: &Frame) -> El {
    let size = tile_size(f);
    let mut head = row().key("title").w_full().h(HIT).center_y().gap(S)
        .child(text("Library").font(TITLE).color(f.t.text).grow(1.0));
    if !s.library.albums.is_empty() {
        head = head.child(button(f.t, "export", "Export albums", &icons::EXPORT, false).on_press(|s: &mut App| s.go(Page::Export)));
    }
    head = head.child(button(f.t, "add-folder", "Add folder", &icons::FOLDER_ADD, false).on_press(|s: &mut App, tx: &mut Tx| s.pick_folder(tx)))
        .child(button(f.t, "import", "Import albums", &icons::IMPORT, false).mr(-EDGE).on_press(|s: &mut App, tx: &mut Tx| s.import(tx)));
    if s.library.albums.is_empty() && s.library.kept.is_empty() && s.library.artists.is_empty() && s.library.folders.is_empty() {
        let new = action(f.t, "album-new", "New album", &icons::PLUS).on_press(|s: &mut App| new_album(s));
        return page(f, Some(head), blank(f.t, &icons::LIBRARY, "Nothing here yet", "Make an album, or add a folder with your music.", Some(new)));
    }
    let f = *f;
    // A page that isn't an album has an icon for a cover.
    let place = move |key: &str, label: &str, i: &'static Icon, page: Page| {
        col().key(key.to_owned()).role("button").label(label.to_owned()).focusable(true).w(size).gap(S)
            .child(plain_cover(f.t, i, size).press_scale(0.98))
            .child(names(f.t, label, "").grow(0.0).w(size))
            .on_press(move |s: &mut App| s.go(page))
    };
    let new = move || col().key("album-new").role("button").label("New album").focusable(true).w(size).gap(S)
        .child(el().size(size, size).radius(RADIUS).border(1.0, f.t.line).hover_fill(f.t.raised).center().press_scale(0.98)
            .child(icon(&icons::PLUS, ICON).color(f.t.dim)))
        .child(names(f.t, "New album", "").grow(0.0))
        .on_press(|s: &mut App| new_album(s));
    // The offline songs come first if there are any, then folders, albums and artists, and the way to a new album last.
    let offline = usize::from(!s.library.kept.is_empty());
    let first = offline + s.library.folders.len();
    let folder = move |s: &App, i: usize| i.checked_sub(offline).and_then(|i| s.library.folders.get(i)).cloned();
    let count = first + s.library.albums.len() + s.library.artists.len() + 1;
    let artist = |s: &App, i: usize| i.checked_sub(s.library.albums.len()).and_then(|i| s.library.artists.get(i)).cloned();
    page(&f, Some(head), grid(&f, count, move |s, i| match i.checked_sub(first) {
        None => folder(s, i).map_or_else(|| "offline".into(), |x| format!("folder-{}", x.id)),
        Some(i) => s.library.albums.get(i).map(album_key).or_else(|| artist(s, i).map(|x| format!("link-{}", x.id))).unwrap_or_else(|| "album-new".into()),
    }, move |s, i| {
        let Some(i) = i.checked_sub(first) else {
            return folder(s, i).map_or_else(|| place("offline", "Offline", &icons::DOWNLOAD, Page::Offline),
                |x| place(&format!("folder-{}", x.id), &x.title, &icons::FOLDER, Page::Folder(x.id)));
        };
        if let Some(a) = s.library.albums.get(i) {
            let id = a.id;
            return tile(s, &f, a, el()).on_press(move |s: &mut App| s.go(Page::Album(id)));
        }
        let Some(link) = artist(s, i) else { return new() };
        found::link_tile(s, &f, &link, size)
    }))
}

/// The library's albums to tick, all at once if need be, and then save to a file.
fn export(s: &App, f: &Frame) -> El {
    let count = s.picked.len();
    let all = count == s.library.albums.len();
    let title = if count == 0 { "Export albums".into() } else { albums(count) };
    let head = row().key("title").w_full().h(HIT).center_y().gap(S)
        .child(button(f.t, "back", "Back", &icons::BACK, true).ml(-EDGE).on_press(|s: &mut App| s.go(Page::Library)))
        .child(text(title).font(TITLE).color(f.t.text).truncate().grow(1.0).min_w(0.0))
        .child(toggle(f.t, "pick-all", if all { "Select none" } else { "Select all" }, &icons::ALL, all).on_press(move |s: &mut App| {
            s.picked = if all { vec![] } else { s.library.albums.iter().map(|a| a.id).collect() };
        }));
    let done = primary(f.t, "export-picked", "Export", &icons::EXPORT);
    let head = head.child(if count == 0 { done.opacity(0.3) } else { done.on_press(|s: &mut App, tx: &mut Tx| s.export(tx)) });
    let g = *f;
    let tiles = move |s: &App, i: usize| s.library.albums.get(i).map_or_else(el, |a| {
        let f = &g;
        let (id, on) = (a.id, s.picked.contains(&a.id));
        let size = tile_size(f);
        let mark = row().absolute(0.0, 0.0).w(size).padding(S).justify_end().child(tick(f.t, on));
        tile(s, f, a, mark).role("checkbox").checked(on).on_press(move |s: &mut App| {
            if on { s.picked.retain(|x| *x != id) } else { s.picked.push(id) }
        })
    });
    page(f, Some(head), grid(f, s.library.albums.len(), |s, i| s.library.albums.get(i).map_or_else(String::new, album_key), tiles))
}

/// `None` when it couldn't be saved.
fn create_album(s: &mut App, title: String) -> Option<u64> {
    let before = s.library.albums.len();
    s.change(Change::CreateAlbum(title));
    s.library.albums.get(before).map(|a| a.id)
}

/// Makes an album and opens it with the title ready to be typed over.
fn new_album(s: &mut App) {
    if let Some(id) = create_album(s, "New album".into()) { s.go(Page::Album(id)) }
}

const ADD_HERE: &str = "Press + on any song to add it here.";

fn album(s: &App, f: &Frame, id: u64) -> El {
    let Some(a) = s.library.albums.iter().find(|a| a.id == id) else { return el() };
    let filled = !a.songs.is_empty();
    let title = rune::text_input(&s.album_title, if filled { found::hero_font(f) } else { TITLE }).key("album-title").label("Album title").placeholder("Album title", f.t.dim).single_line()
        .color(f.t.text).w_full().min_w(0.0)
        .on_edit(|s: &mut App| &mut s.album_title);
    let head = row().key("title").w_full().h(HIT).center_y().gap(S)
        .child(button(f.t, "back", "Back", &icons::BACK, true).ml(-EDGE).on_press(|s: &mut App| { s.back(); })).children(filled.then(|| found::small_name(s, f, &a.title)).flatten());
    // Deleting takes a second press on the tick, since it can't be undone. A double tap is one press.
    let delete = button(f.t, "delete", if s.sure { "Delete for good" } else { "Delete album" }, if s.sure { &icons::CHECK } else { &icons::TRASH }, s.sure)
            .on_press(move |s: &mut App, tx: &mut Tx| {
                if !s.sure { s.sure = true }
                else if tx.press_clicks() < 2 {
                    s.change(Change::DeleteAlbum(id));
                    s.back();
                }
            });
    // Without songs there is nothing to do but to name it.
    if !filled { return page(f, Some(head.child(title.grow(1.0)).child(delete)), blank(f.t, &icons::DISC, "No songs yet", ADD_HERE, Some(find_songs(f)))) }
    let on = (a.rest.is_none() && !a.cut || a.keep_rest) && a.songs.iter().all(|x| s.is_kept(&x.id));
    let buttons = row().key("actions").w_full().h(HIT).gap(S).center_y()
        .child(primary(f.t, "play-album", "Play album", &icons::PLAY).on_press(move |s: &mut App| s.change(Change::PlayList(Source::Album(id), 0))))
        .child(button(f.t, "shuffle-album", "Shuffle", &icons::SHUFFLE, false).on_press(move |s: &mut App| s.change(Change::Shuffle(Source::Album(id)))))
        .child(keep_toggle(s, f, "keep-album", &a.songs, on).on_press(move |s: &mut App| s.keep_album(id, !on)))
        .children(a.cut.then(|| found::fill_button(f, "fill", s.filling).on_press(move |s: &mut App| s.fill(id))))
        .children(if on { found::progress(s, f, &a.songs, a.songs.len()) } else { None })
        .child(el().grow(1.0)).child(delete);
    // One made here has no maker. When all of it is by one artist, that is as good.
    let by = if a.by.is_empty() && a.songs.iter().all(|x| x.artist == a.songs[0].artist) { &a.songs[0].artist } else { &a.by };
    let size = found::hero_size(f);
    let facts = found::facts(f, if a.cut { "Incomplete" } else { "" }, a.songs.len(), (a.rest.is_none() && !a.cut).then_some(&a.songs));
    let hero = found::hero(f, cover(f.t, s.album_art(a, size, f.scale).as_ref(), size), title, by, facts, buttons);
    let rows = songs(f, "album", List::Album(id), a.songs.len() + usize::from(a.rest.is_some()), Some(hero), is_record(&a.songs).then(|| by.clone()));
    page(f, Some(head), found::remembered(s, f, rows))
}

/// The music files in a folder. The page looks into it by itself, and the button is for files that came since.
fn folder(s: &App, f: &Frame, id: u64) -> El {
    let (Some(it), Some(inside)) = (s.folder(id), s.folders.get(&id)) else { return library(s, f) };
    let head = row().key("title").w_full().h(HIT).center_y().gap(S)
        .child(button(f.t, "back", "Back", &icons::BACK, true).ml(-EDGE).on_press(|s: &mut App| { s.back(); }))
        .children(found::small_name(s, f, &it.title));
    let filled = !inside.songs.is_empty();
    let play = primary(f.t, "play-folder", "Play all", &icons::PLAY).on_press(move |s: &mut App| s.play_folder(id, 0, false));
    let shuffle = button(f.t, "shuffle-folder", "Shuffle", &icons::SHUFFLE, false).on_press(move |s: &mut App| s.play_folder(id, 0, true));
    let when = |ready: bool, x: El| if ready { x } else { x.opacity(0.3).inert() };
    let refresh = button(f.t, "refresh", "Refresh", &icons::REFRESH, false).on_press(move |s: &mut App| s.look_into(id, true));
    let (label, i) = if s.sure { ("Press again to remove", &icons::CHECK) } else { ("Remove from library", &icons::FOLDER_REMOVE) };
    let remove = button(f.t, "remove-folder", label, i, s.sure).on_press(move |s: &mut App, tx: &mut Tx| {
        if !s.sure { s.remove_pressed() }
        else if tx.press_clicks() < 2 {
            s.notice = None;
            s.forget_folder(id);
        }
    });
    let buttons = row().key("actions").w_full().h(HIT).gap(S).center_y()
        .child(when(filled, play)).child(when(filled, shuffle)).child(when(!inside.asked, refresh)).child(el().grow(1.0)).child(remove);
    let title = text(it.title.clone()).key("name").font(found::hero_font(f)).color(f.t.text).wrap().max_lines(2);
    let facts = found::facts(f, "", inside.songs.len(), Some(&inside.songs));
    let hero = found::hero(f, plain_cover(f.t, &icons::FOLDER, found::hero_size(f)), title, "", facts, buttons);
    let around = |inside: El| col().w_full().grow(1.0).min_h(0.0).clip_y().child(hero.clone()).child(inside);
    let body = if inside.lost { around(retry(f, &icons::FOLDER, local::CANT_OPEN, |s| if let Page::Folder(id) = s.page { s.look_into(id, false) })) }
        else if filled { found::remembered(s, f, songs(f, "folder", List::Folder(id), inside.songs.len(), Some(hero), None)) }
        else if inside.busy { around(skeleton(f)) }
        else { around(blank(f.t, &icons::DISC, "No music here", "Songs you put in this folder show up here.", None)) };
    page(f, Some(head), body)
}

fn offline(s: &App, f: &Frame) -> El {
    let count = s.library.kept.len();
    let mut head = row().key("title").w_full().h(HIT).center_y().gap(S)
        .child(button(f.t, "back", "Back", &icons::BACK, true).ml(-EDGE).on_press(|s: &mut App| s.go(Page::Library)))
        .child(text("Offline").font(TITLE).color(f.t.text).grow(1.0));
    if count > 0 {
        head = head.child(button(f.t, "shuffle-offline", "Shuffle", &icons::SHUFFLE, false).on_press(|s: &mut App| s.change(Change::Shuffle(Source::Offline))))
            .child(primary(f.t, "play-offline", "Play all", &icons::PLAY)
            .on_press(|s: &mut App| s.change(Change::PlayList(Source::Offline, 0))));
    }
    let body = if count == 0 { blank(f.t, &icons::DOWNLOAD, "Nothing offline", "Songs you keep offline play without internet.", Some(find_songs(f))) } else { songs(f, "kept", List::Offline, count, None, None) };
    page(f, Some(head), body)
}

fn history(s: &App, f: &Frame) -> El {
    let head = field(f.t, "history", "Search history", &icons::SEARCH, &s.history_query, |s| &mut s.history_query, |_, _| {},
        |s| s.history_query = rune::TextEdit::new(""));
    let body = if !s.history.is_empty() { songs(f, "plays", List::History, s.history.len(), None, None) }
        else if s.history_query.text.trim().is_empty() { blank(f.t, &icons::HISTORY, "Nothing played yet", "Songs you play show up here.", Some(find_songs(f))) }
        else { blank(f.t, &icons::SEARCH, "No matches", OTHER_WORDS, None) };
    page(f, Some(head), body)
}

/// How long ago, in the shortest form.
fn ago(at_ms: u64) -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    match now.saturating_sub(at_ms) / 1000 {
        0..60 => "now".into(),
        secs @ 60..3600 => format!("{}m", secs / 60),
        secs @ 3600..86400 => format!("{}h", secs / 3600),
        secs => format!("{}d", secs / 86400),
    }
}

pub fn play_icon(s: &App) -> (&'static str, &'static Icon) {
    if s.playback.has_failed() && !s.waiting { ("Try again", &icons::RETRY) }
    else if s.is_on() { ("Pause", &icons::PAUSE) }
    else { ("Play", &icons::PLAY) }
}

/// How bright the play button is. Dimmed until there is sound, so a slow start doesn't look like silence.
pub fn play_light(s: &App) -> f32 { if s.playback.is_loading() || s.waiting { 0.5 } else { 1.0 } }

fn transport(s: &App, f: &Frame, prefix: &str) -> El {
    let (label, i) = play_icon(s);
    let k = |name: &str| format!("{prefix}-{name}");
    let r_icon = if s.library.repeat == Repeat::One { &icons::REPEAT_ONE } else { &icons::REPEAT };
    row().center_y().gap(S)
        .child(toggle(f.t, &k("repeat"), "Repeat", r_icon, s.library.repeat != Repeat::Off)
            .on_press(|s: &mut App| s.change(Change::Repeat(s.library.repeat.next()))))
        .child(button(f.t, &k("prev"), "Previous", &icons::PREV, true).on_press(|s: &mut App| s.previous()))
        .child(primary(f.t, &k("play"), label, i).opacity(play_light(s)).on_press(|s: &mut App| s.toggle()))
        .child(button(f.t, &k("next"), "Next", &icons::NEXT, true).on_press(|s: &mut App| s.change(Change::Next)))
        .child(toggle(f.t, &k("lyrics"), "Lyrics", &icons::LYRICS, s.shows_lyrics()).on_press(|s: &mut App| {
            if s.open { s.show(Side::Lyrics) } else { (s.open, s.side) = (true, Side::Lyrics) }
        }))
}

/// Has its dot whenever the music doesn't play as it was made.
fn tune_button(s: &App, f: &Frame, key: &str) -> El {
    let on = s.library.tune != Tune::default();
    let button = button(f.t, key, "Pitch and speed", &icons::TUNE, on || s.open && s.side == Side::Tune);
    if on { button.child(dot(f.t)) } else { button }
}

/// Where the song is, or where it would jump to while the line is being dragged.
pub fn position(s: &App) -> f64 {
    s.drag.unwrap_or_else(|| s.playback.time())
}

/// A draggable line. Fills whatever width it is given.
pub fn scrubber(s: &App, t: Theme, key: &str) -> El {
    let (now, all) = (position(s), s.playback.duration());
    let part = if all > 0.0 { (now / all).clamp(0.0, 1.0) as f32 } else { 0.0 };
    el().key(key.to_owned()).role("slider").label("Position").range_value(now, 0.0, all.max(1.0))
        .w_full().h(L).center_y()
        .on_drag(|s: &mut App, d: &mut Drag, tx: &mut Tx| {
            let to = f64::from((d.x / d.w.max(1.0)).clamp(0.0, 1.0)) * s.playback.duration();
            // Gone when another song began under the finger. The place means nothing in that one.
            if d.phase != Phase::Down && s.drag.is_none() { return }
            s.drag = (d.phase != Phase::Up).then_some(to);
            if d.phase == Phase::Up && !d.cancelled() { s.seek(to) }
            tx.instant();
        })
        .child(track(t).child(el().h(LINE).w_frac(part).radius(LINE / 2.0).fill(t.text)))
}

fn bar_wide(s: &App, f: &Frame) -> El {
    let Some(song) = s.song() else { return el() };
    let art = s.art(song, COVER, f.scale);
    let left = row().key("bar-song").w((f.width * 0.26).min(280.0)).gap(M).center_y()
        .role("button").label("Now playing")
        .child(cover(f.t, art.as_ref(), COVER)).child(names(f.t, &song.title, &song.artist))
        .on_press(|s: &mut App| s.open = !s.open);
    let clock = |secs: f64| text(time(secs as u64)).font(SMALL).color(f.t.dim);
    let middle = row().grow(1.0).min_w(0.0).gap(M).center_y()
        .child(clock(position(s))).child(scrubber(s, f.t, "bar-seek").shrink().min_w(0.0)).child(clock(s.playback.duration().ceil()));
    row().key("bar").w_full().h(BAR).px(L).gap(XL).center_y().border_sides([1.0, 0.0, 0.0, 0.0], f.t.line)
        .child(left).child(transport(s, f, "bar")).child(middle.child(tune_button(s, f, "bar-tune").mr(-EDGE).on_press(|s: &mut App| {
            s.side = Side::Tune;
            s.open = true;
        })))
}

fn bar_small(s: &App, f: &Frame) -> El {
    let Some(song) = s.song() else { return el() };
    let art = s.art(song, COVER, f.scale);
    let (label, i) = play_icon(s);
    el().w_full().px(S).child(
        row().key("bar").w_full().h(ROW).pl(S).pr(S).gap(M).center_y().radius(RADIUS).fill(f.t.raised)
            .role("button").label("Now playing")
            .child(cover(f.t, art.as_ref(), COVER)).child(names(f.t, &song.title, &song.artist))
            .children((s.library.tune != Tune::default()).then(|| icon(&icons::TUNE, M).color(f.t.dim)))
            .child(button(f.t, "bar-play", label, i, !s.playback.is_loading()).on_press(|s: &mut App| s.toggle()))
            .on_press(|s: &mut App| s.open = true),
    )
}

/// Lower than any window on a Mac.
const LOW: f32 = 560.0;
/// Where a phone has room to spare around the sliders.
const TALL: f32 = 800.0;

fn now_playing(s: &App, f: &Frame) -> El {
    let Some(song) = s.song() else { return el() };
    let side = if f.wide { XL } else { L };
    let head = row().w_full().justify_between().px(side - EDGE)
        .child(button(f.t, "close", "Close", &icons::DOWN, true).on_press(|s: &mut App| s.open = false))
        .child(row().gap(S)
            .child(toggle(f.t, "queue", "Queue", &icons::QUEUE, s.side == Side::Queue).on_press(|s: &mut App| s.show(Side::Queue)))
            .child(tune_button(s, f, "tune").on_press(|s: &mut App| s.show(Side::Tune)))
            // A file of the user's own is on this device already.
            .children((!local::is_local(&song.id)).then(|| {
                let (song, on) = (song.clone(), s.is_kept(&song.id));
                keep_toggle(s, f, "keep", std::slice::from_ref(&song), on).on_press(move |s: &mut App| s.keep(vec![song.clone()]))
            }))
            .children((!local::is_local(&song.id)).then(|| add_button(f, "add", song))));
    let art = |size: f32| cover(f.t, s.art(song, CARD, f.scale).as_ref(), size);
    let clock = |secs: f64| text(time(secs as u64)).font(SMALL).color(f.t.dim);
    // Across from the artist. The page with the sliders shows the same already.
    let changed = tune::summary(s, f.t).filter(|_| s.side != Side::Tune);
    let controls = col().w_full().max_w(CARD).gap(M)
        .child(names_and(f.t, &song.title, &song.artist, changed).grow(0.0).w_full())
        .child(col().w_full()
            .child(scrubber(s, f.t, "seek"))
            .child(row().w_full().justify_between().child(clock(position(s))).child(clock(s.playback.duration().ceil()))))
        .child(transport(s, f, "now").w_full().justify_between());
    // What the header, controls and gaps leave for the cover.
    let free = (f.height - f.safe[0] - f.safe[2] - 320.0).clamp(120.0, CARD);
    // Beside the cover the panel is short, so it starts level with it. A phone on its side is too low for that.
    let level = f.wide && s.side == Side::Tune && f.height >= LOW;
    // Beside the cover a view starts at the column's edge. On a phone it lines up with the controls below.
    let edge = if f.wide { 0.0 } else { side };
    // Each view has its own key, so one fades into the other. Everything around it keeps its place in the tree in every
    // view: what gets another place is new to Rune, which then fades out the old one and fades in the new one.
    let view = |key: &str, inside: El| col().key(key.to_owned()).w_full().grow(1.0).min_h(0.0).child(inside);
    let view = match s.side {
        Side::Cover if f.wide => None,
        Side::Cover => Some(view("cover-view", art(free.min(f.width - side * 2.0))).center()),
        Side::Lyrics => Some(view("lyrics-view", lyrics(s, f)).px(edge)),
        Side::Tune if level => Some(view("tune-view", tune::panel(s, f.t)).items_center()),
        Side::Tune => Some(view("tune-view", tune::page(s, f.t, f.height >= TALL)).px(edge)),
        Side::Queue => {
            let mut list = songs(f, "queue-list", List::Queue, s.library.queue.len() + usize::from(s.library.rest.is_some()), None, None);
            // In line with the titles above it.
            if s.library.queue.len() == 1 { list = list.child(text(ADD_HERE).font(SMALL).color(f.t.dim).wrap().pt(S).pl(S + COVER + M)) }
            Some(view("queue-view", list).px(if f.wide { 0.0 } else { side - S }))
        }
    };
    let body = col().key("body").w_full().grow(1.0).min_h(0.0).items_center();
    let body = if f.wide {
        // Wide windows have room for both. The pair stays centred, and as wide with every view, so the cover stays put.
        // Never narrower than the five buttons under the cover.
        let card = if view.is_none() { CARD } else { ((f.width - side * 2.0 - XL * 2.0) * 0.4).clamp(HIT * 5.0 + S * 4.0, CARD) };
        let left = col().key("left").w(card).gap(L).child(art(card.min(free))).child(controls);
        // In a low window the cover is narrower than the controls.
        let left = if view.is_none() { left.items_center() } else { left };
        let pair = row().key("pair").w_full().max_w(CARD + XL * 2.0 + COLUMN + side * 2.0).px(side).gap(XL * 2.0).justify_center();
        let pair = if level { pair.items_start() } else { pair.grow(1.0).min_h(0.0).center_y() };
        body.justify_center().child(pair.child(left).children(view.map(|view| {
            let right = col().key("right").grow(1.0).min_w(0.0).child(view);
            if level { right } else { right.h_full() }
        })))
    } else {
        body.gap(L).child(col().key("middle").w_full().grow(1.0).min_h(0.0).children(view))
            .children((!f.keyboard).then(|| col().key("controls").w_full().px(side).items_center().child(controls)))
    };
    col().key("now").absolute(0.0, 0.0).w_full().h_full().fill(f.t.bg).items_center().gap(L)
        .pt(f.safe[0] + S).pr(f.safe[1]).pb(f.safe[2] + L).pl(f.safe[3])
        .children(handle(f)).child(head).child(body)
}

fn lyrics(s: &App, f: &Frame) -> El {
    let lines = match s.lyrics() {
        Some(Ok(l)) if !l.lines.is_empty() => l,
        None => return col().w_full().grow(1.0).min_h(0.0).clip_y().pt(S).gap(L + S)
            .children((0..8).map(|i| bar(f, 160.0 + (i * 53 % 120) as f32))),
        Some(Err(t)) => return retry(f, &icons::LYRICS, &t.why, |s| s.words.retry()),
        Some(Ok(_)) => return blank(f.t, &icons::LYRICS, "No lyrics for this song", "", None),
    };
    let now = s.line();
    // Its own key per song, or the next one's open where this one's were scrolled to.
    scroll(&format!("lyrics-{}", s.song().map_or("", |x| &x.id))).gap(M).children(lines.lines.iter().enumerate().map(|(i, (ms, words))| {
            let at = *ms as f64 / 1000.0;
            let line = text(words.clone()).key(format!("line-{i}")).font(TITLE).wrap().w_full()
                .color(if !lines.synced || now == Some(i) { f.t.text } else { f.t.faint });
            if lines.synced { line.on_press(move |s: &mut App| s.seek(at)) } else { line }
        }))
}

/// Tap an album to put the song in or take it out. The last row makes a new one.
fn add_to(s: &App, f: &Frame, song: &Song) -> El {
    let (g, chosen) = (*f, song.clone());
    let row_of = move |s: &App, i: usize| s.library.albums.get(i).map_or_else(el, |a| {
        let (f, song) = (&g, &chosen);
        let (id, has) = (a.id, a.songs.iter().any(|x| x.id == song.id));
        let (song, art) = (song.clone(), s.album_art(a, COVER, f.scale));
        row().key(format!("pick-{id}")).role("button").label(album_label(a)).focusable(true)
            .w_full().h(ROW).px(S).gap(M).center_y().radius(RADIUS).hover_fill(f.t.raised)
            .child(cover(f.t, art.as_ref(), COVER)).child(names(f.t, &a.title, &a.by))
            .child(el().size(HIT, HIT).center().child(if has { icon(&icons::CHECK, ICON).color(f.t.text) } else { el() }))
            .on_press(move |s: &mut App| s.change(
                if has { Change::RemoveSong(id, song.id.clone()) } else { Change::AddSong(id, song.clone()) },
            ))
    });
    // Only those near the screen, as in the grid.
    let rows = col().key("picks").w_full().growth(GrowthSpec::default())
        .virtual_rows(s.library.albums.len(), ROW, |s: &App, i| s.library.albums.get(i).map_or_else(String::new, |a| format!("pick-{}", a.id)).into(), row_of)
        .virtual_overscan(1.0, 0.5);
    let queue = {
        let song = song.clone();
        row().key("pick-queue").role("button").label("Add to queue").focusable(true)
            .w_full().h(ROW).px(S).gap(M).center_y().radius(RADIUS).hover_fill(f.t.raised)
            .child(framed(f.t, &icons::QUEUE))
            .child(names(f.t, "Queue", ""))
            .on_press(move |s: &mut App| {
                s.enqueue(song.clone());
                s.sheet = Sheet::None;
            })
    };
    let offline = {
        let (song, kept) = (song.clone(), s.is_kept(&song.id));
        row().key("pick-offline").role("button").label("Offline").focusable(true)
            .w_full().h(ROW).px(S).gap(M).center_y().radius(RADIUS).hover_fill(f.t.raised)
            .child(framed(f.t, &icons::DOWNLOAD))
            .child(names(f.t, "Offline", ""))
            .child(el().size(HIT, HIT).center().child(if kept { icon(&icons::CHECK, ICON).color(f.t.text) } else { el() }))
            .on_press(move |s: &mut App| s.keep(vec![song.clone()]))
    };
    let new = {
        let song = song.clone();
        row().key("pick-new").role("button").label("New album").focusable(true)
            .w_full().h(ROW).px(S).gap(M).center_y().radius(RADIUS).hover_fill(f.t.raised)
            .child(framed(f.t, &icons::PLUS))
            .child(names(f.t, "New album", ""))
            .on_press(move |s: &mut App, tx: &mut Tx| {
                // The second half of a double press would make another album, or take the song out again.
                if tx.press_clicks() > 1 { return }
                let title = if song.album.is_empty() { &song.title } else { &song.album };
                if let Some(id) = create_album(s, title.clone()) { s.change(Change::AddSong(id, song.clone())) }
                s.sheet = Sheet::None;
            })
    };
    let card = col().key("sheet").w((f.width - M * 2.0).min(400.0)).max_h(f.height * 0.6).padding(S).radius(RADIUS)
        .fill(f.t.bg).border(1.0, f.t.line).scroll(ScrollSpec::default())
        .child(heading(f.t, "Add to")).child(queue).child(offline).child(rows).child(new)
        .modal(true, |s: &mut App| s.sheet = Sheet::None);
    // Only as tall as a title bar, because a press anywhere else beside the card closes it.
    let handle = handle(f).map(|x| x.h(TITLEBAR).modal_exempt(true));
    el().key("scrim").absolute(0.0, 0.0).w_full().h_full().fill(rune::Color::srgba(0x00000099)).center()
        .pb(f.safe[2]).children(handle).child(card)
}

#[cfg(all(test, feature = "dev"))]
mod album_tests;

#[cfg(all(test, feature = "dev"))]
mod tests {
    use super::*;
    use crate::tests::Alone;
    use rune::{ElementInfo, Env, Runtime, TitlebarAction};

    /// A phone, and a window with room for two columns.
    const SIZES: [(f32, f32); 2] = [(412.0, 892.0), (1080.0, 760.0)];

    /// An app with three songs in the queue and the lyrics of the first.
    fn queued(size: (f32, f32)) -> (App, Alone) {
        let (mut app, one) = crate::tests::app(size);
        let mut songs = crate::core::read_songs(include_str!("../fixtures/songs.json"));
        songs.truncate(3);
        for song in &mut songs { song.art.clear() }
        app.results[0].found = Load::Ready(crate::core::Found { songs: songs.clone(), ..Default::default() });
        app.asked = "nujabes".into();
        app.library = crate::core::Library { queue: songs, at: Some(0), ..Default::default() };
        app.words.source = |_| Ok(crate::core::Lyrics { synced: true, lines: (0..30).map(|i| (i * 4000, format!("Line {i}"))).collect() });
        (app.open, app.side) = (true, Side::Lyrics);
        assert!(crate::tests::read(&mut app).is_some_and(|x| x.is_ok()));
        (app.open, app.side) = (false, Side::Cover);
        (app, one)
    }

    fn started(app: App, size: (f32, f32)) -> Runtime<App> {
        let mut rt = Runtime::new(app, root, size, Env::new(true, 2.0));
        for _ in 0..90 { rt.frame(1.0 / 60.0); }
        rt
    }

    fn press(rt: &mut Runtime<App>, key: &str) {
        let all = rt.elements();
        let [x, y, w, h] = all.iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting && !e.inert).unwrap_or_else(|| panic!("no {key}")).rect;
        rt.pointer_move(x + w / 2.0, y + h / 2.0);
        rt.pointer_down(x + w / 2.0, y + h / 2.0);
        rt.pointer_up(x + w / 2.0, y + h / 2.0);
    }

    /// Presses `key` and says what happens to `parts` in the frames after: which fade, come twice or go, and which move.
    fn disturbed(rt: &mut Runtime<App>, key: &str, parts: &[&str]) -> (Vec<String>, Vec<String>) {
        // A text may end somewhere else once something appears beside it, so only where it begins counts.
        let find = |all: &[ElementInfo], part: &str| all.iter().filter_map(|e| match (&e.key, &e.text) {
            (Some(key), _) if key == part => Some((e.opacity, e.rect)),
            (None, Some(text)) if text == part && !e.path.contains("/rows/") => Some((e.opacity, [e.rect[0], e.rect[1], 0.0, 0.0])),
            _ => None,
        }).collect::<Vec<_>>();
        let all = rt.elements();
        let before: Vec<_> = parts.iter().map(|part| find(&all, part)).collect();
        for (part, found) in parts.iter().zip(&before) { assert!(!found.is_empty(), "no {part} before {key}") }
        press(rt, key);
        let (mut faded, mut moved) = (vec![], vec![]);
        for _ in 0..60 {
            rt.frame(1.0 / 60.0);
            let all = rt.elements();
            for (part, was) in parts.iter().zip(&before) {
                let now = find(&all, part);
                let shows = |x: &[(f32, [f32; 4])]| x.iter().map(|e| e.0).collect::<Vec<_>>();
                if shows(&now) != shows(was) { faded.push(part.to_string()) }
                else if now != *was { moved.push(part.to_string()) }
            }
        }
        for list in [&mut faded, &mut moved] { list.sort(); list.dedup() }
        (faded, moved)
    }

    #[test]
    fn only_the_middle_of_the_player_changes_with_its_view() {
        for size in SIZES {
            for changed in [false, true] {
                let (mut app, _one) = queued(size);
                if changed { app.library.tune = Tune { semitones: 3, percent: 100 } }
                app.open = true;
                let (title, artist) = (app.library.queue[0].title.clone(), app.library.queue[0].artist.clone());
                let parts = ["close", "queue", "tune", "keep", "add", &*title, &*artist, "seek", "0:00", "now-repeat", "now-prev", "now-play", "now-next", "now-lyrics"];
                let mut rt = started(app, size);
                // Every view to every other one, and back to the cover.
                for key in ["now-lyrics", "now-lyrics", "queue", "queue", "tune", "tune", "now-lyrics", "queue", "now-lyrics", "tune", "queue", "tune", "now-lyrics", "now-lyrics"] {
                    let was = rt.state.side;
                    let (faded, moved) = disturbed(&mut rt, key, &parts);
                    assert!(faded.is_empty(), "{size:?}, {key}: {faded:?} fade");
                    // A wide window makes room beside the cover, so there the cover and its controls slide over.
                    let slides = size.0 >= WIDE && (was == Side::Cover || rt.state.side == Side::Cover);
                    assert!(slides || moved.is_empty(), "{size:?}, {key}: {moved:?} move");
                }
            }
        }
    }

    /// What two pages share stays as it is. What only looks alike to Rune must not turn into one another on the way.
    #[test]
    fn a_tab_changes_the_page_and_nothing_slides() {
        for size in SIZES {
            for empty in [false, true] {
                let (mut app, _one) = queued(size);
                if empty { (app.library, app.results, app.asked) = Default::default() }
                let mut rt = started(app, size);
                for key in ["nav-library", "nav-history", "nav-search", "nav-history", "nav-library", "nav-search"] {
                    let look = |rt: &Runtime<App>| -> std::collections::HashMap<_, _> {
                        rt.elements().into_iter().filter(|e| !e.exiting).map(|e| (e.path, (e.opacity, e.rect))).collect()
                    };
                    let before = look(&rt);
                    press(&mut rt, key);
                    for _ in 0..60 {
                        rt.frame(1.0 / 60.0);
                        for (path, now) in look(&rt) {
                            assert!(before.get(&path).is_none_or(|was| *was == now), "{size:?}, {key}: {path} was {:?}, is {now:?}", before[&path]);
                        }
                    }
                }
            }
        }
    }

    /// Windows puts its three buttons over the top right corner of the page.
    #[test]
    fn nothing_is_under_the_buttons_of_windows() {
        let mut buttons = rune::ChromeInsets::default();
        (buttons.trailing, buttons.height) = (138.0, TITLEBAR);
        for size in [(1080.0, 760.0), (800.0, 600.0), (360.0, 560.0)] {
            for (name, scene) in crate::scenes::ALL {
                let (mut app, _one) = crate::tests::app(size);
                scene(&mut app);
                let mut rt = Runtime::new(app, root, size, Env::new(true, 1.0));
                rt.set_chrome_insets(buttons);
                for _ in 0..60 { rt.frame(1.0 / 60.0); }
                for e in rt.elements().iter().filter(|e| matches!(&*e.role, "button" | "tab" | "textbox" | "slider")) {
                    let [x, y, w, _] = e.rect;
                    assert!(x + w <= size.0 - buttons.trailing || y >= buttons.height, "{name} at {size:?}: {} at {:?}", e.path, e.rect);
                }
            }
        }
    }

    /// Presses a grid of points at the top of every scene, as the window of a Mac shows it.
    #[test]
    fn only_the_empty_top_of_a_window_moves_it() {
        for size in [(1080.0, 760.0), (360.0, 560.0)] {
            for (name, scene) in crate::scenes::ALL {
                let (mut app, _one) = crate::tests::app(size);
                scene(&mut app);
                if *name != "lyrics-busy" { crate::tests::read(&mut app); }
                let layer = if app.sheet != Sheet::None { "scrim/" } else if app.open { "now/" } else { "" };
                let height = if app.sheet != Sheet::None { TITLEBAR } else { S * 4.0 + L + HIT };
                let mut rt = Runtime::new(app, root, size, Env::new(true, 2.0));
                rt.set_titlebar_inset(78.0);
                for _ in 0..90 { rt.frame(1.0 / 60.0); }
                let all = rt.elements();
                let mut controls = vec![];
                for e in all.iter().filter(|e| e.path.contains(layer) && matches!(&*e.role, "button" | "tab" | "textbox" | "slider")) {
                    controls.push(e.rect);
                    // The box drawn around a text field belongs to it.
                    if e.path.ends_with("/search") || e.path.ends_with("/history") {
                        let around = e.path.rsplit_once('/').unwrap().0;
                        controls.push(all.iter().find(|x| x.path == around).unwrap().rect);
                    }
                }
                assert!(!controls.is_empty(), "{name}: no controls found");
                for y in (2..height as usize + 40).step_by(8).map(|y| y as f32) {
                    for x in (6..size.0 as usize - 6).step_by(18).map(|x| x as f32) {
                        let on = |r: &[f32; 4]| x >= r[0] && x < r[0] + r[2] && y >= r[1] && y < r[1] + r[3];
                        let empty = y < height && !controls.iter().any(on);
                        rt.pointer_move(x, y);
                        rt.pointer_down(x, y);
                        // Linux waits for the pointer to move first, a Mac doesn't.
                        rt.pointer_move(x + 10.0, y);
                        let moves = rt.take_titlebar_action() == Some(TitlebarAction::Drag);
                        assert_eq!(moves, empty, "{name} at {size:?}: a press at {x}, {y}");
                        rt.cancel_pointer();
                    }
                }
                // In full screen, and on a phone, there is no window to move.
                rt.set_titlebar_inset(0.0);
                rt.frame(1.0 / 60.0);
                rt.pointer_down(300.0, 4.0);
                rt.pointer_move(310.0, 4.0);
                assert_eq!(rt.take_titlebar_action(), None, "{name}: moves without a title bar");
            }
        }
    }
}
