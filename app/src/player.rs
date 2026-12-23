//! Sound. Asks the Blood core for a song's audio link and hands it to the system's own player.

use crate::{App, core::{self, Song}};
use rune::{AppHandle, MediaSource, Player, PlayerState};
use std::{sync::{Arc, atomic::{AtomicU64, Ordering::Relaxed}}, time::{Duration, Instant}};

/// Songs skipped faster than this are never asked for.
const SKIM: Duration = Duration::from_millis(400);
/// A song that breaks off again this soon stays broken until someone presses the button.
const REPAIR: Duration = Duration::from_secs(30);

#[derive(Default)]
pub struct Playback {
    player: Option<Player>,
    /// The song in `player`, or the one being loaded.
    song: String,
    /// Counts opened songs, so a slow answer for an old song is ignored.
    id: Arc<AtomicU64>,
    opened: Option<Instant>,
    repaired: Option<Instant>,
    loading: bool,
    failed: bool,
    /// Whether the user wants sound right now, which can change while the song is still loading.
    on: bool,
    /// The end of this song has been acted on.
    over: bool,
    /// Where to start once there is a player.
    from: f64,
    /// Length of the current song as YouTube lists it, until the player knows better.
    pub secs: f64,
    /// Counts jumps, which the lock screen has to hear about.
    jumps: u64,
    seen: (u64, u64, bool, bool, bool),
}

impl Playback {
    /// Plays `song` from `at` seconds in. A song that is already loaded only jumps there.
    pub fn open(&mut self, song: &Song, at: f64, handle: &AppHandle<App>) {
        if self.song == song.id && !self.has_failed() && let Some(p) = &self.player {
            p.seek(at);
            p.play();
            self.on = true;
            self.over = true;
            self.jumps += 1;
            return;
        }
        if let Some(old) = self.player.take() { old.pause() }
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
        let (latest, song, handle) = (self.id.clone(), song.id.clone(), handle.clone());
        std::thread::spawn(move || {
            if hurried { std::thread::sleep(SKIM) }
            if latest.load(Relaxed) != id { return }
            let link = core::stream(&song);
            let news = handle.clone();
            handle.update_if(move |s, _| {
                let p = &mut s.playback;
                if latest.load(Relaxed) != id { return false }
                p.loading = false;
                match link {
                    Ok(url) => {
                        s.refused = 0;
                        #[cfg(feature = "drive")]
                        let url = crate::drive::link(url);
                        let player = Player::audio(MediaSource::from(url));
                        #[cfg(feature = "drive")]
                        player.set_volume(0.0);
                        player.set_waker(Arc::new(move || news.update_if(|s, _| s.follow_sound())));
                        if p.from > 0.0 { player.seek(p.from) }
                        if p.on { player.play() }
                        p.player = Some(player);
                        s.started();
                    }
                    Err(trouble) => {
                        p.failed = true;
                        s.stuck(trouble);
                    }
                }
                true
            });
        });
    }

    fn state(&self) -> Option<PlayerState> {
        self.player.as_ref().map(|p| p.state())
    }

    pub fn is_empty(&self) -> bool {
        self.player.is_none() && !self.loading
    }

    pub fn is_playing(&self) -> bool {
        self.player.as_ref().is_some_and(|p| p.is_playing()) && !self.at_end()
    }

    pub fn is_loading(&self) -> bool {
        self.loading || matches!(self.state(), Some(PlayerState::Loading))
    }

    pub fn has_failed(&self) -> bool {
        self.failed || matches!(self.state(), Some(PlayerState::Failed(_)))
    }

    /// True once when a song that was playing broke off, like when its link ran out or the phone moved
    /// to another network. A new link usually fixes it.
    pub fn broke_off(&mut self) -> bool {
        if !self.on || !matches!(self.state(), Some(PlayerState::Failed(_))) { return false }
        if self.repaired.is_some_and(|last| last.elapsed() < REPAIR) { return false }
        self.repaired = Some(Instant::now());
        true
    }

    pub fn at_end(&self) -> bool {
        matches!(self.state(), Some(PlayerState::Ended)) || self.counted_twice() && self.time() >= self.duration()
    }

    /// True once each time a song reaches its end. Sound stops there until something else plays.
    pub fn ended(&mut self) -> bool {
        let end = self.at_end();
        if !end { self.over = false }
        if !end || std::mem::replace(&mut self.over, true) { return false }
        self.on = false;
        if let Some(p) = &self.player { p.pause() }
        true
    }

    /// Playing, or will be once it has loaded.
    pub fn is_on(&self) -> bool {
        self.is_playing() || self.loading && self.on
    }

    pub fn toggle(&mut self) {
        self.on = !self.is_on();
        let from_top = self.at_end();
        if let Some(p) = &self.player {
            if from_top { p.seek(0.0) }
            if self.on { p.play() } else { p.pause() }
        }
        self.over = from_top;
    }

    /// Rune pauses every player when an Android app leaves the screen. Music plays on.
    pub fn keep_on(&self) {
        if cfg!(target_os = "android") && self.on && !self.at_end() && !self.has_failed()
            && let Some(p) = &self.player && !p.is_playing() {
            // Rune skips a play that changes nothing, and it doesn't count its own pause as a change.
            p.pause();
            p.play();
        }
    }

    pub fn time(&self) -> f64 {
        self.player.as_ref().map_or(self.from, |p| p.time())
    }

    pub fn duration(&self) -> f64 {
        let told = self.told();
        if self.counted_twice() { told / 2.0 } else if told > 0.0 { told } else { self.secs }
    }

    /// The length the system's player gives, 0 until it knows.
    fn told(&self) -> f64 {
        self.player.as_ref().and_then(|p| p.duration()).unwrap_or(0.0)
    }

    /// YouTube's files give their length both up front and piece by piece. Apple's player adds the
    /// two up and plays silence for the second half.
    fn counted_twice(&self) -> bool {
        cfg!(target_vendor = "apple") && self.secs > 0.0 && self.told() > self.secs * 1.5
    }

    pub fn seek(&mut self, secs: f64) {
        self.jumps += 1;
        self.from = secs;
        if let Some(p) = &self.player { p.seek(secs) }
    }

    /// True once after the song, playing, loading or failing changes, or a jump.
    pub fn changed(&mut self) -> bool {
        let now = (self.id.load(Relaxed), self.jumps, self.is_playing(), self.is_loading(), self.has_failed());
        std::mem::replace(&mut self.seen, now) != now
    }
}
