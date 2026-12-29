//! Windows. YouTube's files come in fragments, with an edit list and without an index of the fragments (`mfra`). In those
//! Windows finds no sound, only the end, so its player can't play them (rune#12158).

mod update;

use super::{Friends, Habits, Platform, Playing, Updates, bar::{self, Bar, Edge, Icon, Menu}, discord::DISCORD, panel};
use crate::{App, tray};
use rune::{AppHandle, SharedWindowSpec, WindowHandle, WindowOptions, raw_window_handle::RawWindowHandle};

pub struct Windows;

impl Platform for Windows {
    fn runs_already(&self) -> bool { !rune::is_headless() && !rune::single_instance(if cfg!(feature = "drive") { "dev.acomusic.app.drive" } else { "dev.acomusic.app" }) }

    fn attach(&self, app: rune::App<App>, handle: &AppHandle<App>) -> rune::App<App> {
        update::tidy();
        // The one Explorer shows for the exe, see build.rs.
        rune::set_app_icon_resource(1);
        let handle = handle.clone();
        // Closing the window leaves the music on. The icon in the taskbar brings it back, and quits.
        app.keep_running().on_close(|s, _| first_close(s))
            // Started again. Rune then shows the window, unless another one like the panel is there.
            .on_reopen(|s, _, _| { tray::close(s); false })
            .on_window(move |window| if let Some(w) = number(&window) { panel::listen(&handle, w) })
    }

    fn show_playing(&self, now: &Playing) { panel::show(now) }

    fn friends(&self) -> Option<&'static dyn Friends> { Some(&*DISCORD) }

    fn updates(&self) -> &'static dyn Updates { &update::Program }

    fn bar(&self) -> &'static dyn Bar { &Windows }

    fn habits(&self) -> Habits { Habits { reads_youtube: false, more_kinds: &["wma"], ..Habits::default() } }
}

/// The taskbar.
impl Bar for Windows {
    fn put(&self, app: &AppHandle<App>, picture: fn(u32) -> Vec<u8>, press: fn(&mut App), menu_opens: fn(&mut App), menu: Menu) -> Option<Box<dyn Icon>> {
        bar::put(app, picture, press, menu_opens, menu)
    }

    /// Windows cuts the corners and draws the line itself.
    fn edge(&self) -> Edge { Edge { round: 0.0, line: 0.0 } }

    fn window(&self, panel: SharedWindowSpec<App>, options: WindowOptions, at: Option<(f64, f64)>) -> SharedWindowSpec<App> {
        let options = options.transparent(false).windows(|w| w.tool_window(true).undecorated_shadow(true));
        bar::NoBar.window(panel, options, at).on_created(|window| round(&window))
    }
}

/// The window's number, for the calls below.
fn number(window: &WindowHandle) -> Option<isize> {
    match window.with_raw_handle(|h| h.as_raw()) { Ok(RawWindowHandle::Win32(w)) => Some(w.hwnd.get()), _ => None }
}

/// Gives the panel the corners, and with them the edge and the shadow, of Windows 11's own ones. Older ones have straight corners.
fn round(window: &WindowHandle) {
    #[link(name = "dwmapi")]
    unsafe extern "system" { fn DwmSetWindowAttribute(window: isize, which: u32, value: *const u32, size: u32) -> i32; }
    // SAFETY: a documented call on a live window. 33 is the kind of corners, and 2 are round ones.
    if let Some(w) = number(window) { unsafe { DwmSetWindowAttribute(w, 33, &2, 4) }; }
}

/// Windows 11 puts new icons out of sight. So the first time the window closes and the music goes on, the panel opens by
/// itself where the icon is, and never again. A Mac needs no such help, as the app stays in the Dock.
fn first_close(s: &mut App) {
    if rune::quitting() || !s.is_on() { return }
    let Some(shown) = rune::dirs::AppDirs::new("dev.acomusic.app").map(|d| d.data().join("icon-shown")) else { return };
    if !shown.exists() && std::fs::write(shown, "").is_ok() { tray::toggle(s) }
}
