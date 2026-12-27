//! Playing. The Blood core fetches a song into a file piece by piece, and the system's own player
//! reads that file while it grows (see `sound.rs`). A saved song takes the same path with no fetching.
//! At another pitch or speed our own player takes over (see `tuned.rs`), or always where the system's can't read
//! YouTube's files. What else differs between systems is in `platform.rs`.

use crate::{App, core::{self, Repeat, Song, Trouble}, hang::{self, Alarm, Hang}, local::{self, Local}, music, platform::{News, Player, System}, sound::{Reader, Sound}, tuned::{NORMAL, Tuned}};
use acomusic_stretch::Tune;
use rune::{AppHandle, PlayerState};
use std::{sync::{Arc, atomic::{AtomicU64, Ordering::Relaxed}}, time::{Duration, Instant, SystemTime}};

/// Songs skipped faster than this are never asked for.
const SKIM: Duration = Duration::from_millis(400);
/// Tries before the music is paused, about five minutes. Much later it would only startle, and a phone
/// that waits to play can't sleep.
pub const PATIENCE: usize = match option_env!("ACOMUSIC_PATIENCE") {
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

/// A player with the song in it, and the reader to let go before it. A player that waits for bytes can't close.
struct Deck { system: System, player: Kind, reader: Arc<Reader> }

enum Kind { Plain(Box<dyn Player>), Tuned(Tuned) }
use Kind::{Plain, Tuned as Own};

/// How loud a scripted run plays, out of 1.
#[cfg(feature = "drive")]
pub use crate::drive::loud as drive_loud;
#[cfg(not(feature = "drive"))]
pub fn drive_loud() -> f32 { 1.0 }

impl Deck {
    fn new(system: System, sound: &Arc<Sound>, tuned: bool, news: News) -> Option<Deck> {
        let reader = Reader::new(sound.clone());
        let player = if tuned { Own(Tuned::new(system, &reader, news)?) } else { Plain(system.player(&reader, news)?) };
        let mut deck = Deck { system, player, reader };
        deck.set_volume(1.0);
        Some(deck)
    }

    fn it(&self) -> &dyn Player { match &self.player { Plain(p) => &**p, Own(p) => p } }
    fn it_mut(&mut self) -> &mut dyn Player { match &mut self.player { Plain(p) => &mut **p, Own(p) => p } }
    fn play(&mut self) { self.it_mut().play() }
    fn pause(&mut self) { self.it_mut().pause() }
    fn seek(&mut self, secs: f64) { self.it_mut().seek(secs) }
    fn time(&self) -> f64 { self.it().time() }
    fn state(&self) -> PlayerState { self.it().state() }
    fn is_playing(&self) -> bool { self.it().is_playing() }
    fn duration(&self) -> Option<f64> { self.it().duration() }
    fn is_tuned(&self) -> bool { matches!(self.player, Own(_)) }

    fn set_volume(&mut self, volume: f32) {
        match &mut self.player {
            Plain(p) => p.set_volume(if cfg!(feature = "drive") { volume * drive_loud() } else { volume }),
            Own(p) => p.set_volume(volume),
        }
    }

    /// The place that is heard.
    fn heard(&self) -> f64 { self.time() - if self.is_tuned() { 0.0 } else { self.system.lag() } }
}

impl Drop for Deck {
    fn drop(&mut self) {
        self.pause();
        self.reader.close();
    }
}

/// The player that takes over. It starts silently, gets in step, and then one fades into the other.
struct Next {
    deck: Deck,
    began: Instant,
    apart: Vec<f64>,
    fades: bool,
    /// Its place when the fade was due.
    from: f64,
}

/// Back at normal pitch and speed for this long, the system's player takes over again. Dragging a slider
/// passes there too.
const CALM: Duration = Duration::from_secs(1);
/// How far ahead the other player starts, in seconds, because starting takes a moment.
const LEAD: f64 = 0.15;
/// The system's player jumps again when it is further away than this. Ours plays a bit faster or slower to make up for
/// less, which takes 1.7 s from here.
const FAR: f64 = 0.05;
/// Not in step by now, so it changes at once, with a short gap.
const GIVE_UP: Duration = Duration::from_secs(12);

/// What the system shows beside the song: waiting for more songs, there is a next one, and repeat.
type Around = (bool, bool, Repeat);

#[derive(Default)]
pub struct Playback {
    system: System,
    deck: Option<Deck>,
    next: Option<Next>,
    /// The two are trading places, and a thread watches over it.
    trades: bool,
    /// What `LEAD` turned out to be wrong by for the system's player.
    lead: f64,
    tune: Option<Tune>,
    /// The latest change of it.
    tuned: Option<Instant>,
    /// The file behind `deck`.
    sound: Option<Arc<Sound>>,
    /// For a file of the user's own, whether we can decode it. Then our player plays it on every system.
    ours: Option<bool>,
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
    /// The song was opened so soon after the one before that nothing is asked about it for a moment.
    hurried: bool,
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
    seen: (u64, u64, bool, bool, bool, bool, f64, f64, Around),
    /// The position at the last change, and when that was. By the clock on the wall, which goes on while the computer sleeps.
    told: Option<(f64, SystemTime)>,
    hang: Hang,
    /// Rings when `watch` wants to look again.
    alarm: Option<Alarm>,
}

impl Playback {
    pub fn new(system: System) -> Playback { Playback { system, ..Playback::default() } }

    /// Plays `song` from `at` seconds in. A song that is already loaded only jumps there. `file` is where one of the user's
    /// own is.
    pub fn open(&mut self, song: &Song, file: Option<Local>, at: f64, handle: &AppHandle<App>) {
        if self.song == song.id && self.deck.is_some() && !self.has_failed() {
            self.on = true;
            self.presses.fetch_add(1, Relaxed);
            self.seek(at, handle);
            if let Some(d) = &mut self.deck { d.play() }
            return;
        }
        self.next = None;
        self.deck = None;
        self.sound = None;
        self.ours = None;
        self.warmed.clear();
        self.warms.fetch_add(1, Relaxed);
        let id = self.id.fetch_add(1, Relaxed) + 1;
        // Skipping through ten songs would ask YouTube for all ten, and too many questions get us blocked.
        let hurried = self.opened.replace(Instant::now()).is_some_and(|last| last.elapsed() < SKIM);
        self.hurried = hurried;
        // Another song's player may break off too.
        if self.song != song.id { self.repaired = None }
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
            if local::is_local(&song) {
                // Each one is read as a whole.
                if hurried { std::thread::sleep(SKIM) }
                if wanted.still() { open_file(file, &wanted, &handle) }
                return;
            }
            // One that is here asks nobody, so it starts at once.
            if hurried && !core::cover_file(&song).with_extension("m4a").exists() { std::thread::sleep(SKIM) }
            get(&song, &wanted, &handle);
        });
    }

    /// How long the current song has to stay before anyone is asked about it.
    pub fn rush(&self) -> Duration {
        self.opened.filter(|_| self.hurried).map_or(Duration::ZERO, |at| SKIM.saturating_sub(at.elapsed()))
    }

    /// The first piece of the song being loaded is here.
    pub fn start(&mut self, sound: Arc<Sound>, handle: &AppHandle<App>) {
        self.loading = false;
        self.ours = sound.is_local().then(|| music::File::read(&Reader::new(sound.clone())).is_some());
        self.sound = Some(sound.clone());
        self.put_on(&sound, handle);
    }

    pub fn fail(&mut self) {
        self.loading = false;
        self.failed = true;
    }

    /// All of the current song is here.
    pub fn is_whole(&self) -> bool { self.sound.as_ref().is_some_and(|s| s.part() >= 1.0) }

    /// Fetches the song that comes next, so it starts at once even if the network is gone by then.
    pub fn warm(&mut self, song: String) {
        if self.warmed == song || local::is_local(&song) { return }
        self.warmed.clone_from(&song);
        let id = self.warms.fetch_add(1, Relaxed) + 1;
        let wanted = Wanted { latest: self.warms.clone(), id, presses: self.presses.clone() };
        std::thread::spawn(move || {
            // Clearing out the queue makes many songs the next one for a moment.
            std::thread::sleep(SKIM);
            let mut tries = 0;
            while wanted.still() {
                let presses = wanted.presses.load(Relaxed);
                match core::piece(&song, false) {
                    Ok(piece) if piece.have < piece.bytes => tries = 0,
                    Err(t) if !t.full && !t.refused => wanted.pause(&mut tries, presses),
                    _ => break,
                }
            }
        });
    }

    /// A new player on the file, at `from`.
    fn put_on(&mut self, sound: &Arc<Sound>, handle: &AppHandle<App>) {
        self.next = None;
        self.deck = None;
        let tuned = self.wants_tuned();
        // Ours doesn't know every kind of file, and any sound is better than none.
        let deck = Deck::new(self.system, sound, tuned, news(handle)).or_else(|| Deck::new(self.system, sound, false, news(handle)));
        let Some(mut deck) = deck else {
            self.failed = true;
            return;
        };
        if let Own(p) = &mut deck.player { p.set_tune(self.tune()) }
        if self.from > 0.0 { deck.seek(self.from) }
        if self.on { deck.play() }
        self.deck = Some(deck);
        self.over = false;
    }

    /// Pitch and speed of the music.
    pub fn tune(&self) -> Tune { self.tune.unwrap_or(NORMAL) }
    /// How fast the place in the song moves on right now.
    pub fn speed(&self) -> f64 { if self.deck.as_ref().is_some_and(|d| !d.is_tuned()) { 1.0 } else { self.tune().speed } }
    fn wants_tuned(&self) -> bool { self.ours.unwrap_or(self.tune() != NORMAL || !self.system.habits().reads_youtube) }

    /// The player in use can't do what is wanted, or does more than that.
    fn is_misfit(&self) -> bool { self.deck.as_ref().is_some_and(|d| d.is_tuned() != self.wants_tuned()) }

    pub fn set_tune(&mut self, tune: Tune, handle: &AppHandle<App>) {
        if self.tune() == tune { return }
        self.tune = Some(tune);
        self.tuned = Some(Instant::now());
        if let Some(Deck { player: Own(p), .. }) = &mut self.deck { p.set_tune(tune) }
        // One that is still getting in step stays at normal speed for that.
        if let Some(Next { deck: Deck { player: Own(p), .. }, fades: true, .. }) = &mut self.next { p.set_tune(tune) }
        if !self.is_misfit() || std::mem::replace(&mut self.trades, true) { return }
        let handle = handle.clone();
        std::thread::spawn(move || {
            let (tell, told) = std::sync::mpsc::channel();
            loop {
                let (tell, app) = (tell.clone(), handle.clone());
                handle.update_if(move |s, _| {
                    let before = s.playback.speed();
                    let wait = s.playback.trade(&app);
                    s.playback.trades = wait.is_some();
                    // Nobody watched the end while two players were at it.
                    if wait.is_none() { s.playback.watch(&app) }
                    tell.send(wait).ok();
                    s.playback.speed() != before && s.follow_sound()
                });
                match told.recv() { Ok(Some(wait)) => std::thread::sleep(wait), _ => return }
            }
        });
    }

    /// One step of changing players while the music goes on. Tells how long until the next one.
    fn trade(&mut self, handle: &AppHandle<App>) -> Option<Duration> {
        const SOON: Option<Duration> = Some(Duration::from_millis(10));
        let (misfit, wants_tuned, tune, habits) = (self.is_misfit(), self.wants_tuned(), self.tune(), self.system.habits());
        if !misfit && !self.next.as_ref().is_some_and(|n| n.fades) || !self.is_playing() {
            self.alone();
            return None;
        }
        if self.is_loading() {
            // No sound to keep going.
            self.seek(self.time(), handle);
            return None;
        }
        let (deck, sound) = (self.deck.as_mut()?, self.sound.as_ref()?);
        let Some(next) = &mut self.next else {
            if !wants_tuned && self.tuned.is_some_and(|t| t.elapsed() < CALM) { return Some(CALM / 4) }
            let mut new = Deck::new(self.system, sound, wants_tuned, news(handle))?;
            new.set_volume(0.0);
            new.seek(deck.time() + LEAD + if wants_tuned { 0.0 } else { self.lead });
            new.play();
            self.next = Some(Next { deck: new, began: Instant::now(), apart: vec![], fades: false, from: 0.0 });
            return SOON;
        };
        let joins = next.deck.is_tuned();
        let (heard, there, state) = (deck.heard(), next.deck.heard(), next.deck.state());
        // Rune pauses its players when an Android app leaves the screen, and any can fail.
        if !next.deck.is_playing() || matches!(state, PlayerState::Failed(_)) {
            self.alone();
            return Some(CALM);
        }
        let (own, plain) = if joins { (&mut next.deck, deck) } else { (deck, &mut next.deck) };
        let Own(own) = &mut own.player else { return None };
        if next.fades {
            let loud = own.volume();
            // Not before the system's player took its volume, or both are quiet for a moment.
            if !joins && there != next.from { own.set_volume(0.0) }
            // One that is slow to take it is asked early for coming in.
            plain.set_volume(if habits.slow_volume && !joins { 1.0 } else { 1.0 - loud });
            if loud == if joins { 1.0 } else { 0.0 } { self.deck = self.next.take().map(|n| n.deck) }
            return SOON;
        }
        if next.began.elapsed() > GIVE_UP {
            self.seek(self.time(), handle);
            return None;
        }
        if state != PlayerState::Playing || !own.is_steady() { return SOON }
        // How far the system's player is ahead of ours.
        next.apart.push(if joins { heard - there } else { there - heard });
        if next.apart.len() < habits.looks { return SOON }
        let apart = std::mem::take(&mut next.apart);
        let (low, high) = apart.iter().fold((f64::MAX, f64::MIN), |(low, high), x| (low.min(*x), high.max(*x)));
        // One that hasn't really started stands still, and the distance grows.
        if high - low > habits.wobble { return SOON }
        if !joins && high.abs() > FAR {
            self.lead -= high;
            plain.seek(own.time() + LEAD + self.lead);
            return SOON;
        }
        if high.abs() > habits.close { own.shift(high); return SOON }
        #[cfg(feature = "drive")]
        eprintln!("changing players at {heard:.3}, {:.1} ms apart, after {:.2} s", high * 1000.0, next.began.elapsed().as_secs_f64());
        (next.fades, next.from) = (true, there);
        if joins {
            own.set_tune(tune);
            own.set_volume(1.0);
        }
        SOON
    }

    fn state(&self) -> Option<PlayerState> {
        self.deck.as_ref().map(|d| d.state())
    }

    pub fn is_empty(&self) -> bool {
        self.deck.is_none() && !self.loading && !self.over
    }

    /// It isn't sure that anything can play the current song: one of the user's own files, that we can't decode.
    pub fn is_doubtful(&self) -> bool { self.ours == Some(false) }

    pub fn has_sound(&self) -> bool { self.deck.is_some() }

    pub fn is_playing(&self) -> bool {
        self.deck.as_ref().is_some_and(|d| d.is_playing())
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

    /// Who makes the sound, for the log of a test.
    #[cfg(any(feature = "drive", test))]
    pub fn by(&self) -> String {
        let name = |d: &Deck| if d.is_tuned() { "ours" } else { "system" };
        format!("  {}{}", self.deck.as_ref().map_or("nobody", name), self.next.as_ref().map_or(String::new(), |n| format!(" to {}", name(&n.deck))))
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
        let ended = matches!(self.state(), Some(PlayerState::Ended));
        if ended { self.finish() }
        ended
    }

    pub fn finish(&mut self) {
        self.secs = self.duration();
        self.from = self.secs;
        self.on = false;
        self.over = true;
        self.next = None;
        self.deck = None;
    }

    /// Playing, or will be once it has loaded.
    pub fn is_on(&self) -> bool {
        self.is_playing() || self.loading && self.on
    }

    /// The sound comes from a system's player that may hang, out of a file that is all here, so it has no reason to stand still.
    fn must_move(&self) -> bool {
        self.system.habits().hangs && self.on && self.is_playing() && !self.is_loading() && self.is_whole()
            && self.next.is_none() && self.deck.as_ref().is_some_and(|d| !d.is_tuned())
    }

    /// True once when a song hangs just before its end, which then counts as its end.
    /// `held` is while a finger is on the position line. The song then waits for where the finger lets go.
    pub fn hung(&mut self, held: bool) -> bool {
        let hung = self.hangs(held);
        if hung { self.finish() }
        hung
    }

    fn hangs(&mut self, held: bool) -> bool {
        if held || !self.must_move() { self.hang.forget(); return false }
        let at = self.time();
        self.hang.look(at, self.duration() - at, Instant::now())
    }

    /// Looks again when the song should be over. No frames run while the screen is off, and a song that hangs makes no news.
    pub fn watch(&mut self, handle: &AppHandle<App>) {
        if !self.must_move() { return }
        let wait = hang::next_look(self.duration() - self.time());
        self.alarm.get_or_insert_with(|| {
            let handle = handle.clone();
            Alarm::new(move || handle.update_if(|s: &mut App, _| s.follow_sound()))
        }).set(Instant::now() + wait);
    }

    pub fn toggle(&mut self, handle: &AppHandle<App>) {
        self.on = !self.is_on();
        if self.on { self.presses.fetch_add(1, Relaxed); }
        if self.over { return self.seek(0.0, handle) }
        if self.on { return self.resume(handle) }
        self.alone();
        if let Some(d) = &mut self.deck { d.pause() }
    }

    /// Ends a change of players. The next play or jump makes up for it.
    fn alone(&mut self) {
        if self.next.take().is_some() && let Some(d) = &mut self.deck { d.set_volume(1.0) }
    }

    /// Plays on from where it is. While Rune's Android player waits for bytes, play makes it forget a jump
    /// and tell the old position, so then a successor starts there.
    fn resume(&mut self, handle: &AppHandle<App>) {
        if self.is_starved() || self.is_misfit() { return self.seek(self.time(), handle) }
        if let Some(d) = &mut self.deck { d.play() }
    }

    /// Nothing came for minutes. Pauses, unless there is still music left to hear.
    fn rest(&mut self) {
        if self.deck.is_some() && !self.is_starved() { return }
        self.on = false;
        if let Some(d) = &mut self.deck { d.pause() }
    }

    /// Music plays on when the app leaves the screen, also where that pauses the system's player.
    pub fn keep_on(&mut self, handle: &AppHandle<App>) {
        if self.system.habits().stops_when_hidden && self.on && !self.has_failed()
            && let Some(d) = &mut self.deck && !d.is_playing() {
            // Rune skips a play that changes nothing, and it doesn't count its own pause as a change.
            d.pause();
            self.resume(handle);
        }
    }

    pub fn time(&self) -> f64 {
        self.deck.as_ref().map_or(self.from, |d| d.time())
    }

    pub fn duration(&self) -> f64 {
        self.deck.as_ref().and_then(Deck::duration).filter(|told| *told > 0.0).unwrap_or(self.secs)
    }

    pub fn seek(&mut self, secs: f64, handle: &AppHandle<App>) {
        self.jumps += 1;
        self.from = secs;
        self.alone();
        // Rune's Android player doesn't hear about a jump while it waits for bytes, so it gets a successor.
        if (self.over || self.is_starved() || self.is_misfit()) && let Some(sound) = self.sound.clone() { self.put_on(&sound, handle) }
        else if let Some(d) = &mut self.deck { d.seek(secs) }
    }

    /// True once after the song, its length, playing, loading, failing or something around it changes, a jump, or when the position isn't
    /// where a clock running since then would be. Rune's Android player tells an old one right after play.
    pub fn changed(&mut self, around: Around) -> bool {
        let now = (self.id.load(Relaxed), self.jumps, self.is_on(), self.is_playing(), self.is_loading(), self.has_failed(), self.speed(), self.duration(), around);
        let runs = self.is_playing() && !self.is_loading();
        let at = self.time();
        let astray = self.told.is_none_or(|(told, when)| {
            let since = if runs { when.elapsed().map_or(f64::MAX, |x| x.as_secs_f64()) } else { 0.0 };
            (told + since * self.speed() - at).abs() > 1.5
        });
        if self.seen == now && !astray { return false }
        self.seen = now;
        self.told = Some((at, SystemTime::now()));
        true
    }
}

/// Lets the app know that something happened to the sound.
fn news(handle: &AppHandle<App>) -> News {
    let handle = handle.clone();
    Arc::new(move || handle.update_if(|s: &mut App, _| s.follow_sound()))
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

/// Opens one of the user's own files. All of it is here.
fn open_file(file: Option<Local>, wanted: &Wanted, handle: &AppHandle<App>) {
    let why = |why: &str| Trouble { refused: true, ..why.into() };
    let sound = match file {
        Some(file) => file.sound().map_err(|_| why("this file is gone")),
        None => Err(why("its folder isn't in your library")),
    };
    tell(wanted, handle, |s| match sound {
        Ok(sound) => {
            s.play_sound(sound);
            s.ready_next();
        }
        Err(trouble) => s.stuck(trouble),
    });
}

/// Fetches the whole song. It starts to play after the first piece.
fn get(song: &str, wanted: &Wanted, handle: &AppHandle<App>) {
    let mut sound: Option<Arc<Sound>> = None;
    let mut tries = 0;
    while wanted.still() {
        let presses = wanted.presses.load(Relaxed);
        let piece = match core::piece(song, sound.is_none()) {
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
