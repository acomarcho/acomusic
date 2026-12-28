//! macOS: songs as playlists, the Now Playing panel, and the certificates of the Mac.

#[path = "mac_panel.rs"]
mod panel;

use super::{Answer, Platform, Playing, certs::Certs, playlist};
use crate::{App, core, sound::Reader, tray};
use rune::{AppHandle, MediaSource};
use std::sync::{Arc, atomic::{AtomicBool, Ordering::Relaxed}};

unsafe extern "C" {
    fn acomusic_certs(out: *mut u8, cap: usize) -> i64;
}

static CERTS: Certs = Certs::new(|| {
    // SAFETY: Blood writes at most `cap` bytes.
    core::read(core::REPLY_MAX, |out, cap| unsafe { acomusic_certs(out, cap) }).ok()
});

pub struct Mac;

impl Platform for Mac {
    fn attach(&self, app: rune::App<App>, handle: &AppHandle<App>) -> rune::App<App> {
        // Ready before the first song is asked for.
        CERTS.refresh();
        // The system hands over media keys itself, so taking Rune's too would act twice.
        panel::listen(handle);
        tray::start(handle);
        // Closing the window leaves the music on. A Dock click or the icon in the menu bar brings it back, Cmd+Q quits.
        app.keep_running()
    }

    fn source(&self, reader: &Arc<Reader>) -> Option<MediaSource> {
        Some(match reader.path() { Some(file) => MediaSource::File(file.into()), None => MediaSource::Url(playlist::link(reader)?) })
    }

    fn show_playing(&self, now: &Playing) {
        // The panel is another app's until something plays here. After that it also hears of a song that failed.
        static OURS: AtomicBool = AtomicBool::new(false);
        if OURS.fetch_or(now.loaded, Relaxed) || now.loaded { panel::show(now) }
    }

    fn ask_server(&self, ask: &dyn Fn(&[u8]) -> Option<Answer>) -> Option<Answer> { CERTS.ask(ask) }
}
