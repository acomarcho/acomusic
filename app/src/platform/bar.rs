//! The menu bar or the taskbar, for the app's icon and the panel under it. `tray.rs` says what both do and draws the
//! panel, and each system puts them where they belong. By default there is no icon, and the panel only opens for pictures.

use crate::App;
use rune::{AppHandle, SharedWindowSpec, Tx, WindowOptions};

/// Puts the icon there through Rune.
#[cfg(any(target_os = "macos", windows))]
mod icon;
#[cfg(any(target_os = "macos", windows))]
pub use icon::put;

/// The words in the icon's menu, and what each does.
pub type Menu = &'static [(&'static str, fn(&mut App, &mut Tx))];

pub trait Bar: Sync {
    /// Puts the icon there. `picture` draws it so many pixels wide. A click does `press`, and `menu_opens` runs before the
    /// menu shows. Has to run on the UI thread.
    fn put(&self, _app: &AppHandle<App>, _picture: fn(u32) -> Vec<u8>, _press: fn(&mut App), _menu_opens: fn(&mut App), _menu: Menu) -> Option<Box<dyn Icon>> { None }

    /// How the panel's edge is drawn.
    fn edge(&self) -> Edge { Edge { round: 12.0, line: 1.0 } }

    /// The panel's window as this system wants it, with its top left corner `at` that place.
    fn window(&self, panel: SharedWindowSpec<App>, options: WindowOptions, at: Option<(f64, f64)>) -> SharedWindowSpec<App> {
        panel.options(match at { Some((x, y)) => options.position((x.round() as i32, y.round() as i32)), None => options })
    }

    /// All screens, the first one first.
    fn screens(&self) -> Vec<Screen> {
        rune::displays().iter().map(|d| {
            let (all @ [x, y, w, h], ((left, top), (wide, high))) = (d.native_bounds(), d.work_area());
            Screen { all, room: [left.into(), top.into(), wide.into(), high.into()], corner: (x + w, y + h), scale: d.scale, pixels: 1.0 }
        }).collect()
    }

    /// Where the pointer is, if it can tell which screen's icon was pressed.
    fn pointer(&self) -> Option<(f64, f64)> { None }
}

/// The icon while it is there.
pub trait Icon {
    /// Where the system says it is, in pixels.
    fn rect(&self) -> Option<[i32; 4]>;
    fn highlight(&self, on: bool);
}

/// The radius of its corners, and how thick the line around it is.
#[derive(Clone, Copy)]
pub struct Edge { pub round: f32, pub line: f32 }

/// A screen, in the unit windows are placed in: points on a Mac, pixels elsewhere.
pub struct Screen {
    pub all: [f64; 4],
    /// The part no bar covers.
    pub room: [f64; 4],
    /// Where the system has its icons.
    pub corner: (f64, f64),
    /// Units in a point.
    pub scale: f64,
    /// The system tells where the icon is in pixels. How many of this screen's are in a unit.
    pub pixels: f64,
}

pub struct NoBar;

impl Bar for NoBar {}
