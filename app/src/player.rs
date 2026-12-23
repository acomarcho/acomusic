//! Sound. Asks the Blood core for a song's audio link and hands it to the system's own player.

use crate::{App, core::{self, Song}};
use rune::{AppHandle, MediaSource, Player, PlayerState};
use std::{sync::{Arc, atomic::{AtomicU64, Ordering::Relaxed}}, time::{Duration, Instant}};

/// Songs skipped faster than this are never asked for.
const SKIM: Duration = Duration::from_millis(400);

#[derive(Default)]
pub struct Playback {
    player: Option<Player>,
    /// Counts opened songs, so a slow answer for an old song is ignored.
    id: Arc<AtomicU64>,
    opened: Option<Instant>,
    loading: bool,
    failed: bool,
    /// Whether the user wants sound, which can change while the song is still loading.
    on: bool,
    /// Where to start once there is a player.
    from: f64,
    /// Length of the current song as YouTube lists it, until the player knows better.
    pub secs: f64,
    seen: (bool, bool, bool),
}

impl Playback {
    /// Plays `song` from `at` seconds in.
    pub fn open(&mut self, song: &Song, at: f64, handle: &AppHandle<App>) {
        if let Some(old) = self.player.take() { old.pause() }
        let id = self.id.fetch_add(1, Relaxed) + 1;
        // Skipping through ten songs would ask YouTube for all ten, and too many questions get us blocked.
        let hurried = self.opened.replace(Instant::now()).is_some_and(|last| last.elapsed() < SKIM);
        self.loading = true;
        self.failed = false;
        self.on = true;
        self.from = at;
        self.secs = song.secs as f64;
        let (latest, song, handle) = (self.id.clone(), song.id.clone(), handle.clone());
        std::thread::spawn(move || {
            if hurried { std::thread::sleep(SKIM) }
            if latest.load(Relaxed) != id { return }
            let link = core::stream(&song);
            let wake = handle.clone();
            handle.update_if(move |s, _| {
                let p = &mut s.playback;
                if latest.load(Relaxed) != id { return false }
                p.loading = false;
                match link {
                    Ok(url) => {
                        s.refused = 0;
                        let player = Player::audio(MediaSource::from(url));
                        player.set_waker(Arc::new(move || wake.wake()));
                        if p.from > 0.0 { player.seek(p.from) }
                        if p.on { player.play() }
                        p.player = Some(player);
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

    pub fn is_empty(&self) -> bool {
        self.player.is_none() && !self.loading
    }

    pub fn is_playing(&self) -> bool {
        self.player.as_ref().is_some_and(|p| p.is_playing())
    }

    pub fn is_loading(&self) -> bool {
        self.loading || self.player.as_ref().is_some_and(|p| matches!(p.state(), PlayerState::Loading))
    }

    pub fn has_failed(&self) -> bool {
        self.failed || self.player.as_ref().is_some_and(|p| matches!(p.state(), PlayerState::Failed(_)))
    }

    pub fn ended(&self) -> bool {
        self.player.as_ref().is_some_and(|p| matches!(p.state(), PlayerState::Ended))
    }

    /// Drops the finished player so its end is acted on once.
    pub fn settle(&mut self) {
        self.player = None;
        self.from = 0.0;
    }

    /// Playing, or will be once it has loaded.
    pub fn is_on(&self) -> bool {
        self.is_playing() || self.loading && self.on
    }

    pub fn toggle(&mut self) {
        self.on = !self.is_on();
        if let Some(p) = &self.player {
            if self.on { p.play() } else { p.pause() }
        }
    }

    pub fn time(&self) -> f64 {
        self.player.as_ref().map_or(self.from, |p| p.time())
    }

    pub fn duration(&self) -> f64 {
        self.player.as_ref().and_then(|p| p.duration()).filter(|d| *d > 0.0).unwrap_or(self.secs)
    }

    pub fn seek(&mut self, secs: f64) {
        self.from = secs;
        if let Some(p) = &self.player { p.seek(secs) }
    }

    /// True once after playing, loading or failing changes.
    pub fn changed(&mut self) -> bool {
        let now = (self.is_playing(), self.is_loading(), self.has_failed());
        std::mem::replace(&mut self.seen, now) != now
    }
}
