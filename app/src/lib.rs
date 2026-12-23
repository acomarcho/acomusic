//! pulse: a small YouTube Music client. Blood does the thinking, Rune does the drawing.

mod core;
mod icons;
mod player;
mod scenes;
mod ui;
mod view;

use crate::core::{Change, Library, Lyrics, Play, Song};
use player::Playback;
use rune::{AppHandle, AppSpec, Image, ImageCache, Key, KeyEvent, MediaKey, TextEdit, Titlebar, Tx};
use std::{cell::RefCell, collections::HashMap, time::Duration};

#[derive(Clone, Copy, PartialEq, Default)]
pub enum Page {
    #[default]
    Search,
    Library,
    Album(u64),
    History,
}

/// Something that comes from the network.
#[derive(Default)]
pub enum Load<T> {
    #[default]
    Idle,
    Busy,
    Ready(T),
    Failed,
}

/// What covers the page on top of everything else.
#[derive(Default, Clone, PartialEq)]
pub enum Sheet {
    #[default]
    None,
    /// Pick the albums this song belongs to.
    AddTo(Song),
}

#[derive(Clone, Copy, PartialEq, Default)]
pub enum Side {
    #[default]
    Cover,
    Lyrics,
    Queue,
}

pub struct App {
    pub handle: AppHandle<App>,
    pub library: Library,
    pub page: Page,
    pub query: TextEdit,
    pub results: Load<Vec<Song>>,
    pub history_query: TextEdit,
    pub history: Vec<Play>,
    pub album_title: TextEdit,
    pub sheet: Sheet,
    /// The now-playing screen is open.
    pub open: bool,
    pub side: Side,
    pub lyrics: Load<Lyrics>,
    pub playback: Playback,
    pub notice: Option<String>,
    covers: ImageCache,
    held: RefCell<HashMap<(String, u32), Image>>,
    search_id: u64,
    tick: (u64, Option<usize>),
    /// The history search last run, so typing filters as you go.
    history_seen: String,
}

impl App {
    fn new(handle: AppHandle<App>) -> App {
        let dirs = rune::dirs::AppDirs::new("dev.pulse.app");
        core::set_data_dir(dirs.map(|d| d.data().to_path_buf()).unwrap_or_else(|| ".".into()));
        let wake = handle.clone();
        let mut app = App {
            covers: ImageCache::new(std::sync::Arc::new(move || wake.wake())),
            handle,
            library: Library::default(),
            page: Page::default(),
            query: TextEdit::new(""),
            results: Load::Idle,
            history_query: TextEdit::new(""),
            history: vec![],
            album_title: TextEdit::new(""),
            sheet: Sheet::None,
            open: false,
            side: Side::Cover,
            lyrics: Load::Idle,
            playback: Playback::default(),
            notice: None,
            held: RefCell::default(),
            search_id: 0,
            tick: (0, None),
            history_seen: String::new(),
        };
        app.change(Change::Load);
        app
    }

    pub fn song(&self) -> Option<&Song> {
        self.library.queue.get(self.library.at?)
    }

    /// Sends a change to the Blood core and follows what it decides.
    pub fn change(&mut self, change: Change) {
        match core::apply(&change) {
            Ok((library, start)) => {
                self.library = library;
                self.notice = None;
                if start { self.start() }
            }
            Err(why) => self.notice = Some(why),
        }
    }

    pub fn go(&mut self, page: Page) {
        self.page = page;
        self.open = false;
        match page {
            Page::History => self.find_history(),
            Page::Album(id) => {
                let title = self.library.albums.iter().find(|a| a.id == id).map_or("", |a| &a.title);
                self.album_title = TextEdit::new(title);
            }
            _ => {}
        }
    }

    /// Fields only edit text, so changes that act while typing are picked up here.
    fn follow_typing(&mut self) -> bool {
        match self.page {
            Page::History if self.history_query.text != self.history_seen => {
                self.find_history();
                true
            }
            Page::Album(id) => {
                let title = self.album_title.text.trim();
                let same = self.library.albums.iter().any(|a| a.id == id && a.title == title);
                if same || title.is_empty() { return false }
                self.change(Change::RenameAlbum(id, title.to_owned()));
                true
            }
            _ => false,
        }
    }

    pub fn find_history(&mut self) {
        self.history_seen = self.history_query.text.to_string();
        match core::history(self.history_query.text.trim()) {
            Ok(plays) => self.history = plays,
            Err(why) => self.notice = Some(why),
        }
    }

    pub fn search(&mut self) {
        let query = self.query.text.trim().to_owned();
        if query.is_empty() { return }
        self.search_id += 1;
        self.results = Load::Busy;
        let (id, handle) = (self.search_id, self.handle.clone());
        std::thread::spawn(move || {
            let found = core::search(&query);
            handle.update_if(move |s, _| {
                if s.search_id != id { return false }
                s.results = found.map_or(Load::Failed, Load::Ready);
                true
            });
        });
    }

    /// Plays the current song from the top.
    fn start(&mut self) {
        let Some(song) = self.song().cloned() else { return };
        self.lyrics = Load::Idle;
        self.playback.open(&song, &self.handle);
        if self.side == Side::Lyrics { self.find_lyrics() }
    }

    /// Play or pause. After a restart nothing is loaded yet, so the first press loads the song.
    pub fn toggle(&mut self) {
        if self.playback.is_empty() { self.start() } else { self.playback.toggle() }
    }

    pub fn show(&mut self, side: Side) {
        self.side = if self.side == side { Side::Cover } else { side };
        if self.side == Side::Lyrics && matches!(self.lyrics, Load::Idle) { self.find_lyrics() }
    }

    fn find_lyrics(&mut self) {
        let Some(song) = self.song().cloned() else { return };
        self.lyrics = Load::Busy;
        let handle = self.handle.clone();
        std::thread::spawn(move || {
            let found = core::lyrics(&song);
            handle.update_if(move |s, _| {
                if s.song().is_none_or(|now| now.id != song.id) { return false }
                s.lyrics = found.map_or(Load::Failed, Load::Ready);
                true
            });
        });
    }

    /// The line being sung, when the lyrics are timed.
    pub fn line(&self) -> Option<usize> {
        let Load::Ready(l) = &self.lyrics else { return None };
        if !l.synced { return None }
        let now = (self.playback.time() * 1000.0) as u64;
        l.lines.partition_point(|(ms, _)| *ms <= now).checked_sub(1)
    }

    /// Cover art at `size` points, or `None` until it arrives. Kept while the app runs.
    pub fn art(&self, song: &Song, size: f32, scale: f32) -> Option<rune::Pixels> {
        if song.art.is_empty() { return None }
        let key = (song.art.clone(), size as u32);
        let mut held = self.held.borrow_mut();
        let image = held.entry(key).or_insert_with(|| {
            let url = song.art.clone();
            let id = rune::image::cache_key(&url);
            self.covers.fetch_keyed_scaled(id, size, scale, move |max| {
                core::fetch(&url, max.min(4 << 20)).map(Into::into).map_err(rune::ImageError)
            })
        });
        image.size().is_some().then(|| image.pixels().clone())
    }
}

/// Runs before each frame. Moves on when a song ends and redraws once a second while playing.
fn poll(s: &mut App, _: f64, tx: &mut Tx) -> bool {
    if s.playback.ended() {
        s.playback.settle();
        s.change(Change::Ended);
        return true;
    }
    let typed = s.follow_typing();
    let news = s.playback.changed() || typed;
    if s.playback.is_playing() {
        tx.wake_after(Duration::from_millis(if s.open && s.side == Side::Lyrics { 100 } else { 250 }));
    }
    let tick = (s.playback.time() as u64, s.line());
    let moved = tick != s.tick;
    if s.open && s.side == Side::Lyrics && tick.1 != s.tick.1 && let Some(i) = tick.1 {
        tx.scroll_into_view(format!("line-{i}"));
    }
    s.tick = tick;
    news || moved
}

fn on_key(s: &mut App, e: &KeyEvent, _: &mut Tx) -> bool {
    match &e.key {
        Key::Media(MediaKey::PlayPause | MediaKey::Play | MediaKey::Pause) => s.toggle(),
        Key::Media(MediaKey::Next) => s.change(Change::Next),
        Key::Media(MediaKey::Previous) => s.previous(),
        Key::Text(t) if t == " " => s.toggle(),
        Key::Escape if s.open => s.open = false,
        Key::Escape if matches!(s.page, Page::Album(_)) => s.go(Page::Library),
        _ => return false,
    }
    true
}

impl App {
    pub fn previous(&mut self) {
        self.change(Change::Prev { position_ms: (self.playback.time() * 1000.0) as u64 });
    }
}

pub fn start() {
    let spec = AppSpec {
        poll: Some(poll),
        on_key: Some(on_key),
        scenes: scenes::ALL,
        min_size: Some((360.0, 560.0)),
        ..AppSpec::without_init("pulse", (1080.0, 760.0), view::root)
    };
    let app = rune::App::new(spec).titlebar(Titlebar::new(ui::HIT + ui::S)).media_keys();
    let handle = app.handle();
    app.init(move || App::new(handle)).run();
}

rune::android_main!(start);
