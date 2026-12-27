//! macOS: Apple's own player, the Now Playing panel, and the certificates of the Mac.

#[path = "mac_panel.rs"]
mod panel;
#[path = "mac_player.rs"]
mod player;

use super::{Answer, News, Platform, Player, Playing, certs::Certs, playlist};
use crate::{App, core, sound::Reader, tray};
use rune::AppHandle;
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

    fn player(&self, reader: &Arc<Reader>, news: News) -> Option<Box<dyn Player>> {
        let link = match reader.path() { Some(file) => file_link(file.to_str()?), None => playlist::link(reader)? };
        Some(Box::new(player::Apple::new(&link, news)?))
    }

    fn show_playing(&self, now: &Playing) {
        // The panel is another app's until something plays here. After that it also hears of a song that failed.
        static OURS: AtomicBool = AtomicBool::new(false);
        if OURS.fetch_or(now.loaded, Relaxed) || now.loaded { panel::show(now) }
    }

    fn ask_server(&self, ask: &dyn Fn(&[u8]) -> Option<Answer>) -> Option<Answer> { CERTS.ask(ask) }
}

fn file_link(path: &str) -> String {
    let safe = |b: u8| b.is_ascii_alphanumeric() || b"/-._~".contains(&b);
    path.bytes().fold("file://".into(), |link, b| if safe(b) { link + &char::from(b).to_string() } else { format!("{link}%{b:02X}") })
}
