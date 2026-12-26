//! macOS: Apple's own player, the Now Playing panel, and the certificates of the Mac.

#[path = "mac_panel.rs"]
mod panel;
#[path = "mac_player.rs"]
mod player;

use super::{Answer, News, Platform, Player, Playing, certs::Certs, playlist};
use crate::{App, core, sound::Reader, tray};
use rune::AppHandle;
use std::sync::Arc;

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

    fn player(&self, reader: &Arc<Reader>, news: News) -> Option<Box<dyn Player>> {
        Some(Box::new(player::Apple::new(&playlist::link(reader)?, news)?))
    }

    fn show_playing(&self, now: &Playing) { if now.loaded { panel::show(now) } }

    fn ask_server(&self, ask: &dyn Fn(&[u8]) -> Option<Answer>) -> Option<Answer> { CERTS.ask(ask) }
}
