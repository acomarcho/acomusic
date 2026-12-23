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
    secs: f64,
    seen: (bool, bool, bool),
}

impl Playback {
    /// Plays `song` from `at` seconds in.
    pub fn open(&mut self, song: &Song, at: f64, handle: &AppHandle<App>) {
        if let Some(old) = self.player.take() { old.pause() }
        self.id += 1;
        self.loading = true;
        self.failed = false;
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
                        #[cfg(feature = "drive")]
                        let url = crate::drive::link(url);
                        let player = Player::audio(MediaSource::from(url));
                        player.set_waker(std::sync::Arc::new(move || wake.wake()));
                        if at > 0.0 { player.seek(at) }
                        #[cfg(feature = "drive")]
                        player.set_volume(0.0);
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

    pub fn is_loading(&self) -> bool {
        self.loading || self.player.as_ref().is_some_and(|p| matches!(p.state(), PlayerState::Loading))
    }

    pub fn has_failed(&self) -> bool {
        self.failed || self.player.as_ref().is_some_and(|p| matches!(p.state(), PlayerState::Failed(_)))
    }

    pub fn ended(&self) -> bool {
        self.player.as_ref().is_some_and(|p| matches!(p.state(), PlayerState::Ended) || p.is_playing() && self.counted_twice() && p.time() >= self.duration())
    }

    /// Drops the finished player so its end is acted on once.
    pub fn settle(&mut self) {
        self.player = None;
    }

    pub fn toggle(&self) {
        if let Some(p) = &self.player {
            if p.is_playing() { p.pause() } else { p.play() }
        }
    }

    pub fn time(&self) -> f64 {
        self.player.as_ref().map_or(0.0, |p| p.time())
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

    pub fn seek(&self, secs: f64) {
        if let Some(p) = &self.player { p.seek(secs) }
    }

    /// True once after playing, loading or failing changes.
    pub fn changed(&mut self) -> bool {
        let now = (self.is_playing(), self.is_loading(), self.has_failed());
        std::mem::replace(&mut self.seen, now) != now
    }
}
