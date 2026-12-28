//! The Now Playing panel and the media keys, which reach the app whatever is in front.
//! Rune's own media keys only work while its window has focus.
//!
//! The panel has no place for repeat, so it isn't told.

use crate::{App, platform::{Playing, cover::{self, Cover}}, remote::Ask};
use rune::{AppHandle, MediaAction, MediaArtwork, MediaCommand, MediaPlayback, MediaSession, MediaSessionConfig, NowPlaying};
use std::sync::{Arc, OnceLock};

struct Panel { session: MediaSession, app: AppHandle<App>, cover: Cover<fn(&str) -> Option<Vec<u8>>> }

static PANEL: OnceLock<Panel> = OnceLock::new();

/// What can be asked for. The last one only while there is a next song.
const ACTIONS: [MediaAction; 6] = [MediaAction::TogglePlayPause, MediaAction::Play, MediaAction::Pause, MediaAction::PreviousTrack, MediaAction::SeekTo, MediaAction::NextTrack];

/// Call once, on the main thread.
pub fn listen(app: &AppHandle<App>) {
    // Without it only the buttons in the app work.
    let Ok(session) = MediaSession::open(MediaSessionConfig::new("dev.acomusic.app", "acomusic")) else { return };
    let (asked, handle) = (session.clone(), app.clone());
    session.set_waker(Arc::new(move || {
        let asked = asked.clone();
        handle.update(move |s, _| for command in asked.drain_commands() {
            s.obey(match command {
                MediaCommand::TogglePlayPause => Ask::PlayPause,
                MediaCommand::Play => Ask::Play,
                MediaCommand::Pause => Ask::Pause,
                MediaCommand::NextTrack => Ask::Next,
                MediaCommand::PreviousTrack => Ask::Previous,
                MediaCommand::SeekTo(secs) => Ask::To(secs),
                _ => continue,
            });
        });
    }));
    session.set_actions(&ACTIONS);
    PANEL.set(Panel { session, app: app.clone(), cover: Cover::new(cover::read) }).ok();
}

/// Fills the panel. macOS moves the time along by itself until the next call.
pub fn show(now: &Playing) {
    let Some(Panel { session, app, cover }) = PANEL.get() else { return };
    let app = app.clone();
    let mut song = NowPlaying::new().title(&now.song.title).artist(&now.song.artist).album(&now.song.album).duration(now.length);
    song.artwork = cover.of(&now.song.id, &now.cover, move || cover::tell_again(&app)).map(|bytes| MediaArtwork::bytes(bytes, "image/jpeg"));
    session.set_now_playing(Some(song));
    session.set_playback(match (now.on, now.loading) {
        (false, _) => MediaPlayback::paused(now.at),
        (true, true) => MediaPlayback::buffering(now.at),
        (true, false) => MediaPlayback::playing(now.at, now.speed as f32),
    });
    session.set_actions(if now.next { &ACTIONS } else { &ACTIONS[..5] });
}
