//! Playing. The Blood core fetches a song into a file piece by piece, and the system's own player
//! reads that file while it grows (see `sound.rs`). A saved song takes the same path with no fetching.

use crate::{App, core::{self, Song}, sound::{Reader, Sound}};
#[cfg(target_os = "macos")]
use crate::apple::Player;
#[cfg(not(target_os = "macos"))]
use rune::Player;
use rune::{AppHandle, PlayerState};
use std::{sync::{Arc, atomic::{AtomicU64, Ordering::Relaxed}}, time::{Duration, Instant}};

/// Songs skipped faster than this are never asked for.
const SKIM: Duration = Duration::from_millis(400);
/// Tries before the music is paused, about five minutes. Much later it would only startle, and a phone
/// that waits to play can't sleep.
const PATIENCE: usize = match option_env!("ACOMUSIC_PATIENCE") {
    // Test builds don't have five minutes.
    Some(tries) => match usize::from_str_radix(tries, 10) { Ok(tries) => tries, Err(_) => panic!("a number") },
    None => 30,
};

/// The pause after so many tries that brought nothing.
pub fn wait(tries: usize) -> Duration {
    Duration::from_secs(match tries { 0 => 1, 1 => 3, 2..PATIENCE => 10, _ => 60 })
}

/// A song whose player breaks off again this soon stays broken until someone presses the button.
const REPAIR: Duration = Duration::from_secs(30);

/// The system's player, and the reader to let go before it. A player that waits for bytes can't close.
struct Deck { player: Player, reader: Arc<Reader> }

impl Drop for Deck {
    fn drop(&mut self) {
        self.player.pause();
        self.reader.close();
    }
}

#[derive(Default)]
pub struct Playback {
    deck: Option<Deck>,
    /// The file behind `deck`.
    sound: Option<Arc<Sound>>,
    /// The song in `deck`, or the one being loaded.
    song: String,
    /// Counts opened songs, so a slow answer for an old song is ignored.
    id: Arc<AtomicU64>,
    /// Counts presses of play, which end a wait for the network.
    presses: Arc<AtomicU64>,
    /// The next song, being fetched or already here.
    warmed: String,
    /// Counts next songs, so only the latest is being fetched.
    warms: Arc<AtomicU64>,
    opened: Option<Instant>,
    repaired: Option<Instant>,
    loading: bool,
    failed: bool,
    /// Whether the user wants sound right now, which can change while the song is still loading.
    pub on: bool,
    /// The song reached its end and its player is gone.
    over: bool,
    /// Where to start once there is a player.
    from: f64,
    /// Length of the current song as YouTube lists it, until the player knows better.
    pub secs: f64,
    /// Counts jumps, which the lock screen has to hear about.
    jumps: u64,
    seen: (u64, u64, bool, bool, bool, bool),
    /// The position at the last change, and when that was.
    told: Option<(f64, Instant)>,
}

impl Playback {
    /// Plays `song` from `at` seconds in. A song that is already loaded only jumps there.
    pub fn open(&mut self, song: &Song, at: f64, handle: &AppHandle<App>) {
        if self.song == song.id && self.deck.is_some() && !self.has_failed() {
            self.on = true;
            self.presses.fetch_add(1, Relaxed);
            self.seek(at, handle);
            if let Some(d) = &self.deck { d.player.play() }
            return;
        }
        self.deck = None;
        self.sound = None;
        self.warmed.clear();
        self.warms.fetch_add(1, Relaxed);
        let id = self.id.fetch_add(1, Relaxed) + 1;
        // Skipping through ten songs would ask YouTube for all ten, and too many questions get us blocked.
        let hurried = self.opened.replace(Instant::now()).is_some_and(|last| last.elapsed() < SKIM);
        self.song = song.id.clone();
        self.loading = true;
        self.failed = false;
        self.on = true;
        self.over = false;
        self.from = at;
        self.secs = song.secs as f64;
        let wanted = Wanted { latest: self.id.clone(), id, presses: self.presses.clone() };
        let (song, handle) = (song.id.clone(), handle.clone());
        std::thread::spawn(move || {
            if hurried { std::thread::sleep(SKIM) }
            get(&song, &wanted, &handle);
        });
    }

    /// The first piece of the song being loaded is here.
    pub fn start(&mut self, sound: Arc<Sound>, handle: &AppHandle<App>) {
        self.loading = false;
        self.put_on(&sound, handle);
        self.sound = Some(sound);
    }

    pub fn fail(&mut self) {
        self.loading = false;
        self.failed = true;
    }

    /// All of the current song is here.
    pub fn is_whole(&self) -> bool { self.sound.as_ref().is_some_and(|s| s.part() >= 1.0) }

    /// Fetches the song that comes next, so it starts at once even if the network is gone by then.
    pub fn warm(&mut self, song: String) {
        if self.warmed == song { return }
        self.warmed.clone_from(&song);
        let id = self.warms.fetch_add(1, Relaxed) + 1;
        let wanted = Wanted { latest: self.warms.clone(), id, presses: self.presses.clone() };
        std::thread::spawn(move || {
            // Clearing out the queue makes many songs the next one for a moment.
            std::thread::sleep(SKIM);
            let mut tries = 0;
            while wanted.still() {
                let presses = wanted.presses.load(Relaxed);
                match core::piece(&song) {
                    Ok(piece) if piece.have < piece.bytes => tries = 0,
                    Err(t) if !t.full && !t.refused => wanted.pause(&mut tries, presses),
                    _ => break,
                }
            }
        });
    }

    /// A new player on the file, at `from`.
    fn put_on(&mut self, sound: &Arc<Sound>, handle: &AppHandle<App>) {
        self.deck = None;
        let reader = Reader::new(sound.clone());
        let news = handle.clone();
        let news = Arc::new(move || news.update_if(|s: &mut App, _| s.follow_sound()));
        #[cfg(target_os = "macos")]
        let Some(player) = crate::playlist::link(&reader).and_then(|link| Player::new(&link, news)) else {
            self.failed = true;
            return;
        };
        #[cfg(not(target_os = "macos"))]
        let player = Player::audio(reader.source());
        #[cfg(not(target_os = "macos"))]
        player.set_waker(news);
        #[cfg(feature = "drive")]
        player.set_volume(0.0);
        if self.from > 0.0 { player.seek(self.from) }
        if self.on { player.play() }
        self.deck = Some(Deck { player, reader });
        self.over = false;
    }

    fn state(&self) -> Option<PlayerState> {
        self.deck.as_ref().map(|d| d.player.state())
    }

    pub fn is_empty(&self) -> bool {
        self.deck.is_none() && !self.loading && !self.over
    }

    pub fn is_playing(&self) -> bool {
        self.deck.as_ref().is_some_and(|d| d.player.is_playing())
    }

    pub fn is_loading(&self) -> bool {
        self.loading || matches!(self.state(), Some(PlayerState::Loading)) || self.is_starved()
    }

    /// The music has caught up with what is here of the song.
    fn is_starved(&self) -> bool {
        self.sound.as_ref().is_some_and(|s| s.part() < 1.0 && s.part() * self.duration() < self.time() + 0.5)
    }

    pub fn has_failed(&self) -> bool {
        self.failed || matches!(self.state(), Some(PlayerState::Failed(_)))
    }

    #[cfg(feature = "drive")]
    pub fn failure(&self) -> Option<String> {
        if let Some(PlayerState::Failed(why)) = self.state() { Some(why) } else { None }
    }

    /// True once when the system's player gave up on a song that was playing. Another player usually works.
    pub fn broke_off(&mut self) -> bool {
        if !self.on || !matches!(self.state(), Some(PlayerState::Failed(_))) { return false }
        if self.repaired.is_some_and(|last| last.elapsed() < REPAIR) { return false }
        self.repaired = Some(Instant::now());
        true
    }

    /// The song played to its end, and nothing has started since.
    pub fn at_end(&self) -> bool { self.over }

    /// True once each time a song reaches its end. Its player goes, because Rune's Android player keeps
    /// a processor core busy after the end (rune#11948) and can report the same end again after a jump (rune#11947).
    pub fn ended(&mut self) -> bool {
        if !matches!(self.state(), Some(PlayerState::Ended)) { return false }
        self.secs = self.duration();
        self.from = self.secs;
        self.on = false;
        self.over = true;
        self.deck = None;
        true
    }

    /// Playing, or will be once it has loaded.
    pub fn is_on(&self) -> bool {
        self.is_playing() || self.loading && self.on
    }

    pub fn toggle(&mut self, handle: &AppHandle<App>) {
        self.on = !self.is_on();
        if self.on { self.presses.fetch_add(1, Relaxed); }
        if self.over { return self.seek(0.0, handle) }
        if self.on { self.resume(handle) } else if let Some(d) = &self.deck { d.player.pause() }
    }

    /// Plays on from where it is. While Rune's Android player waits for bytes, play makes it forget a jump
    /// and tell the old position, so then a successor starts there.
    fn resume(&mut self, handle: &AppHandle<App>) {
        if self.is_starved() { return self.seek(self.time(), handle) }
        if let Some(d) = &self.deck { d.player.play() }
    }

    /// Nothing came for minutes. Pauses, unless there is still music left to hear.
    fn rest(&mut self) {
        if self.deck.is_some() && !self.is_starved() { return }
        self.on = false;
        if let Some(d) = &self.deck { d.player.pause() }
    }

    /// Rune pauses every player when an Android app leaves the screen. Music plays on.
    pub fn keep_on(&mut self, handle: &AppHandle<App>) {
        if cfg!(target_os = "android") && self.on && !self.has_failed()
            && let Some(d) = &self.deck && !d.player.is_playing() {
            // Rune skips a play that changes nothing, and it doesn't count its own pause as a change.
            d.player.pause();
            self.resume(handle);
        }
    }

    pub fn time(&self) -> f64 {
        self.deck.as_ref().map_or(self.from, |d| d.player.time())
    }

    pub fn duration(&self) -> f64 {
        self.deck.as_ref().and_then(|d| d.player.duration()).filter(|told| *told > 0.0).unwrap_or(self.secs)
    }

    pub fn seek(&mut self, secs: f64, handle: &AppHandle<App>) {
        self.jumps += 1;
        self.from = secs;
        // Rune's Android player doesn't hear about a jump while it waits for bytes, so it gets a successor.
        if (self.over || self.is_starved()) && let Some(sound) = self.sound.clone() { self.put_on(&sound, handle) }
        else if let Some(d) = &self.deck { d.player.seek(secs) }
    }

    /// True once after the song, playing, loading or failing changes, a jump, or when the position isn't
    /// where a clock running since then would be. Rune's Android player tells an old one right after play.
    pub fn changed(&mut self) -> bool {
        let now = (self.id.load(Relaxed), self.jumps, self.is_on(), self.is_playing(), self.is_loading(), self.has_failed());
        let runs = self.is_playing() && !self.is_loading();
        let at = self.time();
        let astray = self.told.is_none_or(|(told, when)| {
            (told + if runs { when.elapsed().as_secs_f64() } else { 0.0 } - at).abs() > 1.5
        });
        if self.seen == now && !astray { return false }
        self.seen = now;
        self.told = Some((at, Instant::now()));
        true
    }
}

/// Whether the song a thread is fetching for is still the one that plays.
#[derive(Clone)]
struct Wanted { latest: Arc<AtomicU64>, id: u64, presses: Arc<AtomicU64> }

impl Wanted {
    fn still(&self) -> bool { self.latest.load(Relaxed) == self.id }

    /// Waits before the next try, unless the song is skipped meanwhile. A press of play since `presses`
    /// starts over.
    fn pause(&self, tries: &mut usize, presses: u64) {
        let until = Instant::now() + wait(*tries);
        *tries += 1;
        while self.still() && Instant::now() < until {
            if self.presses.load(Relaxed) != presses { *tries = 0; return }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

/// Changes the app, unless the song was skipped meanwhile.
fn tell(wanted: &Wanted, handle: &AppHandle<App>, act: impl FnOnce(&mut App) + Send + 'static) {
    let wanted = wanted.clone();
    handle.update_if(move |s, _| {
        let still = wanted.still();
        if still {
            act(s);
            // Android's lock screen hears of it even when no frames run.
            s.follow_sound();
        }
        still
    });
}

/// Fetches the whole song. It starts to play after the first piece.
fn get(song: &str, wanted: &Wanted, handle: &AppHandle<App>) {
    let mut sound: Option<Arc<Sound>> = None;
    let mut tries = 0;
    while wanted.still() {
        let presses = wanted.presses.load(Relaxed);
        let piece = match core::piece(song) {
            Ok(piece) => piece,
            // A lost network is only a wait, so an album plays on after a tunnel.
            Err(t) if !t.full && !t.refused => {
                if tries == 1 && sound.is_none() { tell(wanted, handle, |s| s.say(t.why)) }
                if tries > 0 { tell(wanted, handle, App::no_network) }
                wanted.pause(&mut tries, presses);
                let enough = tries >= PATIENCE;
                // Also so the lock screen hears that the music waits for bytes.
                tell(wanted, handle, move |s| if enough && s.playback.presses.load(Relaxed) == presses { s.playback.rest() });
                continue;
            }
            Err(t) => return tell(wanted, handle, move |s| s.stuck(t)),
        };
        match &sound {
            Some(sound) => {
                if !sound.grow(&piece) { return tell(wanted, handle, App::play_other_file) }
                // A wait may be over, and the lock screen draws no frames to notice.
                tell(wanted, handle, |_| ());
            }
            None => match Sound::open(&piece) {
                Ok(new) => {
                    sound = Some(new.clone());
                    tell(wanted, handle, |s| s.play_sound(new));
                }
                Err(why) => return tell(wanted, handle, move |s| s.stuck(why.into())),
            },
        }
        tries = 0;
        if piece.have == piece.bytes { return tell(wanted, handle, App::ready_next) }
    }
}
