//! Linux. Its player is GStreamer, and many systems come without the part of it that knows YouTube's files (AAC). Ours
//! needs nothing but a sound server.

#[path = "mpris.rs"]
mod mpris;
mod update;

use super::{Friends, Habits, Platform, Playing, Updates, discord::DISCORD};
use crate::App;
use rune::AppHandle;

pub struct Linux;

impl Platform for Linux {
    fn attach(&self, app: rune::App<App>, handle: &AppHandle<App>) -> rune::App<App> {
        update::remember_place();
        // Tests and pictures don't belong on anyone's desktop.
        if !rune::is_headless() { mpris::start(handle) }
        // A desktop that hands media keys to MPRIS keeps them from the window, so these are for one that doesn't.
        app.media_keys()
    }

    fn show_playing(&self, now: &Playing) { mpris::show(now) }

    fn friends(&self) -> Option<&'static dyn Friends> { Some(&*DISCORD) }

    fn updates(&self) -> &'static dyn Updates { &update::Archive }

    fn habits(&self) -> Habits { Habits { reads_youtube: false, ..Habits::default() } }
}
