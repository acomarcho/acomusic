//! acomusic: a small YouTube Music client. Blood does the thinking, Rune does the drawing.

#[cfg(target_os = "macos")]
mod apple;
#[cfg(any(target_os = "macos", test))]
mod certs;
mod core;
mod covers;
#[cfg(feature = "drive")]
mod drive;
mod hang;
mod icons;
mod index;
mod music;
#[cfg(target_os = "macos")]
mod nowplaying;
#[cfg(target_os = "android")]
mod phone;
mod player;
#[cfg(any(target_os = "macos", test))]
mod playlist;
mod saver;
#[cfg(any(feature = "dev", feature = "drive"))]
mod scenes;
#[cfg(feature = "drive")]
#[cfg_attr(windows, path = "shot_windows.rs")]
mod shot;
mod sound;
mod tune;
mod tuned;
mod ui;
mod view;
mod words;

use crate::core::{Change, Found, Library, Lyrics, Play, Repeat, Song};
use player::Playback;
use saver::Saver;
use words::Words;
use rune::{AppHandle, AppSpec, FileDialogOptions, FileHandle, Image, ImageCache, Key, KeyEvent, MediaKey, TextEdit, Titlebar, Tx};
use std::{cell::RefCell, collections::{HashMap, HashSet}, io::Read, sync::Arc, time::{Duration, Instant}};

#[derive(Clone, Copy, PartialEq, Default)]
pub enum Page {
    #[default]
    Search,
    Library,
    Album(u64),
    /// The songs kept on this device.
    Offline,
    /// Pick the albums to export.
    Export,
    History,
}

/// Something that comes from the network.
#[derive(Default)]
pub enum Load<T> {
    #[default]
    Idle,
    Busy,
    Ready(T),
    /// Why, in a few words.
    Failed(String),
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
    Tune,
}

pub struct App {
    pub handle: AppHandle<App>,
    pub library: Library,
    pub page: Page,
    pub query: TextEdit,
    /// Every song found so far.
    pub results: Load<Found>,
    /// The page after those. `Ready` when it had nothing new, so going on takes a tap.
    pub more: Load<()>,
    pub history_query: TextEdit,
    pub history: Vec<Play>,
    pub album_title: TextEdit,
    /// The albums ticked for export.
    pub picked: Vec<u64>,
    pub sheet: Sheet,
    /// The now-playing screen is open.
    pub open: bool,
    pub side: Side,
    pub words: Words,
    /// This play is in the history already.
    noted: bool,
    /// The app just started or the queue ended, so the next press of play is a new play for the history.
    stopped: bool,
    pub playback: Playback,
    pub saver: Saver,
    /// Where a finger is holding the position line, in seconds.
    pub drag: Option<f64>,
    /// The exact value being typed, and what it is for.
    pub typed: TextEdit,
    pub typing: Option<tune::Dial>,
    /// A short message that goes away by itself.
    pub notice: Option<(String, Instant)>,
    /// How many things lay over the page in the last frame.
    layers: usize,
    /// One of them was just closed, and until this second presses do nothing.
    pub closing: Option<f64>,
    /// The first press on an album's delete button, waiting for the second.
    pub sure: bool,
    /// When the first press on the button that clears the recent searches was. It waits a moment for the second.
    pub clearing: Option<Instant>,
    /// Songs in a row that YouTube refused, so a queue of them can't loop forever.
    pub refused: usize,
    covers: ImageCache,
    /// Covers by link and size, with when each was asked for.
    held: RefCell<HashMap<(String, u32), (Image, Instant)>>,
    /// The covers asked for since everything was last drawn anew.
    drawn: RefCell<HashSet<(String, u32)>>,
    pub search_id: u64,
    tick: (u64, Option<usize>),
    /// What macOS was last told: song, playing, length, speed, position, and when.
    #[cfg(target_os = "macos")]
    told: Option<(String, bool, f64, f64, f64, Instant)>,
    /// The history search last run, so typing filters as you go.
    history_seen: String,
}

impl App {
    fn new(handle: AppHandle<App>) -> App {
        // Ready before the first song is asked for.
        #[cfg(target_os = "macos")]
        core::CERTS.refresh();
        let dirs = rune::dirs::AppDirs::new("dev.acomusic.app");
        core::set_data_dir(dirs.as_ref().map(|d| d.data().to_path_buf()).unwrap_or_else(|| ".".into()));
        let (wake, look) = (handle.clone(), handle.clone());
        #[cfg(target_os = "android")]
        phone::attach(handle.clone());
        let mut app = App {
            covers: covers::open(dirs.as_ref().map(|d| d.cache()), move || wake.update_if(|_, _| true)),
            handle,
            library: Library::default(),
            page: Page::default(),
            query: TextEdit::new(""),
            results: Load::Idle,
            more: Load::Idle,
            history_query: TextEdit::new(""),
            history: vec![],
            album_title: TextEdit::new(""),
            typed: TextEdit::new(""),
            typing: None,
            picked: vec![],
            sheet: Sheet::None,
            open: false,
            side: Side::Cover,
            words: Words::new(Arc::new(move || look.wake())),
            noted: true,
            stopped: true,
            playback: Playback::default(),
            saver: Saver::default(),
            drag: None,
            notice: None,
            layers: 0,
            closing: None,
            sure: false,
            clearing: None,
            refused: 0,
            held: RefCell::default(),
            drawn: RefCell::default(),
            search_id: 0,
            tick: (0, None),
            #[cfg(target_os = "macos")]
            told: None,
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
        if let Err(trouble) = self.try_change(change) { self.say(trouble.why) }
    }

    fn try_change(&mut self, change: Change) -> Result<(), core::Trouble> {
        // No frames run while the app is hidden, so a song may be skipped before it was noted.
        self.note_play();
        self.stopped |= matches!(change, Change::Ended);
        let (library, start) = core::apply(&change)?;
        // Nothing else can play. Going on would wake the saver before its time, on every try.
        if !start && matches!(change, Change::Missing) { return Ok(()) }
        self.library = library;
        // Another queue may have songs that do play.
        if matches!(change, Change::Play { .. } | Change::PlayList(..) | Change::Jump(_)) { self.refused = 0 }
        let core::Tune { semitones, percent } = self.library.tune;
        self.playback.set_tune(acomusic_stretch::Tune { pitch: (semitones as f64 / 12.0).exp2(), speed: percent as f64 / 100.0 }, &self.handle);
        self.save_songs();
        if start { self.start() }
        else if self.playback.is_empty() { self.playback.secs = self.song().map_or(0.0, |x| x.secs as f64) }
        // Another song may come next now.
        if self.playback.is_whole() { self.ready_next() }
        Ok(())
    }

    pub fn say(&mut self, what: String) {
        self.notice = Some((what, Instant::now()));
        self.handle.wake();
    }

    /// A song didn't start. One that YouTube refuses is passed over so the rest of an album plays on.
    pub fn stuck(&mut self, trouble: core::Trouble) {
        let waits = self.waits();
        self.playback.fail();
        self.say(trouble.why);
        if trouble.refused && self.refused < self.library.queue.len() {
            self.refused += 1;
            let on = self.playback.on;
            self.change(Change::Next);
            self.playback.on = on;
        }
        if !trouble.refused && waits { self.change(Change::Missing) }
    }

    /// Someone wants to hear music, and nothing sounds until more of the song arrives.
    fn waits(&self) -> bool { self.playback.on && self.playback.is_loading() }

    /// There is no network. When the music waits for it, the core may know a song that is here.
    pub fn no_network(&mut self) {
        if self.waits() { self.change(Change::Missing) }
    }

    pub fn go(&mut self, page: Page) {
        self.page = page;
        self.open = false;
        self.sure = false;
        self.clearing = None;
        self.picked.clear();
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
                let title = title.to_owned();
                self.change(Change::RenameAlbum(id, title.clone()));
                // It didn't save, so show the old name again instead of trying on every frame.
                if !self.library.albums.iter().any(|a| a.id == id && a.title == title) { self.go(self.page) }
                true
            }
            _ => false,
        }
    }

    pub fn find_history(&mut self) {
        self.history_seen = self.history_query.text.to_string();
        match core::history(self.history_query.text.trim()) {
            Ok(plays) => self.history = plays,
            Err(trouble) => self.say(trouble.why),
        }
    }

    pub fn search(&mut self) {
        let query = self.query.text.trim().to_owned();
        if query.is_empty() { return }
        self.search_id += 1;
        self.results = Load::Busy;
        self.more = Load::Idle;
        let (id, handle) = (self.search_id, self.handle.clone());
        std::thread::spawn(move || {
            let found = core::search(&query);
            handle.update_if(move |s, _| {
                if s.search_id != id { return false }
                if found.as_ref().is_ok_and(|x| !x.songs.is_empty()) { s.change(Change::Searched(query)) }
                s.results = found.map_or_else(|t| Load::Failed(t.why), Load::Ready);
                true
            });
        });
    }

    /// Back to how the page opens. An answer still on its way is dropped.
    pub fn clear_search(&mut self) {
        self.search_id += 1;
        self.query = TextEdit::new("");
        self.results = Load::Idle;
        self.more = Load::Idle;
    }

    /// The results are in view up to row `end`. Asks for more a little before the reader runs out.
    /// After a failure, or pages with nothing new, only a tap on the last row asks again.
    pub fn saw_results(&mut self, end: usize) -> bool {
        let Load::Ready(found) = &self.results else { return false };
        let near = end + AHEAD >= found.songs.len() && found.next.is_some();
        if !near || !matches!(self.more, Load::Idle) { return false }
        self.find_more();
        true
    }

    pub fn find_more(&mut self) {
        let Load::Ready(Found { songs, next: Some(next) }) = &self.results else { return };
        if matches!(self.more, Load::Busy) { return }
        let (next, have) = (next.clone(), songs.iter().map(|x| x.id.clone()).collect());
        self.more = Load::Busy;
        let (id, handle) = (self.search_id, self.handle.clone());
        std::thread::spawn(move || {
            let page = core::more(&next, have);
            handle.update_if(move |s, _| {
                // The list may have been replaced by a newer search meanwhile.
                if s.search_id != id { return false }
                let Load::Ready(found) = &mut s.results else { return false };
                s.more = match page {
                    Ok(page) => {
                        let nothing_new = page.songs.is_empty();
                        found.songs.extend(page.songs);
                        found.next = page.next;
                        if nothing_new { Load::Ready(()) } else { Load::Idle }
                    }
                    Err(trouble) => Load::Failed(trouble.why),
                };
                true
            });
        });
    }

    /// Plays the current song from the top.
    fn start(&mut self) {
        self.noted = false;
        self.stopped = false;
        // A finger may still hold the line of the song before.
        self.drag = None;
        self.play_from(0.0);
    }

    /// The current song is here, or enough of it to begin.
    pub fn play_sound(&mut self, sound: Arc<sound::Sound>) {
        self.refused = 0;
        // The network is back, or was never needed.
        if let Some(Err(_)) = self.lyrics() { self.words.retry() }
        self.playback.start(sound, &self.handle);
    }

    /// YouTube swapped the song's file while it played, so what is left of the old one is no use.
    pub fn play_other_file(&mut self) {
        let on = self.playback.on;
        self.playback.fail();
        self.play_from(self.playback.time());
        self.playback.on = on;
    }

    /// The current song is whole. The one after it can come now.
    pub fn ready_next(&mut self) {
        let (library, Some(at)) = (&self.library, self.library.at) else { return };
        let next = match library.repeat {
            Repeat::One => None,
            Repeat::All => library.queue.get((at + 1) % library.queue.len()),
            Repeat::Off => library.queue.get(at + 1),
        };
        if let Some(song) = next { self.playback.warm(song.id.clone()) }
    }

    pub fn is_kept(&self, id: &str) -> bool { self.library.kept.iter().any(|x| x.id == id) }

    /// Keeps these songs offline, or lets go of them when all of them are kept already.
    pub fn keep(&mut self, songs: Vec<Song>) {
        self.saver.full = false;
        self.saver.refused.retain(|id| songs.iter().all(|x| x.id != *id));
        if songs.iter().all(|x| self.is_kept(&x.id)) { self.change(Change::LetGo(songs.into_iter().map(|x| x.id).collect())) }
        else { self.change(Change::Keep(songs)) }
    }

    /// Goes on with the songs to keep that aren't there yet.
    fn save_songs(&mut self) {
        if self.saver.full { return }
        let missing = |x: &&Song| !self.library.saved.contains(&x.id) && !self.saver.refused.contains(&x.id);
        let todo: Vec<Song> = self.library.kept.iter().filter(missing).cloned().collect();
        #[cfg(target_os = "android")]
        phone::tell_saving(todo.len());
        self.saver.follow(todo, &self.handle);
    }

    /// News about a song to keep: how much of it is here, from 0 to 1.
    pub fn saving(&mut self, id: &str, part: f32) {
        // It may have been let go meanwhile.
        if !self.is_kept(id) { return }
        if part < 1.0 { self.saver.now = Some((id.to_owned(), part)) }
        else {
            self.saver.now = None;
            self.library.saved.insert(id.to_owned());
            self.save_songs();
        }
    }

    pub fn not_saved(&mut self, song: &Song, trouble: core::Trouble) {
        self.saver.now = None;
        if trouble.refused {
            self.saver.refused.push(song.id.clone());
            self.save_songs();
        } else {
            self.saver.full = true;
            #[cfg(target_os = "android")]
            phone::tell_saving(0);
        }
        self.say(format!("{}: {}", song.title, trouble.why));
    }

    /// Asks where to save the ticked albums, and writes them there.
    pub fn export(&mut self, tx: &mut Tx) {
        let text = match core::export(&self.picked) {
            Ok(text) => text,
            Err(trouble) => return self.say(trouble.why),
        };
        let (count, handle) = (self.picked.len(), self.handle.clone());
        let options = FileDialogOptions { file_name: Some("acomusic-albums.json".into()), ..album_file("Export albums") };
        tx.pick_save_file(options, move |s: &mut App, answer, _| s.with_file(answer, move |file| {
            let saved = file.write_bytes(text.as_bytes());
            handle.update(move |s, _| match saved {
                Ok(()) => {
                    if s.page == Page::Export { s.go(Page::Library) }
                    s.say(format!("Exported {}", albums(count)));
                }
                Err(_) => s.say("couldn't save the file".into()),
            });
        }));
    }

    /// Asks for an exported file and adds its albums.
    pub fn import(&mut self, tx: &mut Tx) {
        let handle = self.handle.clone();
        tx.pick_file(album_file("Import albums"), move |s: &mut App, answer, _| s.with_file(answer, move |file| {
            let mut text = String::new();
            let read = file.reader().and_then(|r| r.take(IMPORT_MAX).read_to_string(&mut text));
            handle.update(move |s, _| match read {
                Ok(_) => s.add_albums(text),
                Err(_) => s.say("couldn't read the file".into()),
            });
        }));
    }

    /// Works on the file someone chose, off the UI thread. Nothing happens when they chose none.
    fn with_file(&mut self, answer: rune::FileHandleResult, work: impl FnOnce(FileHandle) + Send + 'static) {
        match answer {
            Ok(Some(file)) => { std::thread::spawn(move || work(file)); }
            Ok(None) => {}
            Err(why) => self.say(why.0),
        }
    }

    fn add_albums(&mut self, text: String) {
        let before = self.library.albums.clone();
        if let Err(trouble) = self.try_change(Change::Import(text)) { return self.say(trouble.why) }
        let now = &self.library.albums;
        let added = now.len() - before.len();
        let grown = before.iter().zip(now).filter(|(was, is)| was.songs.len() != is.songs.len()).count();
        self.say(match (added, grown) {
            (0, 0) => "Nothing new in this file".into(),
            (0, _) => format!("Updated {}", albums(grown)),
            (_, 0) => format!("Added {}", albums(added)),
            _ => format!("Added {}, updated {grown}", albums(added)),
        });
    }

    pub fn seek(&mut self, secs: f64) { self.playback.seek(secs, &self.handle) }

    /// Puts the current song in the history once enough of it was heard.
    fn note_play(&mut self) {
        // Before the sound is here, the position is only where someone put the line.
        if self.noted || !self.playback.has_sound() || self.playback.time() < NOTED * self.playback.speed() { return }
        self.noted = true;
        if let Err(trouble) = core::played() { return self.say(trouble.why) }
        if self.page == Page::History { self.find_history() }
    }

    fn play_from(&mut self, at: f64) {
        if let Some(song) = self.song().cloned() { self.playback.open(&song, at, &self.handle) }
    }

    /// Play or pause. After a restart nothing is loaded yet, so the first press loads the song. A song
    /// that broke off picks up where it was.
    pub fn toggle(&mut self) {
        if std::mem::take(&mut self.stopped) { self.noted = false }
        if self.playback.has_failed() || self.playback.is_empty() { self.play_from(self.playback.time()) }
        else { self.playback.toggle(&self.handle) }
        if self.playback.is_on() { core::ask_again() }
    }

    /// Moves on when a song ends. The player calls this too, because no frames run while the app is
    /// hidden or the screen is off. True when there is something new to draw.
    pub fn follow_sound(&mut self) -> bool {
        self.note_play();
        if self.playback.ended() || self.playback.hung(self.drag.is_some()) { self.change(Change::Ended) }
        if self.playback.broke_off() { self.play_from(self.playback.time()) }
        self.playback.keep_on(&self.handle);
        self.playback.watch(&self.handle);
        let news = self.playback.changed();
        #[cfg(target_os = "android")]
        if news { phone::tell(self) }
        news
    }

    pub fn show(&mut self, side: Side) { self.side = if self.side == side { Side::Cover } else { side } }

    fn shows_lyrics(&self) -> bool { self.open && self.side == Side::Lyrics }

    /// Keeps the lyrics in view those of the current song. True when some came in.
    fn follow_lyrics(&mut self, tx: &mut Tx) -> bool {
        let song = self.library.at.filter(|_| self.shows_lyrics()).and_then(|at| self.library.queue.get(at));
        let rush = self.playback.rush();
        if song.is_some() && !rush.is_zero() { tx.wake_after(rush) }
        self.words.follow(song.filter(|_| rush.is_zero()))
    }

    /// The lyrics of the current song, or why there are none. `None` while they are on their way.
    pub fn lyrics(&self) -> Option<&Result<Lyrics, core::Trouble>> { self.words.of(self.song()?) }

    /// The line being sung, when the lyrics are timed.
    pub fn line(&self) -> Option<usize> {
        let Some(Ok(l)) = self.lyrics() else { return None };
        if !l.synced { return None }
        let now = (self.playback.time() * 1000.0) as u64;
        l.lines.partition_point(|(ms, _)| *ms <= now).checked_sub(1)
    }

    /// Cover art at `size` points, or `None` until it arrives.
    pub fn art(&self, song: &Song, size: f32, scale: f32) -> Option<rune::Pixels> {
        if song.art.is_empty() { return None }
        // Google resizes covers on request, so a list row doesn't download the big one.
        // Three sizes, so resizing the window doesn't download a new one at every step.
        let px = match size * scale { 0.0..=160.0 => 160, 160.0..=384.0 => 384, _ => 544 };
        let key = (song.art.clone(), px);
        let mut held = self.held.borrow_mut();
        self.drawn.borrow_mut().insert(key.clone());
        // A cover that didn't download gets another chance, but not on every frame.
        if let Some((image, asked)) = held.get(&key) && image.error().is_some() && asked.elapsed() > RETRY {
            self.covers.evict(image.id());
            held.remove(&key);
        }
        let (image, _) = held.entry(key).or_insert_with(|| {
            let url = song.art.replace("=w544-h544", &format!("=w{px}-h{px}"));
            let file = self.library.saved.contains(&song.id).then(|| core::cover_file(&song.id));
            let image = covers::load(&self.covers, url, px, file, core::fetch);
            (image, Instant::now())
        });
        image.size().is_some().then(|| image.pixels().clone())
    }

    /// Before everything is drawn again: lets go of old covers if there are many, but never of one that was just on screen.
    /// It would be fetched again at once, push out another one, and so on without an end.
    pub fn drop_covers(&self) {
        let (mut held, mut drawn) = (self.held.borrow_mut(), self.drawn.borrow_mut());
        if held.len() > COVERS_HELD {
            let mut ages: Vec<Instant> = held.values().map(|(_, asked)| *asked).collect();
            ages.sort_unstable();
            held.retain(|key, (_, asked)| drawn.contains(key) || *asked > ages[COVERS_HELD / 2]);
        }
        drawn.clear();
    }
}

/// "1 album", "2 albums".
pub fn albums(count: usize) -> String { format!("{count} album{}", if count == 1 { "" } else { "s" }) }

/// The system's window for choosing an exported file.
fn album_file(title: &str) -> FileDialogOptions {
    // Android 9 doesn't know what a .json file is and calls it plain bytes.
    FileDialogOptions { title: title.into(), ..FileDialogOptions::new() }.filter("Albums", &["json", "application/octet-stream"])
}

/// No more of a chosen file is read, in case it is a film. The 5,000 songs a file may have take about 2 MB.
const IMPORT_MAX: u64 = 4 << 20;
/// Rows left below the ones in view when more are asked for. A page takes about half a second.
const AHEAD: usize = 8;
const NOTICE: Duration = Duration::from_secs(4);
/// Past this the older half goes, except what is in sight, to be fetched again when needed.
const COVERS_HELD: usize = 100;
/// Seconds of listening before a song counts as played.
const NOTED: f64 = 5.0;
const RETRY: Duration = Duration::from_secs(5);
/// The longest time between the two halves of a double press.
const DOUBLE: f64 = 0.3;

/// Runs before each frame. Redraws once a second while playing.
fn poll(s: &mut App, now: f64, tx: &mut Tx) -> bool {
    let mut news = s.follow_sound() | s.follow_lyrics(tx);
    // The first half of a double press may have closed what lay on top. The second must not reach what that covered.
    if s.layers() < s.layers {
        s.closing = Some(now + DOUBLE);
        news = true;
    }
    if let Some(end) = s.closing {
        if now < end { tx.wake_after(Duration::from_secs_f64(end - now)) }
        else {
            s.closing = None;
            news = true;
        }
    }
    news |= s.follow_typing();
    if let Some((_, since)) = &s.notice {
        match NOTICE.checked_sub(since.elapsed()) {
            Some(left) => tx.wake_after(left),
            None => {
                s.notice = None;
                news = true;
            }
        }
    }
    if let Some(since) = s.clearing {
        match NOTICE.checked_sub(since.elapsed()) {
            Some(left) => tx.wake_after(left),
            None => {
                s.clearing = None;
                news = true;
            }
        }
    }
    if s.playback.is_playing() {
        tx.wake_after(Duration::from_millis(if s.shows_lyrics() { 100 } else { 250 }));
    }
    #[cfg(target_os = "macos")]
    s.tell_system();
    // Only while the lyrics show, so opening them counts as a new line and scrolls there.
    let line = if s.shows_lyrics() { s.line() } else { None };
    let tick = (s.playback.time() as u64, line);
    let moved = tick != s.tick;
    // Before the first line is sung, the song was started again.
    if tick.1 != s.tick.1 { tx.scroll_center(format!("line-{}", line.unwrap_or(0))) }
    s.tick = tick;
    // After a message ran out by itself, which is no press.
    s.layers = s.layers();
    news || moved
}

fn on_key(s: &mut App, e: &KeyEvent, _: &mut Tx) -> bool {
    match &e.key {
        Key::Media(MediaKey::PlayPause) => s.toggle(),
        Key::Media(MediaKey::Play) => if !s.playback.is_on() { s.toggle() },
        Key::Media(MediaKey::Pause) => if s.playback.is_on() { s.toggle() },
        Key::Media(MediaKey::Next) => s.change(Change::Next),
        Key::Media(MediaKey::Previous) => s.previous(),
        Key::Text(t) if t == " " => s.toggle(),
        Key::Escape => return s.back(),
        _ => return false,
    }
    true
}

impl App {
    fn layers(&self) -> usize { [self.open, self.sheet != Sheet::None, self.notice.is_some()].into_iter().filter(|x| *x).count() }

    /// Closes the topmost thing. False when there is nothing left to close.
    pub fn back(&mut self) -> bool {
        if self.sheet != Sheet::None { self.sheet = Sheet::None }
        else if self.open { self.open = false }
        else if matches!(self.page, Page::Album(_) | Page::Offline | Page::Export) { self.go(Page::Library) }
        else { return false }
        true
    }

    /// Updates the Now Playing panel after a new song, play, pause or a seek.
    #[cfg(target_os = "macos")]
    fn tell_system(&mut self) {
        let Some(song) = self.song() else { return };
        if self.playback.is_empty() { return }
        let playing = self.playback.is_playing() && !self.playback.is_loading();
        let (at, length, speed) = (self.playback.time(), self.playback.duration(), self.playback.speed());
        let known = self.told.as_ref().is_some_and(|(id, was, len, pace, then, when)| {
            let expected = then + if playing { when.elapsed().as_secs_f64() * speed } else { 0.0 };
            *id == song.id && *was == playing && *len == length && *pace == speed && (expected - at).abs() < 1.5
        });
        if known { return }
        nowplaying::show(song, at, length, playing, speed);
        self.told = Some((song.id.clone(), playing, length, speed, at, Instant::now()));
    }

    pub fn previous(&mut self) {
        // What counts is how long ago the song began, at any speed.
        self.change(Change::Prev { position_ms: (self.playback.time() / self.playback.speed() * 1000.0) as u64 });
    }
}

pub fn start() {
    #[cfg(windows)]
    rune::set_app_icon_resource(1);
    let spec = AppSpec {
        poll: Some(poll),
        on_key: Some(on_key),
        #[cfg(feature = "dev")]
        scenes: scenes::ALL,
        min_size: Some((360.0, 560.0)),
        ..AppSpec::without_init("acomusic", (1080.0, 760.0), view::root)
    };
    let app = rune::App::new(spec).titlebar(Titlebar::new(ui::TITLEBAR));
    let handle = app.handle();
    // On macOS the system hands over media keys itself, so taking them here too would act twice.
    #[cfg(target_os = "macos")]
    nowplaying::listen(&handle);
    // Closing the window leaves the music on. A Dock click brings it back, Cmd+Q quits.
    #[cfg(target_os = "macos")]
    let app = app.keep_running();
    #[cfg(not(target_os = "macos"))]
    let app = app.media_keys();
    #[cfg(feature = "drive")]
    let app = drive::attach(app, handle.clone());
    app.init(move || App::new(handle)).run();
}

rune::android_main!(start);

#[cfg(all(test, feature = "dev"))]
mod history_tests;

#[cfg(all(test, feature = "dev"))]
mod tests {
    use super::*;
    use crate::{core::{Source, Tune}, music::tests::stairs, scenes};
    use std::sync::{Mutex, MutexGuard};

    /// Only one test has an app at a time, because its data folder and settings are the whole program's. The folder goes with this.
    pub struct Alone(std::path::PathBuf, #[allow(dead_code)] MutexGuard<'static, ()>);

    impl Drop for Alone {
        fn drop(&mut self) { std::fs::remove_dir_all(&self.0).ok(); }
    }

    /// An app with its own data folder and no network.
    pub fn app(size: (f32, f32)) -> (App, Alone) {
        static ONE: Mutex<()> = Mutex::new(());
        let one = ONE.lock().unwrap_or_else(|broken| broken.into_inner());
        let data = std::env::temp_dir().join(format!("acomusic-test-{}", std::process::id()));
        // SAFETY: only here, one at a time, and always to the same values.
        unsafe {
            std::env::set_var("RUNE_DIRS_ROOT", &data);
            std::env::set_var("ACOMUSIC_OFFLINE", "1");
        }
        (App::new(rune::App::new(AppSpec::without_init("acomusic", size, view::root)).handle()), Alone(data, one))
    }

    /// Waits for the lyrics in view, which no frame asks for here.
    pub fn read(s: &mut App) -> Option<&Result<Lyrics, core::Trouble>> {
        for _ in 0..100 {
            let song = s.song().cloned().filter(|_| s.shows_lyrics());
            s.words.follow(song.as_ref());
            if song.is_none() || s.lyrics().is_some() { break }
            std::thread::sleep(Duration::from_millis(5));
        }
        s.lyrics()
    }

    fn stocked() -> (App, Alone) {
        let (mut s, one) = app((1080.0, 760.0));
        scenes::ALL.iter().find(|(name, _)| *name == "playing").unwrap().1(&mut s);
        (s, one)
    }

    /// The song's first piece arrived. Paused, because tests make no sound.
    fn arrives(s: &mut App) -> String {
        s.playback.on = false;
        s.play_sound(stairs(|all| all).0);
        s.playback.by()
    }

    #[test]
    fn every_way_to_another_song_keeps_pitch_speed_and_repeat() {
        let (mut s, _one) = stocked();
        let (album, songs) = (s.library.albums[0].id, s.library.queue.clone());
        s.change(Change::Repeat(Repeat::All));
        s.change(Change::Keep(songs.clone()));
        std::fs::create_dir_all(core::cover_file("x").parent().unwrap()).unwrap();
        std::fs::write(core::cover_file(&songs[3].id).with_extension("m4a"), "").unwrap();
        let ways = || [
            Change::PlayList(Source::Album(album), 1), Change::Next, Change::Prev { position_ms: 0 }, Change::Jump(2), Change::Ended,
            Change::Play { songs: songs[1..3].to_vec(), at: 1 }, Change::PlayList(Source::Offline, 0),
            // Nothing comes, so the song that is on this device plays instead.
            Change::Missing,
        ];
        let normal = if cfg!(windows) { "  ours" } else { "  system" };
        for (semitones, percent, player) in [(3, 125, "  ours"), (0, 150, "  ours"), (-2, 100, "  ours"), (0, 100, normal)] {
            s.change(Change::Tune(Tune { semitones, percent }));
            for way in ways() {
                let before = s.song().unwrap().id.clone();
                s.change(way);
                assert_ne!(s.song().unwrap().id, before);
                assert_eq!(arrives(&mut s), player, "at {semitones} and {percent}");
                let tune = s.playback.tune();
                assert!((tune.pitch.log2() * 12.0 - semitones as f64).abs() < 1e-9 && tune.speed == percent as f64 / 100.0, "{tune:?}");
                assert_eq!(s.playback.speed(), tune.speed);
                assert!(s.library.repeat == Repeat::All && s.playback.time() == 0.0);
            }
        }
    }

    #[test]
    fn lyrics_that_failed_come_with_the_sound() {
        let (mut s, _one) = stocked();
        (s.open, s.side) = (true, Side::Lyrics);
        s.words.source = |_| Err("no network".into());
        assert!(matches!(read(&mut s), Some(Err(_))));
        s.words.source = |_| Ok(Lyrics::default());
        assert!(matches!(read(&mut s), Some(Err(_))), "asked again by itself");
        arrives(&mut s);
        assert!(matches!(read(&mut s), Some(Ok(_))));
    }

    #[test]
    fn songs_that_are_refused_are_passed_over_in_every_new_queue() {
        let (mut s, _one) = stocked();
        let songs = s.library.queue[..3].to_vec();
        let refused = || core::Trouble { refused: true, ..core::Trouble::from("no") };
        for _ in 0..2 {
            s.change(Change::Play { songs: songs.clone(), at: 0 });
            for at in [1, 2, 2, 2] {
                s.stuck(refused());
                assert_eq!(s.library.at, Some(at));
            }
        }
    }
}

#[cfg(all(test, feature = "dev"))]
mod press_tests;
