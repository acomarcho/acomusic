//! What comes from YouTube: the results of a search, and the pages of playlists, albums and artists.

use super::*;
use crate::core::{Kind, Leads, Link, Opened, Shelf};
use crate::found::{FEW, Results, TABS, Visit, is_part};

/// Two lines of words under a picture.
pub(super) const WORDS: f32 = HIT + M;

/// What the second line under a picture says: among a mix which kind it is, or who made it, or on that one's own page
/// only when.
#[derive(Clone, Copy, PartialEq)]
enum Under { Kind, Maker, Year, Nothing }

/// The kinds of results to choose from. Only once there is a search they are about.
pub(super) fn tabs(s: &App, f: &Frame) -> El {
    row().key("tabs").role("tablist").label("Kinds of results").w_full().h(HIT).px(S).mt(-S).mb(S).scroll_x().children(TABS.map(|(kind, label)| {
        let on = s.tab == kind;
        let pill = row().h(L + S).px(if f.wide { M - S / 2.0 } else { S + 2.0 }).center_y().radius(RADIUS).group_fill(f.t.raised);
        let pill = if on { pill.fill(f.t.hover) } else { pill };
        row().key(format!("tab-{label}")).role("tab").label(label).focus_selected(on).focusable(true).h(HIT).center_y().hover_group()
            .child(pill.child(text(label).font(BODY).color(if on { f.t.text } else { f.t.dim })))
            .on_press(move |s: &mut App| s.show_tab(kind))
    }))
}

/// The results of the tab in view.
pub(super) fn results(s: &App, f: &Frame) -> El {
    let Results { found, more: rest } = s.results(s.tab);
    let what = TABS.iter().find(|(kind, _)| *kind == s.tab).map_or("", |(_, label)| label).to_lowercase();
    let tiles = matches!(s.tab, Kind::Albums | Kind::Artists | Kind::Playlists);
    let body = match found {
        Load::Idle | Load::Busy if tiles => waiting_tiles(f, s.tab == Kind::Artists),
        Load::Idle | Load::Busy => col().w_full().grow(1.0).min_h(0.0).clip_y().children(best(s, f)).child(skeleton(f)),
        Load::Failed(why) => retry(f, &icons::SEARCH, why, |s| s.find(s.tab)),
        Load::Ready(found) if tiles && !found.links.is_empty() => {
            let more = found.next.is_some().then(|| more(f, rest, |s| s.find_more()));
            let tiles = link_grid(f, found.links.len(), Under::Maker, |s, i| match &s.results(s.tab).found { Load::Ready(x) => x.links.get(i), _ => None });
            remembered(s, f, scroll("results").pt(S).child(tiles.on_visible_rows(|s: &mut App, seen| s.saw_results(seen.end))).children(more))
        }
        Load::Ready(found) if !found.songs.is_empty() =>
            remembered(s, f, songs(f, "results", List::Results, found.songs.len() + usize::from(found.next.is_some()), best(s, f), None)),
        // The best matches may still be something.
        Load::Ready(_) => match best(s, f) {
            Some(best) => scroll("results").child(best),
            None => blank(f.t, &icons::SEARCH, &format!("No {} found", if what == "all" { "songs" } else { &what }), OTHER_WORDS, None),
        },
    };
    // Its own key per search, or a quick answer opens where the last list was scrolled to.
    col().key(format!("found-{}-{what}", s.search_id)).w_full().grow(1.0).min_h(0.0).child(body)
}

/// The best matches besides songs, above the songs.
fn best(s: &App, f: &Frame) -> Option<El> {
    if s.tab != Kind::Songs { return None }
    let strip = match &s.results(Kind::Top).found {
        Load::Ready(found) if !found.links.is_empty() => strip(s, f, "best", &found.links, Under::Kind),
        Load::Busy => row().w_full().gap(M).px(S).clip_x().children((0..6).map(|i| waiting_tile(f, small(f), i == 0))),
        _ => return None,
    };
    Some(col().key("best-room").w_full().pt(S).pb(M).child(strip))
}

/// The side of a picture in a strip.
fn small(f: &Frame) -> f32 { if f.wide { 144.0 } else { 120.0 } }

/// Pictures side by side, to scroll sideways.
fn strip(s: &App, f: &Frame, key: &str, links: &[Link], under: Under) -> El {
    row().key(key.to_owned()).w_full().px(S).gap(M).scroll_x().scroll_edge_fade(L).children(links.iter().map(|link| tile(s, f, link, small(f), under)))
}

/// As many as the library has in a row.
fn link_grid(f: &Frame, count: usize, under: Under, link: impl Fn(&App, usize) -> Option<&Link> + Copy + 'static) -> El {
    let (f, size) = (*f, tile_size(f));
    col().key("tiles").w_full().px(S).gap(M).virtual_grid(count, (size, size + WORDS),
        move |s: &App, i| link(s, i).map_or_else(String::new, |x| format!("link-{}", x.id)).into(),
        move |s: &App, i| link(s, i).map_or_else(el, |x| tile(s, &f, x, size, under))).virtual_overscan(1.0, 0.5)
}

/// One in the library, among the albums.
pub(super) fn link_tile(s: &App, f: &Frame, link: &Link, size: f32) -> El { tile(s, f, link, size, Under::Nothing) }

/// A playlist, an album or an artist.
fn tile(s: &App, f: &Frame, link: &Link, size: f32, under: Under) -> El {
    let kind = match link.leads() { Leads::Artist => "Artist", Leads::Album => "Album", _ => "Playlist" };
    let under = match under {
        Under::Kind => line(&[kind, &link.by]),
        Under::Maker => line(&[&link.by, &link.info]),
        Under::Year => link.info.clone(),
        Under::Nothing => String::new(),
    };
    let opens = link.clone();
    col().key(format!("link-{}", link.id)).role("button").label(format!("{}, {kind}", link.title)).focusable(true).w(size).gap(S)
        .child(portrait(s, f, link, size).press_scale(0.98))
        .child(names(f.t, &link.title, &under).grow(0.0).w(size))
        .on_press(move |s: &mut App| s.open_link(opens.clone()))
}

/// Its picture. That of an artist is round.
pub(super) fn portrait(s: &App, f: &Frame, link: &Link, size: f32) -> El {
    let art = s.picture(&link.art, None, size, f.scale);
    match link.leads() {
        Leads::Artist => framed_art(f.t, art.as_ref(), size, size / 2.0, &icons::ARTIST),
        Leads::Album => cover(f.t, art.as_ref(), size),
        _ => framed_art(f.t, art.as_ref(), size, RADIUS, &icons::QUEUE),
    }
}

/// What there is to say, with dots between.
fn line(parts: &[&str]) -> String { parts.iter().filter(|x| !x.is_empty()).copied().collect::<Vec<_>>().join(" · ") }

fn waiting_tile(f: &Frame, size: f32, round: bool) -> El {
    let picture = el().size(size, size).radius(if round { size / 2.0 } else { RADIUS }).fill(f.t.raised);
    col().w(size).h(size + WORDS - M).gap(S + 2.0).child(picture).child(bar(f, size * 0.7)).child(bar(f, size * 0.4))
}

fn waiting_tiles(f: &Frame, round: bool) -> El {
    let (size, columns) = (tile_size(f), if f.wide { 4 } else { 2 });
    col().w_full().grow(1.0).min_h(0.0).clip_y().px(S).pt(S).gap(M)
        .children((0..4).map(|_| row().gap(M).children((0..columns).map(|_| waiting_tile(f, size, round)))))
}

/// Tells the app how far this page is scrolled, so that the way back leads to the same place, and whether its name is
/// out of sight.
pub(super) fn remembered(s: &App, f: &Frame, page: El) -> El {
    let (place, name) = (s.place(), hero_size(f) * 0.6);
    page.on_scroll_offset_state(move |s: &mut App, at, tx: &mut Tx| {
        let past = at.offset[1] > name;
        s.scrolled.insert(place.clone(), at.offset[1]);
        // A page on its way out still tells.
        if s.place() == place && s.past != past { s.past = past } else { tx.live_only() }
    })
}

/// The name of the page next to the way back, once the big one is out of sight.
pub(super) fn small_name(s: &App, f: &Frame, name: &str) -> Option<El> {
    s.past.then(|| text(name.to_owned()).key("small-name").font(BODY).color(f.t.text).truncate().grow(1.0).min_w(0.0))
}

/// The top of a list: its picture, its name, and what can be done with it. It scrolls away with the page.
pub(super) fn hero(f: &Frame, art: El, title: El, by: &str, facts: El, buttons: El) -> El {
    let by = (!by.is_empty()).then(|| text(by.to_owned()).font(BODY).color(f.t.dim).truncate());
    let words = col().w_full().min_w(0.0).gap(S / 2.0).child(title).children(by).child(facts);
    let hero = col().key("hero").w_full().px(S).pb(L).gap(M);
    if f.wide {
        hero.child(row().w_full().gap(L).center_y().child(art).child(col().grow(1.0).min_w(0.0).gap(M).child(words).child(buttons)))
    } else {
        hero.child(row().w_full().gap(M).center_y().child(art).child(words.grow(1.0))).child(buttons)
    }
}

/// The side of the picture on top of a list.
pub(super) fn hero_size(f: &Frame) -> f32 { if f.wide { 176.0 } else { 112.0 } }

pub(super) fn hero_font(f: &Frame) -> rune::tok::TextStyle { if f.wide { HERO } else { TITLE } }

/// "2005 · 14 songs · 1 h 3 min". The length only when no song is missing.
pub(super) fn facts(f: &Frame, info: &str, count: usize, songs: Option<&[Song]>) -> El {
    let count = match count { 0 => String::new(), 1 => "1 song".into(), n => format!("{} songs", thousands(n)) };
    let mins = songs.filter(|all| all.iter().all(|x| x.secs > 0)).map_or(0, |all| all.iter().map(|x| x.secs).sum::<u64>().div_ceil(60));
    let length = match (mins / 60, mins % 60) { (0, 0) => String::new(), (0, m) => format!("{m} min"), (h, 0) => format!("{h} h"), (h, m) => format!("{h} h {m} min") };
    text(line(&[info, &count, &length])).font(SMALL).color(f.t.dim).truncate()
}

fn thousands(n: usize) -> String { if n < 1000 { n.to_string() } else { format!("{},{:03}", n / 1000, n % 1000) } }

/// How many of these songs are here, while some of them are still on their way.
pub(super) fn progress(s: &App, f: &Frame, songs: &[Song], total: usize) -> Option<El> {
    let here = songs.iter().filter(|x| s.library.saved.contains(&x.id)).count();
    (here < total).then(|| text(format!("{} of {}", thousands(here), thousands(total))).key("progress").font(digits(SMALL)).color(f.t.dim))
}

/// A page someone opened.
pub(super) fn visit(s: &App, f: &Frame) -> El {
    let Some(v) = s.visit() else { return el() };
    let back = button(f.t, "back", "Back", &icons::BACK, true).ml(-EDGE).on_press(|s: &mut App| { s.back(); });
    let head = row().key("title").w_full().h(HIT).center_y().gap(S).child(back);
    let body = match (v.link.leads(), &v.page) {
        (Leads::Releases, page) => {
            // It is one grid and nothing else, so its name fits next to the button.
            let body = match page {
                Load::Ready(open) => remembered(s, f, scroll("visit").child(link_grid(f, open.shelves.first().map_or(0, |x| x.links.len()), Under::Year, |s, i| s.opened()?.shelves.first()?.links.get(i)))),
                Load::Failed(why) => retry(f, &icons::DISC, why, |s| s.load_visit()),
                _ => waiting_tiles(f, false),
            };
            let name = row().grow(1.0).min_w(0.0).gap(M).items_baseline().child(text(v.link.title.clone()).font(TITLE).color(f.t.text))
                .child(text(v.link.by.clone()).font(BODY).color(f.t.dim).truncate().shrink().min_w(0.0));
            return page_of(v, f, head.child(name), body);
        }
        (_, Load::Failed(why)) => col().w_full().grow(1.0).min_h(0.0).child(top(s, f, v, None)).child(retry(f, &icons::QUEUE, why, |s| s.load_visit())),
        (_, Load::Idle | Load::Busy) => col().w_full().grow(1.0).min_h(0.0).clip_y().child(top(s, f, v, None)).child(skeleton(f)),
        (Leads::Artist, Load::Ready(open)) => remembered(s, f, artist(s, f, v, open)),
        (_, Load::Ready(open)) if open.songs.is_empty() => col().w_full().grow(1.0).min_h(0.0).child(top(s, f, v, Some(open)))
            .child(blank(f.t, &icons::DISC, "No songs in it", "", None)),
        (_, Load::Ready(open)) => {
            let count = open.songs.len() + usize::from(open.next.is_some());
            remembered(s, f, songs(f, "visit", List::Visit, count, Some(top(s, f, v, Some(open))),
                is_record(&open.songs).then(|| if open.by.is_empty() { v.link.by.clone() } else { open.by.clone() })))
        }
    };
    let name = v.link.title.clone();
    page_of(v, f, head.children(small_name(s, f, &name)), body)
}

/// Its own key per visit, so nothing of one page turns into something of the next.
fn page_of(v: &Visit, f: &Frame, head: El, body: El) -> El {
    page(f, Some(head), col().key(format!("visit-{}", v.id)).w_full().grow(1.0).min_h(0.0).child(body))
}

/// Shows all that is known while the rest is on its way.
fn top(s: &App, f: &Frame, v: &Visit, open: Option<&Opened>) -> El {
    let either = |link: &str, page: fn(&Opened) -> &str| open.map(page).filter(|x| !x.is_empty()).unwrap_or(link).to_owned();
    let title = text(either(&v.link.title, |x| &x.title)).key("name").font(hero_font(f)).color(f.t.text).wrap().max_lines(if f.wide { 2 } else { 3 });
    let info = either(&v.link.info, |x| &x.info);
    let facts = match open {
        // The page of an artist has no end, so a number would say little.
        Some(open) if v.link.leads() != Leads::Artist => facts(f, &info, open.total.max(open.songs.len()), open.next.is_none().then_some(&open.songs)),
        _ => facts(f, &info, 0, None),
    };
    // The page may have another picture, but the one from before is there already.
    let art = if v.link.art.is_empty() { open.map_or("", |x| &x.art) } else { &v.link.art };
    let art = portrait(s, f, &Link { art: art.to_owned(), ..v.link.clone() }, hero_size(f));
    hero(f, art, title, &either(&v.link.by, |x| &x.by), facts, buttons(s, f, v, open))
}

fn buttons(s: &App, f: &Frame, v: &Visit, open: Option<&Opened>) -> El {
    let ready = open.is_some_and(|x| !x.songs.is_empty());
    let play = primary(f.t, "play-visit", "Play all", &icons::PLAY).on_press(|s: &mut App| s.play_visit(0, false));
    let shuffle = button(f.t, "shuffle-visit", "Shuffle", &icons::SHUFFLE, false).on_press(|s: &mut App| s.play_visit(0, true));
    let row = row().key("actions").w_full().h(HIT).gap(S).center_y().child(play).child(shuffle);
    let row = if v.link.leads() == Leads::Artist {
        let (on, artist) = (s.has_artist(&v.link.id), v.link.clone());
        row.child(button(f.t, "save", if on { "Remove from library" } else { "Add to library" }, if on { &icons::CHECK } else { &icons::PLUS }, on)
            .on_press(move |s: &mut App| s.change(if on { Change::ForgetArtist(artist.id.clone()) } else { Change::SaveArtist(artist.clone()) })))
    } else {
        let album = s.saved_as();
        let save = match album {
            Some(a) if a.cut => { let id = a.id; fill_button(f, "save", s.filling).on_press(move |s: &mut App| s.fill(id)) }
            Some(_) => button(f.t, "save", "Open in library", &icons::CHECK, true)
                // The second half of a double press on the plus that was here.
                .on_press(|s: &mut App, tx: &mut Tx| if tx.press_clicks() < 2 { s.open_saved() }),
            None => button(f.t, "save", "Add to library", &icons::PLUS, false).on_press(|s: &mut App| s.save_visit(false)),
        };
        let (songs, rest) = match (album, open) {
            (Some(a), _) => (&a.songs[..], (a.rest.is_some() || a.cut) && !a.keep_rest),
            (None, Some(open)) => (&open.songs[..], open.next.is_some()),
            (None, None) => (&[][..], true),
        };
        let on = !rest && !songs.is_empty() && songs.iter().all(|x| s.is_kept(&x.id));
        let (id, cut) = (album.map(|a| a.id), album.is_some_and(|a| a.cut));
        let keep = keep_toggle(s, f, "keep-visit", songs, on).on_press(move |s: &mut App| match id {
            Some(id) if on => s.keep_album(id, false),
            Some(id) if cut => {
                s.keep_album(id, true);
                s.fill(id);
            }
            None if on => if let Some(open) = s.opened() { s.keep(open.songs.clone()) },
            // Without a network only the library opens, so it goes there too.
            _ => s.save_visit(true),
        });
        let total = album.filter(|a| a.rest.is_none()).map_or(open.map_or(0, |x| x.total), |a| a.songs.len()).max(songs.len());
        row.child(save).child(keep).children(if on { progress(s, f, songs, total) } else { None })
    };
    if ready { row } else { row.opacity(0.3).inert() }
}

/// For an album that some songs are missing from.
pub(super) fn fill_button(f: &Frame, key: &str, busy: bool) -> El {
    let button = button(f.t, key, "Get the missing songs", &icons::RETRY, true);
    if busy { button.opacity(0.3).inert() } else { button }
}

fn artist(s: &App, f: &Frame, v: &Visit, open: &Opened) -> El {
    let page = scroll("visit").child(top(s, f, v, Some(open)));
    let page = if open.songs.is_empty() { page } else {
        let all = (open.list.is_some() && open.songs.len() > FEW).then(|| all_button(f, "all-songs").on_press(|s: &mut App| s.open_songs()));
        page.child(shelf_head(f, "Top songs", all))
            .children(open.songs.iter().take(FEW).enumerate().map(|(i, x)| song(s, f, List::Visit, i, x, None).key(format!("top-{i}"))))
    };
    let seen = if f.wide { 4 } else { 2 };
    page.children(open.shelves.iter().enumerate().map(|(i, shelf)| {
        let all = is_part(shelf, seen).then(|| all_button(f, &format!("all-{i}")).on_press(move |s: &mut App| s.open_shelf(i)));
        shelf_of(s, f, i, shelf, all)
    }))
}

fn shelf_of(s: &App, f: &Frame, i: usize, shelf: &Shelf, all: Option<El>) -> El {
    col().key(format!("shelf-{i}")).w_full().pt(M).gap(S).child(shelf_head(f, &shelf.title, all)).child(strip(s, f, &format!("strip-{i}"), &shelf.links, Under::Year))
}

fn shelf_head(f: &Frame, title: &str, all: Option<El>) -> El {
    row().w_full().h(HIT).pl(S).center_y().child(text(title.to_owned()).font(BODY).color(f.t.text).grow(1.0)).children(all)
}

fn all_button(f: &Frame, key: &str) -> El { button(f.t, key, "Show all", &icons::RIGHT, false) }
