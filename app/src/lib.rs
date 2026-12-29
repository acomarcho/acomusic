//! acomusic: a small YouTube Music client. Blood does the thinking, Rune does the drawing.

mod ab;
mod alarm;
mod core;
mod covers;
#[cfg(feature = "drive")]
mod drive;
mod found;
mod icons;
mod index;
mod library;
mod local;
mod music;
mod platform;
mod player;
mod remote;
mod roman;
mod saver;
#[cfg(any(feature = "dev", feature = "drive"))]
mod scenes;
mod seam;
mod sound;
mod track;
mod tray;
mod tune;
mod tuned;
mod ui;
mod updates;
mod view;
mod volume;
mod words;

use crate::core::{Album, Change, Kind, Library, Lyrics, Play, Repeat, Song};
use found::{Results, Visit};
use platform::{Playing, System};
use player::Playback;
use saver::Saver;
use roman::Roman;
use words::Words;
use rune::{AppHandle, AppSpec, FileDialogOptions, FileHandle, Image, ImageCache, Key, KeyEvent, TextEdit, Titlebar, Tx};
use std::{cell::RefCell, collections::{HashMap, HashSet}, io::Read, sync::Arc, time::{Duration, Instant}};

#[derive(Clone, Copy, PartialEq, Default)]
pub enum Page {
    #[default]
    Search,
    Library,
    Album(u64),
    /// The last of `App::visits`.
    Found,
    /// A folder of the user's own files, by its number.
    Folder(u64),
    /// The songs kept on this device.
    Offline,
    /// Pick the albums to export.
    Export,
    History,
    Settings,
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
    system: System,
    pub library: Library,
    pub page: Page,
    pub query: TextEdit,
    /// What was searched for, everything found so far by [`Kind`], and the kind in view.
    pub asked: String,
    pub results: [Results; 6],
    pub tab: Kind,
    /// The pages of YouTube someone went through, the one in view last, and the page they lead back to.
    pub visits: Vec<Visit>,
    root: Page,
    visit_id: u64,
    /// An album was opened from such a page, so back leads there.
    detour: bool,
    /// How far each page was scrolled, by [`App::place`]. Another one is in view since the last frame, so it goes there.
    pub scrolled: HashMap<String, f32>,
    turned: bool,
    /// So far that the name on top of it is out of sight.
    pub past: bool,
    /// A page was just opened. The second half of a double press must not reach what is on it.
    landed: bool,
    /// The page of a list that is on its way for the library, or was asked for last while nothing is for a moment.
    loading: Option<String>,
    resting: bool,
    /// Counts those, to tell which one a thread is about.
    turn: u64,
    /// How many tries in a row brought nothing, for any list.
    tries: usize,
    /// The pages that didn't come: how often, and when each is worth another try.
    late: HashMap<String, (usize, Instant)>,
    /// The missing songs of an album are asked for.
    pub filling: bool,
    /// The music ran out before the rest of its list came, and goes on with that.
    pub waiting: bool,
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
    pub roman: Roman,
    /// This play is in the history already.
    noted: bool,
    /// The app just started or the queue ended, so the next press of play is a new play for the history.
    stopped: bool,
    pub playback: Playback,
    pub saver: Saver,
    /// What is known of the folders that were opened, or play.
    pub folders: HashMap<u64, library::Inside>,
    /// The cover that was last taken out of a file, and the link to it once it is there.
    taken_out: (String, String),
    /// Where a finger is holding the position line, in seconds.
    pub drag: Option<f64>,
    /// The exact value being typed, and what it is for.
    pub typed: TextEdit,
    pub typing: Option<tune::Field>,
    /// What the box had in it before anyone typed.
    pub filled: String,
    /// The end of the loop that a finger holds, and the loop as it would be.
    pub pulled: Option<(ab::End, ab::Loop)>,
    pub volume: volume::Loudness,
    /// A short message that goes away by itself.
    pub notice: Option<(String, Instant)>,
    /// Where a press on it leads.
    pub leads: Option<Page>,
    pub updates: updates::Updates,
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
    /// The history search last run, so typing filters as you go.
    history_seen: String,
    pub tray: tray::Tray,
}

impl App {
    fn new(handle: AppHandle<App>, system: System) -> App {
        let dirs = rune::dirs::AppDirs::new("dev.acomusic.app");
        core::begin(dirs.as_ref().map(|d| d.data().to_path_buf()).unwrap_or_else(|| ".".into()), system);
        let (wake, look) = (handle.clone(), handle.clone());
        let look: rune::Waker = Arc::new(move || look.wake());
        let mut app = App {
            covers: covers::open(dirs.as_ref().map(|d| d.cache()), move || wake.update_if(|_, _| true)),
            handle,
            system,
            library: Library::default(),
            page: Page::default(),
            query: TextEdit::new(""),
            asked: String::new(),
            results: Default::default(),
            tab: Kind::default(),
            visits: vec![],
            root: Page::default(),
            visit_id: 0,
            detour: false,
            scrolled: HashMap::new(),
            turned: false,
            past: false,
            landed: false,
            loading: None,
            resting: false,
            turn: 0,
            tries: 0,
            late: HashMap::new(),
            filling: false,
            waiting: false,
            history_query: TextEdit::new(""),
            history: vec![],
            album_title: TextEdit::new(""),
            typed: TextEdit::new(""),
            typing: None,
            filled: String::new(),
            pulled: None,
            volume: Default::default(),
            picked: vec![],
            sheet: Sheet::None,
            open: false,
            side: Side::Cover,
            words: Words::new(look.clone()),
            roman: Roman::new(look),
            noted: true,
            stopped: true,
            playback: Playback::new(system),
            saver: Saver::default(),
            folders: HashMap::new(),
            taken_out: Default::default(),
            drag: None,
            notice: None,
            leads: None,
            updates: Default::default(),
            layers: 0,
            closing: None,
            sure: false,
            clearing: None,
            refused: 0,
            held: RefCell::default(),
            drawn: RefCell::default(),
            search_id: 0,
            tick: (0, None),
            history_seen: String::new(),
            tray: tray::Tray::new(system.bar()),
        };
        app.change(Change::Load);
        app.volume.now = app.library.volume;
        if system.has_volume() { app.playback.set_gain(app.volume.now.gain(), &app.handle) }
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
        let was = self.library.at;
        let (library, start) = core::apply(&change)?;
        // Nothing else can play. Going on would wake the saver before its time, on every try.
        if !start && matches!(change, Change::Missing) { return Ok(()) }
        self.library = library;
        // Back to the start of the same song keeps its loop.
        if start && !(matches!(change, Change::Prev { .. }) && self.library.at == was) { self.forget_loop() }
        // Another queue may have songs that do play.
        if matches!(change, Change::Play { .. } | Change::PlayList(..) | Change::Shuffle(_) | Change::PlayFound { .. } | Change::PlayFolder { .. } | Change::Jump(_)) { self.refused = 0 }
        let core::Tune { semitones, percent } = self.library.tune;
        self.playback.set_tune(acomusic_stretch::Tune { pitch: (semitones as f64 / 12.0).exp2(), speed: percent as f64 / 100.0 }, &self.handle);
        self.save_songs();
        self.follow_lists();
        self.waiting = !start && (self.waiting || matches!(change, Change::Next | Change::Ended));
        if start { self.start() }
        else if self.playback.is_empty() { self.playback.secs = self.song().map_or(0.0, |x| x.secs as f64) }
        // Another song may come next now.
        if self.playback.is_whole() { self.ready_next() }
        if self.waiting && self.library.at.is_some_and(|at| at + 1 < self.library.queue.len()) { return self.try_change(Change::Next) }
        self.waiting &= self.library.rest.is_some();
        Ok(())
    }

    pub fn say(&mut self, what: String) { self.say_as_is(ui::sentence(&what)) }

    /// For what starts with a title, which keeps its small letter.
    fn say_as_is(&mut self, what: String) {
        self.leads = None;
        self.notice = Some((what, Instant::now()));
        self.handle.wake();
    }

    /// A message that opens this page when it is pressed.
    fn say_and_lead(&mut self, what: String, page: Page) {
        self.say(what);
        self.leads = Some(page);
    }

    /// The message was pressed.
    pub fn press_notice(&mut self) {
        self.notice = None;
        if let Some(page) = self.leads.take() {
            (self.open, self.sheet) = (false, Sheet::None);
            self.go(page);
        }
    }

    /// Takes the message away when its time is over. True when it did.
    fn end_notice(&mut self, tx: &mut Tx) -> bool {
        let Some((_, since)) = &self.notice else { return false };
        if let Some(left) = NOTICE.checked_sub(since.elapsed()) {
            tx.wake_after(left);
            return false;
        }
        self.notice = None;
        // It went by itself, which is no press.
        self.layers = self.layers.saturating_sub(1);
        true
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
            self.waiting &= on;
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
        if page == self.root { self.visits.clear() }
        self.turned = true;
        self.past = false;
        self.detour = false;
        self.landed = matches!(page, Page::Album(_) | Page::Folder(_));
        self.open = false;
        self.sure = false;
        self.clearing = None;
        self.picked.clear();
        match page {
            Page::History => self.find_history(),
            Page::Album(id) => {
                let title = self.library.albums.iter().find(|a| a.id == id).map_or("", |a| &a.title);
                self.album_title = TextEdit::new(title);
                self.scrolled.remove(&self.place());
            }
            Page::Folder(id) => {
                self.scrolled.remove(&self.place());
                self.look_into(id, false);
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
        // The network is back, or was never needed.
        if let Some(Err(_)) = self.lyrics() { self.words.retry() }
        self.roman.retry();
        self.playback.start(sound, &self.handle);
        // One that may still fail doesn't count, or a queue of those would loop forever.
        if !self.playback.is_doubtful() { self.refused = 0 }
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

    pub fn is_kept(&self, id: &str) -> bool { self.library.kept_ids.contains(id) }

    /// Keeps these songs offline, or lets go of them when all of them are kept already.
    pub fn keep(&mut self, songs: Vec<Song>) {
        self.saver.again(&songs);
        if songs.iter().all(|x| self.is_kept(&x.id)) { self.change(Change::LetGo(songs.into_iter().map(|x| x.id).collect())) }
        else { self.change(Change::Keep(songs)) }
    }

    /// Goes on with the songs to keep that aren't there yet.
    fn save_songs(&mut self) {
        if self.saver.full { return }
        let missing = |x: &&Song| !self.library.saved.contains(&x.id) && !self.saver.refused.contains(&x.id);
        let todo: Vec<Song> = self.library.kept.iter().filter(missing).cloned().collect();
        self.system.show_saving(todo.len());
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
            self.system.show_saving(0);
        }
        self.say_as_is(format!("{}: {}", song.title, trouble.why));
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

    pub fn seek(&mut self, secs: f64) {
        self.waiting = false;
        self.playback.seek(secs, &self.handle)
    }

    /// Puts the current song in the history once enough of it was heard.
    fn note_play(&mut self) {
        // Before the sound is here, the position is only where someone put the line.
        if self.noted || !self.playback.has_sound() { return }
        let usual = NOTED * self.playback.speed();
        if self.playback.time() < self.playback.looped().map_or(usual, |l| l.noted(usual, self.playback.duration())) { return }
        self.noted = true;
        self.refused = 0;
        if let Err(trouble) = core::played() { return self.say(trouble.why) }
        if self.page == Page::History { self.find_history() }
    }

    fn play_from(&mut self, at: f64) {
        if let Some(song) = self.song().cloned() { self.playback.open(&song, self.file(&song.id), at, &self.handle) }
    }

    /// Someone wants to hear music, also while the rest of its list is still on its way.
    pub fn is_on(&self) -> bool { self.playback.is_on() || self.waiting }

    /// What a headset, a call or the lock screen asks for.
    pub fn pause(&mut self) {
        if self.playback.is_on() { self.toggle() }
        self.waiting = false;
    }

    /// Play or pause. After a restart nothing is loaded yet, so the first press loads the song. A song
    /// that broke off picks up where it was.
    pub fn toggle(&mut self) {
        let waited = std::mem::take(&mut self.waiting);
        if waited && !self.playback.is_on() { return }
        if std::mem::take(&mut self.stopped) { self.noted = false }
        if self.playback.has_failed() || self.playback.is_empty() { self.play_from(self.playback.time()) }
        else { self.playback.toggle(&self.handle) }
        if self.playback.is_on() { core::ask_again() }
    }

    /// Moves on when a song ends. The player calls this too, because no frames run while the app is
    /// hidden or the screen is off. True when there is something new to draw.
    pub fn follow_sound(&mut self) -> bool {
        self.note_play();
        self.playback.turn_back(&self.handle);
        if self.playback.ended() {
            // A loop has no end, and what comes after the song waits.
            if let Some(l) = self.playback.looped() { self.playback.on = true; self.seek(l.from) } else { self.change(Change::Ended) }
        }
        if self.playback.broke_off() {
            if self.playback.is_doubtful() { self.stuck(core::Trouble { refused: true, ..CANT_PLAY.into() }) }
            else { self.play_from(self.playback.time()) }
        }
        self.playback.watch(&self.handle);
        let news = self.playback.changed((self.waiting, self.has_next(), self.library.repeat));
        if news { self.tell_system() }
        news
    }

    /// Shows the song outside of the window too.
    fn tell_system(&mut self) {
        let cover = self.cover_link();
        let Some(song) = self.song() else {
            self.tell_friends(None);
            return;
        };
        let p = &self.playback;
        let now = Playing {
            song, cover, loaded: !p.is_empty() || self.waiting, on: self.is_on(), loading: p.is_loading() || !p.is_on() && self.waiting,
            at: p.time(), length: p.duration(), speed: p.speed(), next: self.has_next(), repeat: self.library.repeat, loops: p.looped().is_some(),
        };
        self.system.show_playing(&now);
        self.tell_friends(Some(&now).filter(|_| self.library.discord));
    }

    fn tell_friends(&self, now: Option<&Playing>) {
        if let Some(friends) = self.system.friends() { friends.show(now) }
    }

    /// Changes a setting, and with it what shows outside of the window.
    pub fn set(&mut self, change: Change) {
        self.change(change);
        self.tell_system();
    }

    pub fn show(&mut self, side: Side) { self.side = if self.side == side { Side::Cover } else { side } }

    fn shows_lyrics(&self) -> bool { self.open && self.side == Side::Lyrics }

    /// Keeps the lyrics in view those of the current song. True when some came in.
    fn follow_lyrics(&mut self, tx: &mut Tx) -> bool {
        let song = self.library.at.filter(|_| self.shows_lyrics()).and_then(|at| self.library.queue.get(at));
        let rush = self.playback.rush();
        if song.is_some() && !rush.is_zero() { tx.wake_after(rush) }
        let news = self.words.follow(song.filter(|_| rush.is_zero()));
        if news { self.roman.forget() }
        news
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
        self.picture(&song.art, Some(&song.id), size, scale)
    }

    /// The picture of an album, or of its first song when it has none or that doesn't come.
    pub fn album_art(&self, a: &Album, size: f32, scale: f32) -> Option<rune::Pixels> {
        let own = self.picture(&a.art, None, size, scale);
        if own.is_some() || self.held.borrow().get(&(a.art.clone(), pixels(size, scale))).is_some_and(|(image, _)| image.error().is_none()) { return own }
        a.songs.first().and_then(|x| self.art(x, size, scale))
    }

    /// The same for any link to a picture. `song` is the one it belongs to.
    pub fn picture(&self, url: &str, song: Option<&str>, size: f32, scale: f32) -> Option<rune::Pixels> {
        if url.is_empty() { return None }
        let px = pixels(size, scale);
        let key = (url.to_owned(), px);
        let mut held = self.held.borrow_mut();
        self.drawn.borrow_mut().insert(key.clone());
        // A cover that didn't download gets another chance, but not on every frame.
        if let Some((image, asked)) = held.get(&key) && image.error().is_some() && asked.elapsed() > RETRY {
            self.covers.evict(image.id());
            held.remove(&key);
        }
        let (image, _) = held.entry(key).or_insert_with(|| {
            let url = url.replace("=w544-h544", &format!("=w{px}-h{px}"));
            if let Some(file) = song.filter(|_| local::is_local(&url)).and_then(|id| self.file(id)) {
                return (covers::from_file(&self.covers, &url, px, move || file.cover()), Instant::now());
            }
            let file = song.filter(|id| self.library.saved.contains(*id)).map(core::cover_file);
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

/// Google resizes covers on request, so a list row doesn't download the big one.
/// Three sizes, so resizing the window doesn't download a new one at every step.
fn pixels(size: f32, scale: f32) -> u32 { match size * scale { 0.0..=160.0 => 160, 160.0..=384.0 => 384, _ => 544 } }

/// "1 album", "2 albums".
pub fn albums(count: usize) -> String { format!("{count} album{}", if count == 1 { "" } else { "s" }) }

/// The system's window for choosing an exported file.
fn album_file(title: &str) -> FileDialogOptions {
    // Android 9 doesn't know what a .json file is and calls it plain bytes.
    FileDialogOptions { title: title.into(), ..FileDialogOptions::new() }.filter("Albums", &["json", "application/octet-stream"])
}

/// No more of a chosen file is read, in case it is a film. The 5,000 songs a file may have take about 2 MB.
const IMPORT_MAX: u64 = 4 << 20;
const CANT_PLAY: &str = "can't play this kind of file";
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
    let mut news = s.follow_sound() | s.follow_lyrics(tx) | s.follow_roman(tx);
    if std::mem::take(&mut s.turned) && let Some(y) = s.scrolled.get(&s.place()) {
        tx.scroll_to_instant(s.viewport(), 0.0, *y);
    }
    // The first half of a double press may have closed what lay on top. The second must not reach what that covered.
    if s.layers() < s.layers || std::mem::take(&mut s.landed) {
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
    news |= s.end_notice(tx);
    news |= s.end_volume(tx);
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
    // Only while the lyrics show, so opening them counts as a new line and scrolls there.
    let line = if s.shows_lyrics() { s.line() } else { None };
    let tick = (s.playback.time() as u64, line);
    let moved = tick != s.tick;
    // Before the first line is sung, the song was started again.
    if tick.1 != s.tick.1 { tx.scroll_center(format!("line-{}", line.unwrap_or(0))) }
    s.tick = tick;
    s.layers = s.layers();
    news || moved
}

fn on_key(s: &mut App, e: &KeyEvent, _: &mut Tx) -> bool {
    match &e.key {
        Key::Media(key) => return s.media_key(*key),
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
        else if self.page == Page::Found && self.visits.len() > 1 {
            self.visits.pop();
            self.go(Page::Found);
        }
        else if self.page == Page::Found { self.go(self.root) }
        else if self.detour { self.go(Page::Found) }
        else if self.has_way_back() { self.go(Page::Library) }
        else { return false }
        true
    }

    /// The page in view was opened from another one.
    pub fn has_way_back(&self) -> bool { matches!(self.page, Page::Album(_) | Page::Folder(_) | Page::Found | Page::Offline | Page::Export) }

    pub fn previous(&mut self) {
        // What counts is how long ago the song began, at any speed.
        self.change(Change::Prev { position_ms: (self.playback.time() / self.playback.speed() * 1000.0) as u64 });
    }
}

pub fn start() {
    // A new version is asked for this before it takes the place of the old one, so it surely starts here.
    if std::env::args().nth(1).is_some_and(|x| x == "--version") { return println!("acomusic {}", updates::VERSION) }
    let system = System::default();
    if system.runs_already() { return }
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
    let app = system.attach(app, &handle);
    tray::start(&handle);
    updates::watch(handle.clone());
    #[cfg(feature = "drive")]
    let app = drive::attach(app, handle.clone());
    app.on_quit(|s: &mut App, _| s.save_volume()).init(move || App::new(handle, system)).run();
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
    pub fn app(size: (f32, f32)) -> (App, Alone) { app_on(System::default(), size) }

    pub fn app_on(system: System, size: (f32, f32)) -> (App, Alone) {
        static ONE: Mutex<()> = Mutex::new(());
        let one = ONE.lock().unwrap_or_else(|broken| broken.into_inner());
        let data = std::env::temp_dir().join(format!("acomusic-test-{}", std::process::id()));
        // SAFETY: only here, one at a time, and always to the same values.
        unsafe {
            std::env::set_var("RUNE_DIRS_ROOT", &data);
            std::env::set_var("ACOMUSIC_OFFLINE", "1");
        }
        (App::new(rune::App::new(AppSpec::without_init("acomusic", size, view::root)).handle(), system), Alone(data, one))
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
        stocked_on(System::default())
    }

    /// The same on a made-up system.
    pub fn stocked_on(system: System) -> (App, Alone) {
        let (mut s, one) = app_on(system, (1080.0, 760.0));
        scenes::ALL.iter().find(|(name, _)| *name == "playing").unwrap().1(&mut s);
        (s, one)
    }

    /// The song's first piece arrived. Paused, because tests make no sound.
    pub fn arrives(s: &mut App) -> String {
        s.playback.on = false;
        s.play_sound(stairs(|all| all).0);
        s.playback.by()
    }

    #[test]
    fn music_that_waits_for_its_list_goes_on_unless_someone_stopped_it() {
        let (mut s, _one) = stocked();
        let songs = s.library.queue.clone();
        let came = |s: &mut App| {
            s.change(Change::Arrived { at: "2".into(), songs: songs[1..2].to_vec(), next: None });
            s.library.at
        };
        let ways: [(fn(&mut App), usize); 4] = [(|_| {}, 1), (App::pause, 0), (App::toggle, 0), (|s| s.seek(5.0), 0)];
        for (stop, at) in ways {
            s.change(Change::PlayFound { id: "VLx".into(), songs: songs[..1].to_vec(), next: Some("2".into()), at: 0, mix: false });
            arrives(&mut s);
            s.change(Change::Ended);
            stop(&mut s);
            assert_eq!(came(&mut s), Some(at));
            assert_eq!(s.library.queue.len(), 2);
        }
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
        let normal = if s.system.habits().reads_youtube { "  system" } else { "  ours" };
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
    fn a_message_starts_with_a_capital_but_a_title_stays_as_it_is() {
        let (mut s, _one) = stocked();
        let words = |s: &App| s.notice.as_ref().unwrap().0.clone();
        s.stuck("can't reach YouTube".into());
        assert_eq!(words(&s), "Can't reach YouTube");
        let song = Song { title: "iPhone".into(), ..s.library.queue[0].clone() };
        s.not_saved(&song, "can't reach YouTube".into());
        assert_eq!(words(&s), "iPhone: can't reach YouTube");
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
mod player_tests;

#[cfg(all(test, feature = "dev"))]
mod press_tests;
