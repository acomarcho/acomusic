//! A stand-in for Discord in scripted runs, inside of the app's own process but behind a real socket or pipe.

use crate::{App, core::Change, platform::discord::{Wire, Wires, standin::Standin}};
use std::{path::PathBuf, sync::Mutex, time::{SystemTime, UNIX_EPOCH}};

static HERE: Mutex<Option<Standin>> = Mutex::new(None);

/// Where it listens, and the only place where a scripted run looks for Discord.
pub fn place() -> PathBuf {
    Wires.own_place(&PathBuf::from(std::env::var_os("RUNE_DIRS_ROOT").unwrap_or_default()), &format!("acomusic-{}", std::process::id()))
}

pub fn act(s: &mut App, what: &str, note: &dyn Fn(&str)) {
    let mut here = HERE.lock().unwrap();
    match what {
        "on" | "off" => s.set(Change::Discord(what == "on")),
        "start" => *here = Some(Standin::start(place(), false)),
        "quit" => *here = None,
        "log" => {
            let Some(seen) = here.as_ref().map(Standin::seen) else { return note("WRONG: no Discord") };
            let wrong = if seen.too_fast() || !seen.refused.is_empty() { "WRONG: " } else { "" };
            note(&format!("{wrong}{} calls, {} updates, {} clears, refused {:?}, shows {:?}", seen.calls, seen.updates.len(), seen.clears.len(), seen.refused, seen.profile));
        }
        _ => super::unknown(what),
    }
}

/// Whether friends see the current song and its place, or nothing at all.
pub fn see(s: &App) -> Option<bool> {
    let profile = HERE.lock().unwrap().as_ref()?.seen().profile?;
    // The rest of the message comes after the activity.
    let begins = profile.split("\"start\":").nth(1).and_then(|x| x.split([',', '}']).next()).and_then(|x| x.parse::<f64>().ok());
    let clock = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs_f64();
    let right = begins.is_some_and(|ms| ((clock - ms / 1000.0) * s.playback.speed() - s.playback.time()).abs() < 2.5);
    Some(right && s.song().is_some_and(|song| profile.contains(&song.id)))
}
