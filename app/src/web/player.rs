//! Playing in a browser, with its own `<audio>`. The server sends the song while it fetches it. The browser changes the
//! speed. It can't change the pitch.

use crate::{App, core::{self, Song}, web};
use acomusic_stretch::Tune;
use rune::{AppHandle, Player, PlayerState, time::Instant};
use std::{sync::Arc, time::Duration};

/// Songs skipped faster than this are never asked for.
const SKIM: Duration = Duration::from_millis(400);

#[derive(Default)]
pub struct Playback {
    player: Option<Player>,
    /// The song in `player`, or the one being loaded.
    song: String,
    /// Counts opened songs, so a slow answer for an old song is ignored.
    id: u64,
    warmed: String,
    speed: Option<f64>,
    opened: Option<Instant>,
    hurried: bool,
    loading: bool,
    failed: bool,
    pub on: bool,
    over: bool,
    from: f64,
    pub secs: f64,
    seen: (u64, bool, bool, bool, bool),
}

impl Playback {
    pub fn open(&mut self, song: &Song, at: f64, handle: &AppHandle<App>) {
        if self.song == song.id && self.player.is_some() && !self.has_failed() {
            self.on = true;
            self.seek(at, handle);
            if let Some(p) = &self.player { p.play() }
            return;
        }
        self.stop();
        self.id += 1;
        self.hurried = self.opened.replace(Instant::now()).is_some_and(|last| last.elapsed() < SKIM);
        self.song = song.id.clone();
        (self.loading, self.failed, self.on, self.over) = (true, false, true, false);
        (self.from, self.secs) = (at, song.secs as f64);
        let (id, song, hurried, handle) = (self.id, song.id.clone(), self.hurried, handle.clone());
        web::spawn(async move {
            if hurried { web::wait(SKIM.as_millis() as u32).await }
            // Only the song that stayed is asked for.
            let asks = handle.clone();
            handle.update_if(move |s, _| {
                if s.playback.id != id { return false }
                core::piece(&song.clone(), move |got| {
                    let app = asks.clone();
                    asks.update_if(move |s, _| {
                        if s.playback.id != id { return false }
                        match got {
                            Ok(_) => s.play_sound(&song, &app),
                            Err(t) => s.stuck(t),
                        }
                        true
                    });
                });
                false
            });
        });
    }

    /// The server has the beginning of the song.
    pub fn start(&mut self, song: &str, handle: &AppHandle<App>) {
        self.loading = false;
        let player = Player::audio(web::song(song));
        let app = handle.clone();
        player.set_waker(Arc::new(move || app.update_if(|s: &mut App, _| s.follow_sound())));
        player.set_rate(self.speed() as f32);
        if self.from > 0.0 { player.seek(self.from) }
        if self.on { player.play() }
        self.player = Some(player);
        self.over = false;
    }

    fn stop(&mut self) { if let Some(p) = self.player.take() { p.pause() } }

    pub fn rush(&self) -> Duration {
        self.opened.filter(|_| self.hurried).map_or(Duration::ZERO, |at| SKIM.saturating_sub(at.elapsed()))
    }

    pub fn fail(&mut self) { (self.loading, self.failed) = (false, true) }

    /// The song plays, so the server has time for the next one.
    pub fn is_whole(&self) -> bool { self.player.is_some() }

    /// Has the server fetch the beginning of the song that comes next.
    pub fn warm(&mut self, song: String) {
        if self.warmed == song { return }
        core::piece(&song, |_| ());
        self.warmed = song;
    }

    pub fn speed(&self) -> f64 { self.speed.unwrap_or(1.0) }
    pub fn set_tune(&mut self, tune: Tune, _: &AppHandle<App>) {
        self.speed = Some(tune.speed);
        if let Some(p) = &self.player { p.set_rate(tune.speed as f32) }
    }

    fn state(&self) -> Option<PlayerState> { self.player.as_ref().map(Player::state) }
    pub fn is_empty(&self) -> bool { self.player.is_none() && !self.loading && !self.over }
    pub fn is_playing(&self) -> bool { self.player.as_ref().is_some_and(Player::is_playing) }
    pub fn is_loading(&self) -> bool { self.loading || matches!(self.state(), Some(PlayerState::Loading)) }
    pub fn has_failed(&self) -> bool { self.failed || matches!(self.state(), Some(PlayerState::Failed(_))) }
    pub fn broke_off(&mut self) -> bool { false }
    pub fn keep_on(&mut self, _: &AppHandle<App>) {}
    pub fn at_end(&self) -> bool { self.over }

    pub fn ended(&mut self) -> bool {
        if !matches!(self.state(), Some(PlayerState::Ended)) { return false }
        self.secs = self.duration();
        self.from = self.secs;
        (self.on, self.over) = (false, true);
        self.player = None;
        true
    }

    pub fn is_on(&self) -> bool { self.is_playing() || self.loading && self.on }

    pub fn toggle(&mut self, handle: &AppHandle<App>) {
        self.on = !self.is_on();
        if self.over { return self.seek(0.0, handle) }
        if let Some(p) = &self.player { if self.on { p.play() } else { p.pause() } }
    }

    pub fn time(&self) -> f64 { self.player.as_ref().map_or(self.from, Player::time) }

    pub fn duration(&self) -> f64 {
        self.player.as_ref().and_then(Player::duration).filter(|told| *told > 0.0 && told.is_finite()).unwrap_or(self.secs)
    }

    pub fn seek(&mut self, secs: f64, handle: &AppHandle<App>) {
        self.from = secs;
        if self.over { let song = self.song.clone(); self.start(&song, handle) }
        else if let Some(p) = &self.player { p.seek(secs) }
    }

    pub fn changed(&mut self) -> bool {
        let now = (self.id, self.is_on(), self.is_playing(), self.is_loading(), self.has_failed());
        std::mem::replace(&mut self.seen, now) != now
    }
}
