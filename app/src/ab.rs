//! Repeats a part of the song, from one moment to another: what such a loop can be, and its part of the panel in
//! `tune.rs`. How it sounds is up to the players.

use crate::{App, icons, tune::{self, Field}, ui::*};
use rune::{Drag, El, Phase, Tx, col, el, icon, row, text};

/// Seconds a loop has at least. Anything shorter is a buzz.
pub const SHORT: f64 = 0.5;
/// This close to the end of the song is its end.
const NEAR: f64 = 0.05;

/// In seconds of the song. Without `to` it goes to the song's end, whose length is only known for sure once it plays.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Loop { pub from: f64, pub to: Option<f64> }

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum End { From, To }
use End::{From, To};

/// What the loop is before anything is set.
const WHOLE: Loop = Loop { from: 0.0, to: None };

impl Loop {
    /// Where it goes back, in a song this long.
    pub fn end(self, all: f64) -> f64 { self.to.map_or(all, |to| to.min(all)) }

    /// Seconds into the song after which it counts as played, for a loop that never gets as far as `usual`.
    pub fn noted(self, usual: f64, all: f64) -> f64 { usual.min((self.from + self.end(all)) / 2.0) }

    pub fn holds(self, at: f64, all: f64) -> bool { (self.from..self.end(all)).contains(&at) }

    /// With one end put at `at`, by hand or by ear. That one counts, so the other makes room: an end behind it goes to where
    /// the song begins or ends, and one that is too close moves away.
    fn put(self, which: End, at: f64, all: f64) -> Loop {
        // A length that isn't known yet limits nothing.
        let all = if all > 0.0 { all } else { f64::MAX };
        match which {
            From => {
                let from = at.clamp(0.0, (all - SHORT).max(0.0));
                Loop { from, to: self.to.filter(|to| *to > from).map(|to| to.max(from + SHORT)).filter(|to| *to < all - NEAR) }
            }
            To => {
                let from = if self.from < at { self.from } else { 0.0 };
                let to = at.max(SHORT).min(all);
                Loop { from: from.min(to - SHORT).max(0.0), to: Some(to).filter(|to| *to < all - NEAR) }
            }
        }
    }

    /// The same while a finger pulls it along the line. There it stops at the other end.
    fn pull(self, which: End, at: f64, all: f64) -> Loop {
        self.put(which, match which { From => at.min(self.end(all) - SHORT), To => at.max(self.from + SHORT) }, all)
    }

    fn at(self, which: End, all: f64) -> f64 { match which { From => self.from, To => self.end(all) } }
}

impl End {
    pub fn name(self) -> &'static str { match self { From => "Loop start", To => "Loop end" } }
    pub fn key(self, part: &str) -> String { format!("loop-{}-{part}", match self { From => "from", To => "to" }) }
    /// Everybody knows these two from tape machines.
    fn letter(self) -> &'static str { match self { From => "A", To => "B" } }

    /// As it is written in the text box.
    pub fn show(self, s: &App) -> String {
        let l = now(s);
        // The song's own end reads as it does everywhere else.
        if self == To && l.to.is_none() { return time(s.playback.duration().ceil() as u64) }
        exact(l.at(self, s.playback.duration()))
    }

    pub fn set(self, s: &mut App, at: f64) {
        let new = now(s).put(self, at, s.playback.duration());
        s.set_loop(Some(new));
    }

    pub fn step_by(self, s: &mut App, secs: i64) {
        let all = s.playback.duration();
        let new = now(s).pull(self, now(s).at(self, all) + secs as f64, all);
        if new != now(s) { s.set_loop(Some(new)) }
    }
}

/// The loop as it shows, also while a finger still holds one end of it.
pub fn shown(s: &App) -> Option<Loop> { s.pulled.map(|(_, l)| l).or(s.playback.looped()) }

fn now(s: &App) -> Loop { shown(s).unwrap_or(WHOLE) }

impl App {
    pub fn set_loop(&mut self, looped: Option<Loop>) {
        self.pulled = None;
        // Switching it off is no reason to stop waiting for the rest of a list.
        self.waiting &= looped.is_none();
        self.playback.set_loop(looped, &self.handle);
    }

    /// Another song begins, and the loop was a part of the one before.
    pub fn forget_loop(&mut self) {
        self.pulled = None;
        if matches!(self.typing, Some(Field::Loop(_))) { self.typing = None }
        self.playback.forget_loop();
    }
}

/// With a tenth where there is one, because by ear a second is long. "1:23" and "1:23.4".
fn exact(secs: f64) -> String {
    let tenths = (secs * 10.0).round() as u64;
    let whole = time(tenths / 10);
    if tenths % 10 == 0 || tenths >= 36_000 { whole } else { format!("{whole}.{}", tenths % 10) }
}

/// Seconds of what someone typed, like "1:23", "1:02:03.5" or "83". `None` for anything else.
pub fn read(typed: &str) -> Option<f64> {
    let typed = typed.trim().replace(',', ".");
    let parts: Vec<&str> = typed.split(':').collect();
    let (secs, rest) = parts.split_last()?;
    let digits = |x: &str| !x.is_empty() && x.bytes().all(|b| b.is_ascii_digit());
    if rest.len() > 2 || !rest.iter().all(|x| digits(x)) || !secs.bytes().all(|b| b.is_ascii_digit() || b == b'.') { return None }
    let above = rest.iter().try_fold(0.0, |all, x| Some(all * 60.0 + x.parse::<f64>().ok()?))?;
    Some(above * 60.0 + secs.parse::<f64>().ok()?).filter(|x| x.is_finite())
}

/// Both ends in short, for beside the artist.
pub fn summary(s: &App, t: Theme) -> Option<El> {
    let l = shown(s)?;
    let end = l.to.unwrap_or(s.playback.duration().ceil());
    Some(row().center_y().gap(S / 2.0).child(icon(&icons::LOOP, SMALL.size).color(t.dim).opacity(0.7))
        .child(text(format!("{}\u{2013}{}", time(l.from as u64), time(end as u64))).font(digits(SMALL)).color(t.dim)))
}

/// The third part of the panel.
pub fn part(s: &App, t: Theme) -> El {
    // Its visible part is smaller than what a thumb hits, so the gaps around it are too.
    let off = shown(s).map(|_| step(t, "loop-off", "Loop off", &icons::CLOSE).ml(-S).mr(-S).on_press(|s: &mut App| {
        s.typing = None;
        s.set_loop(None);
    }));
    let typing = matches!(s.typing, Some(Field::Loop(_)));
    let dash = el().h(HIT).center().child(text("\u{2013}").font(BODY).color(t.faint));
    let head = row().w_full().center_y().gap(S)
        .child(icon(&icons::LOOP, M).color(t.dim)).child(text("Loop").font(BODY).color(t.text).grow(1.0))
        .children(off).child(stepper(t, value(s, t, From), dash, value(s, t, To), typing));
    let line = row().w_full().center_y().gap(S).child(here(t, From).ml(-S)).child(line(s, t)).child(here(t, To).mr(-S));
    col().w_full().px(L).pt(M).pb(M).gap(S).child(head).child(line)
}

fn value(s: &App, t: Theme, which: End) -> El {
    if s.typing == Some(Field::Loop(which)) { return tune::typed(s, t, Field::Loop(which)) }
    let set = shown(s).is_some_and(|l| match which { From => l.from > 0.0, To => l.to.is_some() });
    tune::value(t, Field::Loop(which), which.show(s), set)
}

/// Puts one end where the music is right now.
fn here(t: Theme, which: End) -> El {
    let label = match which { From => "Start here", To => "End here" };
    letter(t, &which.key("here"), label, which.letter()).on_press(move |s: &mut App| {
        s.typing = None;
        let at = s.playback.heard();
        which.set(s, at);
    })
}

/// The song from end to end. Whichever end of the loop is nearer comes along with the finger.
fn line(s: &App, t: Theme) -> El {
    let (l, all) = (now(s), s.playback.duration());
    let part = |at: f64| if all > 0.0 { (at / all).clamp(0.0, 1.0) as f32 } else { 0.0 };
    let (from, to) = (part(l.from), if all > 0.0 { part(l.end(all)) } else { 1.0 });
    // For the keyboard and a screen reader. The pointer has the whole line.
    let handle = |which: End, at: f32| {
        let room = |share: f32| el().grow(share).min_w(0.0);
        let own = el().key(which.key("slider")).role("slider").label(which.name()).range_value(l.at(which, all), 0.0, all.max(1.0)).size(LINE, L)
            .on_step(move |s: &mut App, n, _: &mut Tx| which.step_by(s, n.into()))
            .on_step_limit(move |s: &mut App, end, _: &mut Tx| which.step_by(s, if end { i64::from(i32::MAX) } else { i64::from(i32::MIN) }));
        row().absolute(0.0, 0.0).w_full().h(HIT).center_y().child(room(at)).child(own).child(room(1.0 - at))
    };
    let pull = el().key("loop-line").absolute(0.0, 0.0).w_full().h(HIT).on_drag(move |s: &mut App, g: &mut Drag, tx: &mut Tx| {
        let all = s.playback.duration();
        if all <= 0.0 { return }
        let at = f64::from(slid(g.x, g.w)) * all;
        let old = now(s);
        let which = match (g.phase, s.pulled) {
            (_, Some((which, _))) => which,
            (Phase::Down, None) => if (at - old.from).abs() < (at - old.end(all)).abs() { From } else { To },
            // Gone when another song began under the finger.
            _ => return,
        };
        let new = old.pull(which, at, all);
        s.pulled = Some((which, new));
        if g.phase == Phase::Up {
            s.pulled = None;
            if !g.cancelled() { s.set_loop(Some(new)) }
        }
        if s.typing == Some(Field::Loop(which)) { tune::fill_in(s, Field::Loop(which)) }
        tx.instant();
    });
    ruler(t, all as f32, (from, to), shown(s).is_some(), part(s.playback.time())).grow(1.0).min_w(0.0)
        .child(handle(From, from)).child(handle(To, to)).child(pull)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: f64 = 200.0;
    fn between(from: f64, to: f64) -> Loop { Loop { from, to: Some(to) } }

    #[test]
    fn the_end_that_is_set_counts_and_the_other_makes_room() {
        let old = between(60.0, 80.0);
        for (which, at, new) in [
            (From, 70.0, between(70.0, 80.0)), (To, 70.0, between(60.0, 70.0)),
            // Start after end, and end before start.
            (From, 100.0, Loop { from: 100.0, to: None }), (To, 30.0, between(0.0, 30.0)),
            (From, 80.0, Loop { from: 80.0, to: None }), (To, 60.0, between(0.0, 60.0)),
            // Too short.
            (From, 79.9, between(79.9, 80.4)), (To, 60.1, between(59.6, 60.1)), (To, 0.1, between(0.0, 0.5)),
            // Out of the song, and its very end.
            (From, -5.0, between(0.0, 80.0)), (From, 999.0, Loop { from: 199.5, to: None }), (To, 999.0, Loop { from: 60.0, to: None }), (To, 199.98, Loop { from: 60.0, to: None }),
        ] {
            let is = old.put(which, at, ALL);
            let same = (is.from - new.from).abs() < 1e-9 && is.to.zip(new.to).map_or(is.to == new.to, |(a, b)| (a - b).abs() < 1e-9);
            assert!(same, "{which:?} at {at}: {is:?} should be {new:?}");
            assert!(is.end(ALL) - is.from >= SHORT - 1e-9);
        }
        // While the length isn't known.
        assert_eq!(WHOLE.put(To, 90.0, 0.0).put(From, 30.0, 0.0), between(30.0, 90.0));
    }

    #[test]
    fn a_pulled_end_stops_at_the_other_one() {
        let old = between(60.0, 80.0);
        assert_eq!(old.pull(From, 150.0, ALL), between(79.5, 80.0));
        assert_eq!(old.pull(To, 0.0, ALL), between(60.0, 60.5));
        assert_eq!(WHOLE.pull(From, 999.0, ALL), Loop { from: 199.5, to: None });
        assert_eq!(old.pull(To, 400.0, ALL), Loop { from: 60.0, to: None });
    }

    #[test]
    fn a_short_loop_counts_as_played_too() {
        assert_eq!([between(0.0, 4.0), between(1.0, 2.0), between(60.0, 80.0), WHOLE].map(|l| l.noted(5.0, ALL)), [2.0, 1.5, 5.0, 5.0]);
    }

    #[test]
    fn times_are_read_kindly_and_shown_in_short() {
        for (typed, secs) in [("1:23", Some(83.0)), (" 1:23.5 ", Some(83.5)), ("1:23,5", Some(83.5)), ("83", Some(83.0)), ("0:05", Some(5.0)), ("1:02:03", Some(3723.0)), ("1:75", Some(135.0)), (".5", Some(0.5)),
            ("", None), (":", None), ("1:", None), (":30", None), ("-1", None), ("1:-5", None), ("a", None), ("1e9", None), ("1:2:3:4", None), ("1.2.3", None), ("nan", None)] {
            assert_eq!(read(typed), secs, "{typed}");
        }
        assert_eq!([83.0, 83.44, 59.96, 0.0, 3723.4].map(exact), ["1:23", "1:23.4", "1:00", "0:00", "1:02:03"]);
    }
}
