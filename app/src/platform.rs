//! What the app needs from the system it runs on. The rest of the app only knows `Platform`, and gets one handed to it.
//!
//! Each system has a file in here that says where it differs from the defaults below. A new system is one more file and
//! one more pair of lines under "Which one this is". Tests hand the app a made-up one (see `player_tests.rs`).

use crate::{App, core::{Repeat, Song}, local::{Disk, Paths}, sound::Reader, tuned::{self, Run}};
use rune::{AppHandle, PlayerState};
use std::{ops::Deref, sync::Arc};

// Which one this is.
#[cfg(target_os = "macos")]
mod mac;
#[cfg(target_os = "macos")]
use mac::Mac as Here;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows::Windows as Here;
#[cfg(target_os = "android")]
mod android;
#[cfg(target_os = "android")]
use android::Android as Here;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
use linux::Linux as Here;

// Parts of the Mac's that can be tested anywhere.
#[cfg(any(target_os = "macos", test))]
mod certs;
#[cfg(any(target_os = "macos", test))]
mod playlist;
// For those that want the cover itself.
#[cfg(any(target_os = "macos", windows, test))]
#[cfg_attr(target_os = "linux", allow(dead_code))]
mod cover;

/// Called when something happened to the sound, from any thread.
pub type News = Arc<dyn Fn() + Send + Sync>;
/// What came back from a server, or why nothing did.
pub type Answer = Result<Vec<u8>, String>;

pub trait Platform: Sync {
    /// Called once before the first window: media keys, icons, and what else has to be ready early.
    fn attach(&self, app: rune::App<App>, _handle: &AppHandle<App>) -> rune::App<App> { app.media_keys() }

    /// The system's own player with a song in it.
    fn player(&self, reader: &Arc<Reader>, news: News) -> Option<Box<dyn Player>> {
        let player = rune::Player::audio(reader.source());
        player.set_waker(news);
        Some(Box::new(player))
    }

    /// Where that player behaves in its own way.
    fn habits(&self) -> Habits { Habits::default() }

    /// The app has a volume of its own. A phone has buttons for that.
    fn has_volume(&self) -> bool { true }

    /// Seconds between the place that player tells and the one that is heard.
    fn lag(&self) -> f64 { 0.0 }

    /// Sends the sound of our own player to the speaker, on another thread.
    fn speak(&self, run: Arc<Run>) {
        std::thread::spawn(move || if tuned::speak(&run).is_none() { run.fail() });
    }

    /// Shows the song outside of the window, like on a lock screen. Called when something about it changed.
    fn show_playing(&self, _: &Playing) {}

    /// The same for how many songs are still to come for offline.
    fn show_saving(&self, _left: usize) {}

    /// How to get at the folders of music on this device.
    fn disk(&self) -> &'static dyn Disk { &Paths }

    /// Lets `ask` talk to a server, with the certificates to trust. With none, the core looks them up itself. `None` when
    /// they weren't enough.
    fn ask_server(&self, ask: &dyn Fn(&[u8]) -> Option<Answer>) -> Option<Answer> { ask(&[]) }
}

/// Anything that plays a song: the system's player, or ours.
pub trait Player {
    fn play(&mut self);
    fn pause(&mut self);
    fn seek(&mut self, secs: f64);
    fn set_volume(&mut self, volume: f32);
    fn time(&self) -> f64;
    /// `None` while it isn't known.
    fn duration(&self) -> Option<f64>;
    fn state(&self) -> PlayerState;
    /// Playing, or about to when more of the song is here.
    fn is_playing(&self) -> bool;
}

/// Where the system's player behaves in its own way. The defaults are for one without surprises.
#[derive(Clone, Copy)]
pub struct Habits {
    /// It finds the sound in YouTube's files. If it can't, our own player plays every song.
    pub reads_youtube: bool,
    /// Two players trade places while the music goes on. How often to look at both for one measurement, 10 ms apart, how
    /// much the looks may differ, and how close is close enough, in seconds.
    pub looks: usize,
    pub wobble: f64,
    pub close: f64,
    /// It takes a new volume only between two steps of its position, so it has to be asked early.
    pub slow_volume: bool,
    /// A song may stand still just before its end and never get there. See `hang.rs`.
    pub hangs: bool,
    /// It is paused when the app leaves the screen, and has to be told to go on.
    pub stops_when_hidden: bool,
    /// Endings of files that it plays and our own player can't read.
    pub more_kinds: &'static [&'static str],
}

impl Default for Habits {
    fn default() -> Habits {
        Habits { reads_youtube: true, looks: 12, wobble: 0.05, close: 0.008, slow_volume: false, hangs: false, stops_when_hidden: false, more_kinds: &[] }
    }
}

/// What is on right now, for `show_playing`.
pub struct Playing<'a> {
    pub song: &'a Song,
    /// A link to its cover, or to the file of a saved one.
    pub cover: String,
    /// There is a player for it, or one is on its way, or the music waits for the next song.
    pub loaded: bool,
    /// Someone wants to hear it.
    pub on: bool,
    /// It waits for bytes.
    pub loading: bool,
    /// In seconds, of the song and not of the clock.
    pub at: f64,
    pub length: f64,
    pub speed: f64,
    /// There is a song to skip to.
    pub next: bool,
    pub repeat: Repeat,
    /// A part of it goes around, so its end never comes.
    pub loops: bool,
}

impl Playing<'_> {
    /// How fast the time moves on right now.
    pub fn pace(&self) -> f64 { if self.on && !self.loading { self.speed } else { 0.0 } }
}

/// The platform the app was handed. By default the one it runs on.
#[derive(Clone, Copy)]
pub struct System(pub &'static dyn Platform);

impl Default for System {
    fn default() -> System { System(&Here) }
}

impl Deref for System {
    type Target = dyn Platform;
    fn deref(&self) -> &Self::Target { self.0 }
}

impl Player for rune::Player {
    fn play(&mut self) { rune::Player::play(self) }
    fn pause(&mut self) { rune::Player::pause(self) }
    fn seek(&mut self, secs: f64) { rune::Player::seek(self, secs) }
    fn set_volume(&mut self, volume: f32) { rune::Player::set_volume(self, volume) }
    fn time(&self) -> f64 { rune::Player::time(self) }
    fn duration(&self) -> Option<f64> { rune::Player::duration(self) }
    fn state(&self) -> PlayerState { rune::Player::state(self) }
    fn is_playing(&self) -> bool { rune::Player::is_playing(self) }
}
