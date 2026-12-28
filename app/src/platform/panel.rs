//! The media keys and the panel that macOS and Windows show for them, which reach the app whatever is in front.
//! Rune's own media keys only work while its window has focus.

use crate::{App, core::Repeat, platform::{Playing, cover::{self, Cover}}, remote::Ask};
#[cfg(windows)]
use crate::alarm::Alarm;
use rune::{AppHandle, MediaAction, MediaArtwork, MediaCommand, MediaPlayback, MediaRepeatMode, MediaSession, MediaSessionConfig, NowPlaying};
use std::sync::{Arc, OnceLock, atomic::{AtomicBool, Ordering::Relaxed}};
#[cfg(windows)]
use std::time::{Duration, Instant};

struct Panel {
    session: MediaSession,
    app: AppHandle<App>,
    cover: Cover<fn(&str) -> Option<Vec<u8>>>,
    /// Windows doesn't move the time along by itself, so it is told now and then.
    #[cfg(windows)]
    clock: Alarm,
}

static PANEL: OnceLock<Panel> = OnceLock::new();
/// As often as Microsoft asks for.
#[cfg(windows)]
const TICK: Duration = Duration::from_secs(5);

/// What can be asked for. The last one only while there is a next song. The Mac's panel has no place for repeat and stop.
const ACTIONS: &[MediaAction] = &[
    MediaAction::TogglePlayPause, MediaAction::Play, MediaAction::Pause, MediaAction::PreviousTrack, MediaAction::SeekTo,
    #[cfg(windows)]
    MediaAction::Stop,
    #[cfg(windows)]
    MediaAction::Repeat,
    MediaAction::NextTrack,
];

/// Call on the main thread. Windows wants the number of the first window, which may be hidden later.
pub fn listen(app: &AppHandle<App>, window: isize) {
    if PANEL.get().is_some() { return }
    // Without it only the buttons in the app work.
    let Ok(session) = MediaSession::open(MediaSessionConfig::new("dev.acomusic.app", "acomusic").windows_hwnd(window)) else { return };
    let (asked, handle) = (session.clone(), app.clone());
    session.set_waker(Arc::new(move || {
        let asked = asked.clone();
        handle.update(move |s, _| for command in asked.drain_commands() {
            s.obey(match command {
                MediaCommand::TogglePlayPause => Ask::PlayPause,
                MediaCommand::Play => Ask::Play,
                MediaCommand::Pause => Ask::Pause,
                MediaCommand::Stop => Ask::Stop,
                MediaCommand::NextTrack => Ask::Next,
                MediaCommand::PreviousTrack => Ask::Previous,
                MediaCommand::SeekTo(secs) => Ask::To(secs),
                MediaCommand::SetRepeatMode(mode) => Ask::Repeat(match mode { MediaRepeatMode::One => Repeat::One, MediaRepeatMode::All => Repeat::All, _ => Repeat::Off }),
                _ => continue,
            });
        });
    }));
    session.set_actions(ACTIONS);
    #[cfg(windows)]
    let clock = { let app = app.clone(); Alarm::new(move || cover::tell_again(&app)) };
    PANEL.set(Panel { session, app: app.clone(), cover: Cover::new(cover::read), #[cfg(windows)] clock }).ok();
}

/// Fills the panel.
pub fn show(now: &Playing) {
    let Some(panel) = PANEL.get() else { return };
    // The panel is another app's until something plays here. After that it also hears of a song that failed.
    static OURS: AtomicBool = AtomicBool::new(false);
    if !OURS.fetch_or(now.loaded, Relaxed) && !now.loaded { return }
    let (session, app) = (&panel.session, panel.app.clone());
    let mut song = NowPlaying::new().title(&now.song.title).artist(&now.song.artist).album(&now.song.album).duration(now.length);
    song.artwork = panel.cover.of(&now.song.id, &now.cover, move || cover::tell_again(&app)).map(|bytes| MediaArtwork::bytes(bytes, "image/jpeg"));
    session.set_now_playing(Some(song));
    // A song that failed counts as paused, so the key asks to try again.
    session.set_playback(match (now.on && now.loaded, now.loading) {
        (false, _) => MediaPlayback::paused(now.at),
        (true, true) => MediaPlayback::buffering(now.at),
        (true, false) => MediaPlayback::playing(now.at, now.speed as f32),
    });
    session.set_actions(if now.next { ACTIONS } else { &ACTIONS[..ACTIONS.len() - 1] });
    session.set_repeat_mode(match now.repeat { Repeat::Off => MediaRepeatMode::Off, Repeat::One => MediaRepeatMode::One, Repeat::All => MediaRepeatMode::All });
    #[cfg(windows)]
    if now.pace() > 0.0 { panel.clock.set(Instant::now() + TICK) }
}
