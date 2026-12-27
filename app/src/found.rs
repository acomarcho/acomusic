//! What someone finds on YouTube: the results of a search, the pages they open, and the songs of lists that come later.

use crate::{App, Load, Page, core::{self, Album, Change, Found, Kind, Link, Opened, Shelf, Song, Trouble}, player};
use rune::TextEdit;
use std::time::{Duration, Instant};

/// The tabs of a search. The first has every song, under the best matches of any other kind.
pub const TABS: [(Kind, &str); 5] = [(Kind::Songs, "All"), (Kind::Albums, "Albums"), (Kind::Artists, "Artists"), (Kind::Playlists, "Playlists"), (Kind::Videos, "Videos")];

/// One kind of results.
#[derive(Default)]
pub struct Results {
    pub found: Load<Found>,
    /// The page after those. `Ready` when it had nothing new, so going on takes a tap.
    pub more: Load<()>,
}

/// A page of YouTube that someone opened.
pub struct Visit {
    /// Tells it from another visit to the same page.
    pub id: u64,
    pub link: Link,
    pub page: Load<Opened>,
    /// The songs after those on the page.
    pub more: Load<()>,
}

/// Rows left below the ones in view when more are asked for. A page takes about half a second.
const AHEAD: usize = 8;
/// Between two pages of a list, so a long one doesn't look like an attack.
const PAUSE: Duration = Duration::from_millis(500);
/// Songs on the page of an artist. The others are a press away.
pub const FEW: usize = 5;

impl App {
    pub fn results(&self, kind: Kind) -> &Results { &self.results[kind as usize] }

    pub fn search(&mut self) {
        let query = self.query.text.trim().to_owned();
        if query.is_empty() { return }
        self.forget_results();
        self.asked = query;
        self.find(self.tab);
    }

    /// Back to how the page opens.
    pub fn clear_search(&mut self) {
        self.forget_results();
        self.query = TextEdit::new("");
    }

    /// An answer still on its way is dropped.
    fn forget_results(&mut self) {
        self.search_id += 1;
        self.results = Default::default();
        self.asked.clear();
        self.scrolled.retain(|place, _| !place.starts_with("search"));
    }

    /// Shows another kind of results, and looks for them the first time.
    pub fn show_tab(&mut self, kind: Kind) {
        self.tab = kind;
        self.turned = true;
        if !self.asked.is_empty() && matches!(self.results(kind).found, Load::Idle) { self.find(kind) }
    }

    pub fn find(&mut self, kind: Kind) {
        if kind == Kind::Songs { self.find(Kind::Top) }
        self.results[kind as usize] = Results { found: Load::Busy, more: Load::Idle };
        let (id, query, handle) = (self.search_id, self.asked.clone(), self.handle.clone());
        std::thread::spawn(move || {
            let found = core::search(&query, kind);
            handle.update_if(move |s, _| {
                if s.search_id != id { return false }
                if found.as_ref().is_ok_and(|x| !x.songs.is_empty() || !x.links.is_empty()) { s.change(Change::Searched(query)) }
                s.results[kind as usize].found = found.map_or_else(|t| Load::Failed(t.why), Load::Ready);
                true
            });
        });
    }

    /// The results are in view up to this one. Asks for more a little before the reader runs out.
    /// After a failure, or pages with nothing new, only a tap on the last row asks again.
    pub fn saw_results(&mut self, end: usize) -> bool {
        let Results { found: Load::Ready(found), more: Load::Idle } = self.results(self.tab) else { return false };
        let near = end + AHEAD >= found.songs.len().max(found.links.len()) && found.next.is_some();
        if near { self.find_more() }
        near
    }

    pub fn find_more(&mut self) {
        let kind = self.tab;
        let Load::Ready(Found { songs, links, next: Some(next) }) = &self.results(kind).found else { return };
        if matches!(self.results(kind).more, Load::Busy) { return }
        let have = songs.iter().map(|x| x.id.clone()).chain(links.iter().map(|x| x.id.clone())).collect();
        let (id, next, handle) = (self.search_id, next.clone(), self.handle.clone());
        self.results[kind as usize].more = Load::Busy;
        std::thread::spawn(move || {
            let page = core::more(&next, have);
            handle.update_if(move |s, _| {
                // The list may have been replaced by a newer search meanwhile.
                if s.search_id != id { return false }
                let Results { found: Load::Ready(found), more } = &mut s.results[kind as usize] else { return false };
                *more = match page {
                    Ok(page) => {
                        let nothing_new = page.songs.is_empty() && page.links.is_empty();
                        found.songs.extend(page.songs);
                        found.links.extend(page.links);
                        found.next = page.next;
                        if nothing_new { Load::Ready(()) } else { Load::Idle }
                    }
                    Err(trouble) => Load::Failed(trouble.why),
                };
                true
            });
        });
    }

    /// The page of YouTube in view.
    pub fn visit(&self) -> Option<&Visit> { self.visits.last() }

    /// What is on it, once that is here.
    pub fn opened(&self) -> Option<&Opened> {
        match &self.visit()?.page { Load::Ready(page) => Some(page), _ => None }
    }

    /// Opens a page on top of the one in view, which back leads to.
    pub fn open_link(&mut self, link: Link) {
        self.go_to(link, Load::Busy);
        self.load_visit();
    }

    fn go_to(&mut self, link: Link, page: Load<Opened>) {
        if self.page != Page::Found { (self.visits, self.root) = (vec![], self.page) }
        self.visit_id += 1;
        self.visits.push(Visit { id: self.visit_id, link, page, more: Load::Idle });
        self.go(Page::Found);
        self.landed = true;
    }

    /// Gets what is on the page in view.
    pub fn load_visit(&mut self) {
        let Some(visit) = self.visits.last_mut() else { return };
        visit.page = Load::Busy;
        let (id, link, handle) = (visit.id, visit.link.id.clone(), self.handle.clone());
        std::thread::spawn(move || {
            let page = core::open(&link);
            handle.update_if(move |s, _| {
                let Some(visit) = s.visits.iter_mut().find(|v| v.id == id) else { return false };
                visit.page = page.map_or_else(|t| Load::Failed(t.why), Load::Ready);
                true
            });
        });
    }

    /// All songs of the artist in view.
    pub fn open_songs(&mut self) {
        let (Some(visit), Some(page)) = (self.visit(), self.opened()) else { return };
        let (Some(list), by, art) = (page.list.clone(), page.title.clone(), visit.link.art.clone()) else { return };
        let link = Link { id: list, title: "Top songs".into(), by, info: String::new(), art };
        let page = Opened { title: String::new(), art: String::new(), info: String::new(), list: None, shelves: vec![], ..page.clone() };
        self.go_to(link, Load::Ready(page));
    }

    /// All of what a shelf of that artist shows a part of.
    pub fn open_shelf(&mut self, at: usize) {
        let Some(page) = self.opened() else { return };
        let Some(shelf) = page.shelves.get(at).cloned() else { return };
        let link = |id| Link { id, title: shelf.title.clone(), by: page.title.clone(), ..Default::default() };
        match &shelf.all {
            Some(all) => self.open_link(link(all.clone())),
            None => self.go_to(link("MPAD".into()), Load::Ready(Opened { shelves: vec![shelf], ..Default::default() })),
        }
    }

    /// The songs of the page in view are seen up to this one.
    pub fn saw_songs(&mut self, end: usize) -> bool {
        let (Some(visit), Some(page)) = (self.visit(), self.opened()) else { return false };
        let near = end + AHEAD >= page.songs.len() && page.next.is_some() && matches!(visit.more, Load::Idle);
        if near { self.more_songs() }
        near
    }

    pub fn more_songs(&mut self) {
        let Some(next) = self.opened().and_then(|page| page.next.clone()) else { return };
        let Some(visit) = self.visits.last_mut() else { return };
        if matches!(visit.more, Load::Busy) { return }
        visit.more = Load::Busy;
        // It is on its way already, for the queue or an album.
        if self.loading.as_ref() == Some(&next) && !self.resting { return }
        let handle = self.handle.clone();
        std::thread::spawn(move || {
            let page = core::rest(&next);
            handle.update(move |s, _| { s.rest_came(&next, page); });
        });
    }

    /// Goes on with the lists in the library whose songs aren't all here yet, one page after the other.
    pub fn follow_lists(&mut self) { self.follow_after(None) }

    /// The same. `last` was asked for just now.
    fn follow_after(&mut self, last: Option<String>) {
        let playing = self.library.rest.as_ref();
        let lists: Vec<&String> = playing.into_iter().chain(self.library.albums.iter().filter_map(|a| a.rest.as_ref())).collect();
        self.late.retain(|at, _| lists.contains(&at));
        if self.loading.is_some() {
            // A new list needn't sit out the wait of another one, nor count its tries.
            let new = lists.iter().any(|at| !self.late.contains_key(*at) && self.loading.as_ref() != Some(*at));
            if !self.resting || !new { return }
            self.tries = 0;
        }
        let now = Instant::now();
        let tries = |at: &String| self.late.get(at).map_or(0, |x| x.0);
        let due = |at: &&&String| self.late.get(**at).is_none_or(|x| x.1 <= now);
        // The music goes first, unless it was what just failed. After that, one that keeps failing goes last.
        let next = playing.filter(|at| due(&at) && last.as_ref() != Some(*at)).or_else(|| lists.iter().filter(due).min_by_key(|at| tries(at)).copied()).cloned();
        self.turn += 1;
        let Some(next) = next else {
            let Some((at, again)) = self.late.iter().map(|(at, x)| (at.clone(), x.1)).min_by_key(|x| x.1) else { return };
            self.loading = Some(at);
            return self.rest_until(again);
        };
        self.loading = Some(next.clone());
        self.resting = false;
        let (turn, handle) = (self.turn, self.handle.clone());
        std::thread::spawn(move || {
            let page = core::rest(&next);
            handle.update(move |s, _| {
                let waited = s.waiting;
                let taken = s.rest_came(&next, page);
                // No frame may run now, and the lock screen should know whether there is a next song.
                s.follow_sound();
                if s.turn != turn { return }
                if taken {
                    s.tries = 0;
                    return s.rest_until(Instant::now() + PAUSE);
                }
                let late = s.late.get(&next).map_or(0, |x| x.0);
                s.late.insert(next.clone(), (late + 1, Instant::now() + player::wait(late)));
                s.tries += 1;
                // Music that starts much later would only startle.
                if s.library.rest.as_ref() == Some(&next) && late + 1 >= player::PATIENCE || s.tries >= player::PATIENCE { s.waiting = false }
                if waited && !s.waiting { s.follow_sound(); }
                s.rest_until(Instant::now() + player::wait(s.tries - 1));
            });
        });
    }

    /// Asks for nothing until then.
    fn rest_until(&mut self, then: Instant) {
        self.resting = true;
        let (turn, handle) = (self.turn, self.handle.clone());
        std::thread::spawn(move || {
            std::thread::sleep(then.saturating_duration_since(Instant::now()));
            handle.update(move |s, _| if s.turn == turn {
                let last = s.loading.take();
                s.follow_after(last);
            });
        });
    }

    /// The songs of a list after `at` came, or why not. For the queue, for albums and for open pages. False when it is
    /// worth another try.
    fn rest_came(&mut self, at: &str, page: Result<Found, Trouble>) -> bool {
        for visit in &mut self.visits {
            let Load::Ready(open) = &mut visit.page else { continue };
            if open.next.as_deref() != Some(at) { continue }
            visit.more = match &page {
                Ok(page) => {
                    let new: Vec<Song> = page.songs.iter().filter(|x| open.songs.iter().all(|y| x.id != y.id)).cloned().collect();
                    let nothing_new = new.is_empty();
                    open.songs.extend(new);
                    open.next = page.next.clone();
                    if nothing_new { Load::Ready(()) } else { Load::Idle }
                }
                Err(trouble) => Load::Failed(trouble.why.clone()),
            };
        }
        let at = at.to_owned();
        if self.library.rest.as_ref() != Some(&at) && self.library.albums.iter().all(|a| a.rest.as_ref() != Some(&at)) { return true }
        let done = page.and_then(|page| self.try_change(Change::Arrived { at: at.clone(), songs: page.songs, next: page.next }));
        match done {
            Ok(()) => true,
            // YouTube doesn't have it any more, or the library is full. The list ends here, and its album says so.
            Err(trouble) if trouble.refused => {
                let ended = self.try_change(Change::CutOff(at)).is_ok();
                self.say("the rest of a list couldn't be loaded".into());
                ended
            }
            Err(_) => false,
        }
    }

    /// Plays the page in view from this song on, or mixed.
    pub fn play_visit(&mut self, at: usize, mix: bool) {
        let (Some(visit), Some(page)) = (self.visit(), self.opened()) else { return };
        let id = page.list.as_ref().unwrap_or(&visit.link.id).clone();
        self.change(Change::PlayFound { id, songs: page.songs.clone(), next: page.next.clone(), at, mix });
    }

    /// The album that the list in view was saved as.
    pub fn saved_as(&self) -> Option<&Album> {
        let id = &self.visit()?.link.id;
        self.library.albums.iter().find(|a| a.from == *id)
    }

    /// Puts the list in view in the library.
    pub fn save_visit(&mut self, keep: bool) {
        let (Some(visit), Some(page)) = (self.visit(), self.opened()) else { return };
        let or = |a: &str, b: &str| if a.is_empty() { b.to_owned() } else { a.to_owned() };
        let list = Link { title: or(&page.title, &visit.link.title), by: or(&page.by, &visit.link.by), art: or(&visit.link.art, &page.art), ..visit.link.clone() };
        let (songs, next) = (page.songs.clone(), page.next.clone());
        if keep { self.saver.again(&songs) }
        let new = self.saved_as().is_none();
        self.change(Change::SaveFound { list, songs, next, keep });
        // Someone who asked for the songs alone should know where they are.
        if keep && new && self.saved_as().is_some() { self.say("Added to your library".into()) }
    }

    /// Gets the songs that an album was cut off from, by asking for its list from the start. An open page of it may only
    /// know how to ask for the ones that are gone.
    pub fn fill(&mut self, id: u64) {
        let Some(a) = self.library.albums.iter().find(|a| a.id == id && !self.filling) else { return };
        let (list, handle) = (Link { id: a.from.clone(), ..Default::default() }, self.handle.clone());
        self.filling = true;
        std::thread::spawn(move || {
            let page = core::open(&list.id);
            handle.update(move |s, _| {
                s.filling = false;
                // It may have been deleted meanwhile, and shouldn't come back.
                if s.library.albums.iter().all(|a| a.id != id) { return }
                match page {
                    Ok(page) => s.change(Change::SaveFound { list, songs: page.songs, next: page.next, keep: false }),
                    Err(trouble) => s.say(trouble.why),
                }
            });
        });
    }

    pub fn has_artist(&self, id: &str) -> bool { self.library.artists.iter().any(|x| x.id == id) }

    /// Keeps the whole album offline, also songs still to come, or lets go of it.
    pub fn keep_album(&mut self, id: u64, on: bool) {
        if let Some(a) = self.library.albums.iter().find(|a| a.id == id) { self.saver.again(&a.songs) }
        self.change(Change::KeepAlbum(id, on));
    }

    /// Opens the album that the list in view was saved as. Back leads here again.
    pub fn open_saved(&mut self) {
        let Some(id) = self.saved_as().map(|a| a.id) else { return };
        self.go(Page::Album(id));
        self.detour = true;
    }

    /// A tab of the app. It opens where it was left, and a second press leads to its first page.
    pub fn open_tab(&mut self, root: Page) {
        let there = self.root == root && !self.visits.is_empty();
        self.go(if there && self.page != Page::Found { Page::Found } else { root });
    }

    /// The key of what scrolls on the page in view.
    pub fn viewport(&self) -> &'static str {
        match self.page { Page::Search => "results", Page::Found => "visit", Page::Album(_) => "album", Page::Folder(_) => "folder", _ => "albums" }
    }

    /// Names what is in view, to find the place again that it was scrolled to.
    pub fn place(&self) -> String {
        match self.page {
            Page::Search => format!("search-{:?}", self.tab),
            Page::Found => format!("visit-{}", self.visit().map_or(0, |v| v.id)),
            Page::Album(id) => format!("album-{id}"),
            Page::Folder(id) => format!("folder-{id}"),
            _ => "library".into(),
        }
    }
}

/// The songs of an artist's shelf that need a page of their own.
pub fn is_part(shelf: &Shelf, seen: usize) -> bool { shelf.all.is_some() || shelf.links.len() > seen }
