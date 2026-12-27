//! What can be set about the app. Each setting is one row in here.

use super::*;

pub fn page(s: &App, f: &Frame) -> El {
    let head = row().key("title").w_full().h(HIT).center_y().child(text("Settings").font(TITLE).color(f.t.text));
    super::page(f, Some(head), scroll("settings").children(rows(s, f)))
}

#[cfg(target_os = "android")]
fn rows(_: &App, _: &Frame) -> Vec<El> { vec![] }

#[cfg(not(target_os = "android"))]
fn rows(s: &App, f: &Frame) -> Vec<El> {
    vec![setting(f, "discord", "Show on Discord", "Friends see the song you play.", s.library.discord, App::set_discord)]
}

/// Something that is on or off. All of the row can be pressed.
#[cfg(not(target_os = "android"))]
fn setting(f: &Frame, key: &str, name: &str, hint: &str, on: bool, set: fn(&mut App, bool)) -> El {
    row().key(key.to_owned()).role("switch").label(name.to_owned()).checked(on).focusable(true)
        .w_full().h(ROW).px(S).gap(M).center_y().radius(RADIUS).hover_fill(f.t.raised)
        .child(names(f.t, name, hint)).child(switch(f.t, on))
        .on_press(move |s: &mut App| set(s, !on))
}
