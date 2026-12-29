//! What can be set about the app. Each setting is one entry in `ALL`. Below them is the version, and the way to a new one.

use super::*;
use crate::{Library, platform::System, updates::{Step, VERSION}};

struct Setting {
    key: &'static str,
    name: &'static str,
    hint: &'static str,
    /// Whether this system has what it is about.
    there: fn(System) -> bool,
    on: fn(&Library) -> bool,
    change: fn(bool) -> Change,
}

static ALL: [Setting; 2] = [Setting {
    key: "discord", name: "Show on Discord", hint: "Friends see the song you play.",
    there: |system| system.friends().is_some(), on: |library| library.discord, change: Change::Discord,
}, Setting {
    key: "updates", name: "Check for updates", hint: "Asks GitHub a few times a day.",
    there: |_| true, on: |library| library.updates, change: Change::Updates,
}];

fn all(s: &App) -> impl Iterator<Item = &'static Setting> { ALL.iter().filter(|x| (x.there)(s.system)) }

pub fn page(s: &App, f: &Frame) -> El {
    let head = row().key("title").w_full().h(HIT).center_y().child(text("Settings").font(TITLE).color(f.t.text));
    super::page(f, Some(head), scroll("settings").children(all(s).map(|x| x.row(f, (x.on)(&s.library)))).child(version(s, f)))
}

/// The version that runs. When there is a newer one, a press on the row does what comes next.
fn version(s: &App, f: &Frame) -> El {
    let line = |name: &str, hint: &str| row().key("version").w_full().h(ROW).px(S).gap(M).center_y().radius(RADIUS).child(names(f.t, name, hint));
    let Some(newer) = &s.updates.newer else {
        return line(&format!("acomusic {VERSION}"), if s.updates.looked.is_some() { "Up to date" } else { "" });
    };
    let new = &newer.update.version;
    let (update, have) = (format!("Update to {new}"), format!("You have {VERSION}"));
    let (name, hint, i) = match &newer.step {
        Step::Found => (update, have, Some(&icons::DOWNLOAD)),
        Step::Failed(why) => (update, sentence(why), Some(&icons::RETRY)),
        Step::Coming(part) => (format!("Getting {new}"), format!("{:.0}%", part * 100.0), None),
        Step::Placing => (format!("Installing {new}"), s.system.updates().note().into(), None),
        Step::Ready => (format!("Restart to use {new}"), "It is installed".into(), Some(&icons::RETRY)),
        Step::Page => (format!("Download {new}"), have, Some(&icons::LINK)),
    };
    let Some(i) = i else { return line(&name, &hint) };
    line(&name, &hint).role("button").label(name).focusable(true).hover_fill(f.t.raised)
        .child(icon(i, ICON).color(f.t.text)).on_press(|s: &mut App, tx: &mut Tx| s.press_update(tx))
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
