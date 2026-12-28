//! Windows. YouTube's files come in fragments, with an edit list and without an index of the fragments (`mfra`). In those
//! Windows finds no sound, only the end, so its player can't play them (rune#12158).

use super::{Habits, Platform, Playing, panel};
use crate::{App, tray};
use rune::{AppHandle, raw_window_handle::RawWindowHandle};

pub struct Windows;

impl Platform for Windows {
    fn attach(&self, app: rune::App<App>, handle: &AppHandle<App>) -> rune::App<App> {
        // The one Explorer shows for the exe, see build.rs.
        rune::set_app_icon_resource(1);
        tray::start(handle);
        let handle = handle.clone();
        // Closing the window leaves the music on. The icon in the taskbar brings it back, and quits.
        app.keep_running().on_close(|s, _| tray::first_close(s))
            // Started again. Rune then shows the window, unless another one like the panel is there.
            .on_reopen(|s, _, _| { tray::close(s); false })
            .on_window(move |window| if let Ok(RawWindowHandle::Win32(w)) = window.with_raw_handle(|h| h.as_raw()) { panel::listen(&handle, w.hwnd.get()) })
    }

    fn show_playing(&self, now: &Playing) { panel::show(now) }

    fn habits(&self) -> Habits { Habits { reads_youtube: false, more_kinds: &["wma"], ..Habits::default() } }
}
