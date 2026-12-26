//! Windows. YouTube's files come in fragments, with an edit list and without an index of the fragments (`mfra`). In those
//! Windows finds no sound, only the end, and its player keeps silent without an error: rune#12158.

use super::{Habits, Platform};
use crate::App;
use rune::AppHandle;

pub struct Windows;

impl Platform for Windows {
    fn attach(&self, app: rune::App<App>, _: &AppHandle<App>) -> rune::App<App> {
        // The one Explorer shows for the exe, see build.rs.
        rune::set_app_icon_resource(1);
        app.media_keys()
    }

    fn habits(&self) -> Habits { Habits { reads_youtube: false, ..Habits::default() } }
}
