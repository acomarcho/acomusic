//! What the app needs from the system it runs on. The rest of the app only knows `Platform`, and gets one handed to it.
//!
//! Each system has a file in here that says where it differs from the defaults below. A new system is one more file and
//! one more pair of lines under "Which one this is". Tests hand the app a made-up one (see `player_tests.rs`).

use crate::{App, core::{Repeat, Song}, local::{Disk, Paths}, sound::Reader, tuned::{self, Run}};
use bar::{Bar, NoBar};
use rune::{AppHandle, MediaSource, PlayerState, Tx};
use std::{io, ops::Deref, path::Path, sync::Arc, time::Duration};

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
#[cfg(any(target_os = "macos", windows))]
mod panel;
// Phones have no Discord that listens.
#[cfg(not(target_os = "android"))]
pub mod discord;
#[cfg(not(target_os = "android"))]
mod swap;
pub mod bar;

/// Called when something happened to the sound, from any thread.
pub type News = Arc<dyn Fn() + Send + Sync>;
/// What came back from a server, or why nothing did.
pub type Answer = Result<Vec<u8>, String>;

pub trait Platform: Sync {
    /// Another one is running already, and shows its window now.
    fn runs_already(&self) -> bool { false }

    /// Called once before the first window: media keys, icons, and what else has to be ready early.
    fn attach(&self, app: rune::App<App>, _handle: &AppHandle<App>) -> rune::App<App> { app.media_keys() }

    /// The system's own player with a song in it.
    fn player(&self, reader: &Arc<Reader>, news: News) -> Option<Box<dyn Player>> {
        let player = rune::Player::audio(self.source(reader)?);
        player.set_background_playback(true);
        player.set_waker(news);
        Some(Box::new(player))
    }

    /// How that player gets at the song.
    fn source(&self, reader: &Arc<Reader>) -> Option<MediaSource> { Some(reader.source()) }

    /// Where that player behaves in its own way.
    fn habits(&self) -> Habits { Habits::default() }

    /// The app has a volume of its own. A phone has buttons for that.
    fn has_volume(&self) -> bool { true }

    /// Sends the sound of our own player to the speaker, on another thread.
    fn speak(&self, run: Arc<Run>) {
        std::thread::spawn(move || if tuned::speak(&run).is_none() { run.fail() });
    }

    /// Shows the song outside of the window, like on a lock screen. Called when something about it changed.
    fn show_playing(&self, _: &Playing) {}

    /// The same for how many songs are still to come for offline.
    fn show_saving(&self, _left: usize) {}

    /// Where friends can see what plays, if there is such a place. Settings has a switch for it then.
    fn friends(&self) -> Option<&'static dyn Friends> { None }

    /// The bar the app has its icon in.
    fn bar(&self) -> &'static dyn Bar { &NoBar }

    /// How to get at the folders of music on this device.
    fn disk(&self) -> &'static dyn Disk { &Paths }

    /// How a new version of the app gets in the place of this one.
    fn updates(&self) -> &'static dyn Updates { &Untouched }

    /// Lets `ask` talk to a server, with the certificates to trust. With none, the core looks them up itself. `None` when
    /// they weren't enough.
    fn ask_server(&self, ask: &dyn Fn(&[u8]) -> Option<Answer>) -> Option<Answer> { ask(&[]) }
}

pub trait Updates: Sync {
    /// How the name of the download ends that fits this installation. `None` when the app can't change it, and then people
    /// get the page with all downloads. May look at the disk.
    fn kind(&self) -> Option<&'static str>;

    /// Puts this download in place while the app runs, for the next start. Either all of it works or nothing changes.
    /// `Interrupted` when someone said no. Takes seconds.
    fn install(&self, file: &Path) -> io::Result<()>;

    /// What someone should know while that happens, if anything.
    fn note(&self) -> &'static str { "" }

    /// Starts the new version after this one.
    fn restart(&self, tx: &mut Tx) { tx.relaunch() }
}

/// For an installation that is someone else's to change.
pub struct Untouched;

impl Updates for Untouched {
    fn kind(&self) -> Option<&'static str> { None }
    fn install(&self, _: &Path) -> io::Result<()> { Err(io::ErrorKind::Unsupported.into()) }
}

pub trait Friends: Sync {
    /// They see this from now on, or nothing.
    fn show(&self, now: Option<&Playing>);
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
    /// Endings of files that it plays and our own player can't read.
    pub more_kinds: &'static [&'static str],
    /// How late it takes a new volume, so it has to be asked early.
    pub slow_volume: Duration,
}

impl Default for Habits {
    fn default() -> Habits {
        Habits { reads_youtube: true, more_kinds: &[], slow_volume: Duration::ZERO }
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
    fn state(&self) -> PlayerState { if self.is_buffering() { PlayerState::Loading } else { rune::Player::state(self) } }
    fn is_playing(&self) -> bool { rune::Player::is_playing(self) }
}
