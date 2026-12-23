//! Sound. Asks the Blood core for a song's audio link and hands it to the system's own player.

use crate::{App, core::{self, Song}};
use rune::{AppHandle, MediaSource, Player, PlayerState};

#[derive(Default)]
pub struct Playback {
    player: Option<Player>,
    /// Counts opened songs, so a slow answer for an old song is ignored.
    id: u64,
    loading: bool,
    failed: bool,
    /// Whether the user wants sound right now.
    on: bool,
    secs: f64,
    /// Counts jumps, which the lock screen has to hear about.
    jumps: u64,
    seen: (u64, u64, bool, bool, bool),
}

impl Playback {
    /// Plays `song` from `at` seconds in.
    pub fn open(&mut self, song: &Song, at: f64, handle: &AppHandle<App>) {
        if let Some(old) = self.player.take() { old.pause() }
        self.id += 1;
        self.loading = true;
        self.failed = false;
        self.on = true;
        self.secs = song.secs as f64;
        let (id, song, handle) = (self.id, song.id.clone(), handle.clone());
        std::thread::spawn(move || {
            let link = core::stream(&song);
            let wake = handle.clone();
            handle.update_if(move |s, _| {
                let p = &mut s.playback;
                if p.id != id { return false }
                p.loading = false;
                match link {
                    Ok(url) => {
                        s.refused = 0;
                        let player = Player::audio(MediaSource::from(url));
                        player.set_waker(std::sync::Arc::new(move || wake.update_if(|s, _| s.follow_sound())));
                        if at > 0.0 { player.seek(at) }
                        player.play();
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

    /// Playing, or about to.
    #[cfg(target_os = "android")]
    pub fn is_on(&self) -> bool {
        !self.has_failed() && (self.is_playing() || self.is_loading())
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
    }

    pub fn toggle(&mut self) {
        if let Some(p) = &self.player {
            self.on = !p.is_playing();
            if self.on { p.play() } else { p.pause() }
        }
    }

    /// Rune pauses every player when an Android app leaves the screen. Music plays on.
    pub fn keep_on(&self) {
        if let Some(p) = &self.player && self.on && !p.is_playing() && !self.has_failed() {
            // Rune skips a play that changes nothing, and it doesn't count its own pause as a change.
            p.pause();
            p.play();
        }
    }

    pub fn time(&self) -> f64 {
        self.player.as_ref().map_or(0.0, |p| p.time())
    }

    pub fn duration(&self) -> f64 {
        self.player.as_ref().and_then(|p| p.duration()).filter(|d| *d > 0.0).unwrap_or(self.secs)
    }

    pub fn seek(&mut self, secs: f64) {
        self.jumps += 1;
        if let Some(p) = &self.player { p.seek(secs) }
    }

    /// True once after the song, playing, loading or failing changes, or a jump.
    pub fn changed(&mut self) -> bool {
        let now = (self.id, self.jumps, self.is_playing(), self.is_loading(), self.has_failed());
        std::mem::replace(&mut self.seen, now) != now
    }
}
