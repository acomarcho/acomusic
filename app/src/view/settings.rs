//! What can be set about the app. Each setting is one entry in `ALL`.

use super::*;
use crate::{Library, platform::System};

struct Setting {
    key: &'static str,
    name: &'static str,
    hint: &'static str,
    /// Whether this system has what it is about.
    there: fn(System) -> bool,
    on: fn(&Library) -> bool,
    change: fn(bool) -> Change,
}

static ALL: [Setting; 1] = [Setting {
    key: "discord", name: "Show on Discord", hint: "Friends see the song you play.",
    there: |system| system.friends().is_some(), on: |library| library.discord, change: Change::Discord,
}];

fn all(s: &App) -> impl Iterator<Item = &'static Setting> { ALL.iter().filter(|x| (x.there)(s.system)) }

/// There is something to set.
pub fn any(s: &App) -> bool { all(s).next().is_some() }

pub fn page(s: &App, f: &Frame) -> El {
    let head = row().key("title").w_full().h(HIT).center_y().child(text("Settings").font(TITLE).color(f.t.text));
    super::page(f, Some(head), scroll("settings").children(all(s).map(|x| x.row(f, (x.on)(&s.library)))))
}

impl Setting {
    /// All of the row can be pressed.
    fn row(&self, f: &Frame, on: bool) -> El {
        let change = self.change;
        row().key(self.key).role("switch").label(self.name).checked(on).focusable(true)
            .w_full().h(ROW).px(S).gap(M).center_y().radius(RADIUS).hover_fill(f.t.raised)
            .child(names(f.t, self.name, self.hint)).child(switch(f.t, on))
            .on_press(move |s: &mut App| s.set(change(!on)))
    }
}
