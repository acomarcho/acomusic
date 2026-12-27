//! How loud the user wants it: one speaker button, and a slider that is only there while someone uses it.

use crate::{App, core::{Change, Volume}, icons, ui::*};
use rune::{Align, Drag, El, Phase, Side, Tx, WheelEvent, row};
use std::time::{Duration, Instant};

/// From one mark of the slider to the next, and how far an arrow key or a notch of the wheel goes.
const STEP: i64 = 5;
/// How long the slider stays once nobody uses it. Long enough to move the pointer from the button onto it.
const LINGER: Duration = Duration::from_millis(900);
/// Points of a trackpad for one hundredth.
const POINTS: f32 = 3.0;

impl Volume {
    /// What every sample is multiplied with. The ear hears ratios, so a plain factor would do nearly nothing in the upper
    /// half. With a cube, half way is 18 dB down, which sounds like about a third as loud, and every step is one to hear.
    pub fn gain(self) -> f32 { if self.muted { 0.0 } else { (self.level as f32 / 100.0).powi(3) } }

    fn is_silent(self) -> bool { self.muted || self.level == 0 }
}

#[derive(Default)]
pub struct Loudness {
    pub now: Volume,
    /// The key of the button whose slider is out.
    by: Option<&'static str>,
    /// The pointer is on the button, on the slider, or drags it.
    on_button: bool,
    on_slider: bool,
    held: bool,
    used: Option<Instant>,
    /// Part of a hundredth that a wheel or a trackpad has gone.
    rest: f32,
}

impl Loudness {
    fn is_used(&self) -> bool { self.on_button || self.on_slider || self.held }

    /// Shows the slider of this button for a moment.
    fn show(&mut self, by: &'static str) { (self.by, self.used) = (Some(by), Some(Instant::now())) }
}

/// Changes what is heard at once. `end_volume` saves it.
fn hear(s: &mut App, new: Volume) {
    s.volume.now = new;
    s.playback.set_gain(new.gain(), &s.handle);
}

fn set(s: &mut App, level: i64) {
    hear(s, Volume { level: level.clamp(0, 100), muted: false });
}

/// Louder or quieter by this much. What is muted can't get quieter, and stays so.
fn turn(s: &mut App, by: &'static str, much: i64) {
    let now = s.volume.now;
    if much > 0 || much < 0 && !now.muted { set(s, now.level + much) }
    s.volume.show(by);
}

/// The Home and End keys.
fn turn_all(s: &mut App, by: &'static str, up: bool) {
    set(s, if up { 100 } else { 0 });
    s.volume.show(by);
}

/// Mutes, or brings back what was there. From nothing at all to a third as loud.
fn press(s: &mut App) {
    let now = s.volume.now;
    hear(s, if now.level == 0 { Volume { level: 50, muted: false } } else { Volume { muted: !now.muted, ..now } });
}

impl App {
    /// Saves the volume once it stands still, and puts the slider away once nobody uses it. True when it went.
    pub fn end_volume(&mut self, tx: &mut Tx) -> bool {
        if self.volume.by.is_none() { return false }
        // What is under the pointer may have gone without a word, with the page it was on.
        if self.open != (self.volume.by == Some(OPEN)) { (self.volume.on_button, self.volume.on_slider, self.volume.held) = Default::default() }
        else if let Some(left) = self.volume.used.and_then(|at| LINGER.checked_sub(at.elapsed())) {
            tx.wake_after(left);
            return false;
        }
        self.save_volume();
        if self.volume.is_used() { return false }
        self.volume.by = None;
        true
    }

    /// Also when the app quits, which may be right after a change.
    pub fn save_volume(&mut self) {
        if self.library.volume != self.volume.now { self.change(Change::Volume(self.volume.now)) }
    }
}

/// The keys of the button along the bottom of the window, and of the one in the open player.
pub const BAR: &str = "bar-volume";
pub const OPEN: &str = "volume";

/// A press mutes. The wheel over it and the arrow keys change the volume.
pub fn button(s: &App, t: Theme, key: &'static str) -> Option<El> {
    if !s.system.has_volume() { return None }
    let now = s.volume.now;
    let i = if now.is_silent() { &icons::MUTED } else if now.level < 50 { &icons::QUIET } else { &icons::LOUD };
    let level = if now.muted { 0 } else { now.level };
    // Its slider is there instead of a tooltip. That one is for the pointer only, so this has the number for a screen reader.
    Some(crate::ui::button(t, key, if now.is_silent() { "Unmute" } else { "Mute" }, i, now.is_silent()).help("")
        .range_value(level as f64, 0.0, 100.0).a11y_value(format!("{level}%"))
        .on_press(move |s: &mut App| { press(s); s.volume.show(key) })
        .on_step(move |s: &mut App, n, _: &mut Tx| turn(s, key, i64::from(n) * STEP))
        .on_step_limit(move |s: &mut App, end, _: &mut Tx| turn_all(s, key, end))
        .on_wheel(move |s: &mut App, e, _| wheel(s, key, e))
        .on_hover_change(move |s: &mut App, over, _: &mut Tx| { s.volume.on_button = over; s.volume.show(key) }))
}

fn wheel(s: &mut App, by: &'static str, e: WheelEvent) -> bool {
    // A fine wheel sends parts of a notch, and a fast one several at once.
    s.volume.rest += e.ticks.map_or(e.dy / POINTS, |notches| notches * STEP as f32);
    let whole = s.volume.rest.trunc();
    s.volume.rest -= whole;
    turn(s, by, whole as i64);
    true
}

/// The slider in a small card at its button, on top of everything.
pub fn slider(s: &App, t: Theme) -> Option<El> {
    let by = s.volume.by?;
    let now = s.volume.now;
    let at = if now.muted { 0.0 } else { now.level as f32 / 100.0 };
    let line = scale(t, (100 / STEP) as usize + 1, |i| i % 10 == 0, 0.0, at).key("volume-slider")
        .on_drag(|s: &mut App, g: &mut Drag, tx: &mut Tx| {
            if !g.cancelled() { set(s, (slid(g.x, g.w) * 100.0).round() as i64) }
            s.volume.held = g.phase != Phase::Up;
            s.volume.used = Some(Instant::now());
            tx.instant();
        });
    let card = row().w(WIDTH).h(HIT).px(M).center_y().radius(RADIUS).fill(t.raised).border(1.0, t.line).child(line);
    // Above the button in the bar, below the one at the top. The space between belongs to it, or the pointer would leave it there.
    let side = if by == BAR { Side::Top } else { Side::Bottom };
    Some(row().key("volume-card").py(S / 2.0).child(card).anchored(by, side, Align::Center, 0.0)
        .on_wheel(move |s: &mut App, e, _| wheel(s, by, e))
        .on_hover_change(|s: &mut App, over, _: &mut Tx| (s.volume.on_slider, s.volume.used) = (over, Some(Instant::now()))))
}

const WIDTH: f32 = 176.0;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_step_can_be_heard_and_none_is_a_leap() {
        let db = |level| 20.0 * Volume { level, muted: false }.gain().log10();
        assert_eq!((db(100), Volume { level: 0, muted: false }.gain(), Volume { level: 80, muted: true }.gain()), (0.0, 0.0, 0.0));
        assert!((-18.5..-17.5).contains(&db(50)), "{}", db(50));
        // In the part people use, one step is between about 1 and 6 dB.
        for level in (25..=100).step_by(5) { assert!((1.2..6.0).contains(&(db(level) - db(level - 5))), "{level}: {}", db(level) - db(level - 5)) }
    }
}
