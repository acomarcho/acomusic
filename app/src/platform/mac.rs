//! macOS: songs as playlists, the Now Playing panel, the menu bar, the certificates of the Mac, and new versions.

mod update;

use super::{Answer, Friends, Platform, Playing, Updates, bar::{self, Bar, Icon, Menu, Screen}, certs::Certs, discord::DISCORD, panel, playlist};
use crate::{App, core, sound::Reader};
use rune::{AppHandle, MediaSource, SharedWindowSpec, WindowOptions};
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
        panel::listen(handle, 0);
        // Closing the window leaves the music on. A Dock click or the icon in the menu bar brings it back, Cmd+Q quits.
        app.keep_running()
    }

    fn source(&self, reader: &Arc<Reader>) -> Option<MediaSource> {
        Some(match reader.path() { Some(file) => MediaSource::File(file.into()), None => MediaSource::Url(playlist::link(reader)?) })
    }

    fn show_playing(&self, now: &Playing) { panel::show(now) }

    fn friends(&self) -> Option<&'static dyn Friends> { Some(&*DISCORD) }

    fn updates(&self) -> &'static dyn Updates { &update::Bundle }

    fn bar(&self) -> &'static dyn Bar { &Mac }

    fn ask_server(&self, ask: &dyn Fn(&[u8]) -> Option<Answer>) -> Option<Answer> { CERTS.ask(ask) }
}

/// The menu bar, at the top of every screen. Windows are placed in points.
impl Bar for Mac {
    fn put(&self, app: &AppHandle<App>, picture: fn(u32) -> Vec<u8>, press: fn(&mut App), menu_opens: fn(&mut App), menu: Menu) -> Option<Box<dyn Icon>> {
        bar::put(app, picture, press, menu_opens, menu)
    }

    fn window(&self, panel: SharedWindowSpec<App>, options: WindowOptions, at: Option<(f64, f64)>) -> SharedWindowSpec<App> {
        let round = self.edge().round;
        let panel = panel.options(options.macos(|m| m.shadow(true).corner_radius(round)));
        match at { Some(at) => panel.logical_position(at), None => panel }
    }

    fn screens(&self) -> Vec<Screen> {
        rune::displays().iter().map(|d| {
            let (all @ [x, y, w, _], ((left, top), (wide, high))) = (d.native_bounds(), d.work_area());
            Screen { all, room: [left.into(), top.into(), wide.into(), high.into()].map(|n: f64| n / d.scale), corner: (x + w, y), scale: 1.0, pixels: d.scale }
        }).collect()
    }

    /// In points from the top left of the first screen.
    fn pointer(&self) -> Option<(f64, f64)> {
        use rune_objc::{AnyObject, CGPoint, CGRect, NSUInteger, class, msg_send};
        // SAFETY: documented getters on the main thread. There is always a first screen.
        unsafe {
            let at: CGPoint = msg_send![class!(NSEvent), mouseLocation];
            let screens: *const AnyObject = msg_send![class!(NSScreen), screens];
            let first: *const AnyObject = msg_send![screens, objectAtIndex: 0 as NSUInteger];
            let frame: CGRect = msg_send![first, frame];
            Some((at.x, frame.size.height - at.y))
        }
    }
}
