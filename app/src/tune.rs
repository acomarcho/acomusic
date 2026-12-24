//! Pitch and speed: what the two can be, and the page to set them. At first there is a slider for each. A tap on a
//! value opens a text box for an exact one, with buttons for small steps.

use crate::{App, core::{Change, Tune}, icons, ui::*};
use rune::{Align, Drag, El, Icon, InputMode, Key, ScrollSpec, TextEdit, Tx, col, el, icon, row, text};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Dial { Pitch, Speed }
use Dial::{Pitch, Speed};

/// Values are whole semitones, or percent.
impl Dial {
    fn name(self) -> &'static str { match self { Pitch => "Pitch", Speed => "Speed" } }
    fn icon(self) -> &'static Icon { match self { Pitch => &icons::PITCH, Speed => &icons::SPEED } }
    fn key(self, part: &str) -> String { format!("{}-{part}", match self { Pitch => "pitch", Speed => "speed" }) }
    /// Lowest, normal and highest. The core has the last word on the ends.
    fn range(self) -> (i64, i64, i64) { match self { Pitch => (-7, 0, 7), Speed => (50, 100, 200) } }
    /// From one stop of the slider to the next.
    fn stop(self) -> i64 { match self { Pitch => 1, Speed => 50 } }
    /// How far a button or an arrow key goes.
    fn step(self) -> i64 { match self { Pitch => 1, Speed => 5 } }
    fn of(self, t: Tune) -> i64 { match self { Pitch => t.semitones, Speed => t.percent } }
    /// In the unit people know: semitones, or times as fast.
    fn plain(self, value: i64) -> f64 { match self { Pitch => value as f64, Speed => value as f64 / 100.0 } }

    fn show(self, value: i64) -> String {
        match self {
            Pitch if value > 0 => format!("+{value}"),
            Pitch if value < 0 => format!("\u{2212}{}", -value),
            Pitch => "0".into(),
            Speed => format!("{}\u{d7}", self.plain(value)),
        }
    }

    fn set(self, s: &mut App, value: i64) {
        let mut tune = s.library.tune;
        match self { Pitch => tune.semitones = value, Speed => tune.percent = value }
        if tune != s.library.tune { s.change(Change::Tune(tune)) }
    }

    fn step_by(self, s: &mut App, steps: i64) { self.set(s, self.of(s.library.tune) + steps * self.step()) }

    /// What someone typed, or `None` if it isn't a number.
    fn read(self, typed: &str) -> Option<i64> {
        let typed = typed.trim().replace(',', ".").replace('\u{2212}', "-");
        let number: f64 = typed.trim_end_matches(['x', 'X', '\u{d7}']).trim_end().parse().ok()?;
        number.is_finite().then(|| (number * if self == Speed { 100.0 } else { 1.0 }).round() as i64)
    }
}

/// Opens the text box, with everything selected so typing replaces it.
pub fn type_in(s: &mut App, d: Dial) {
    s.typing = Some(d);
    fill_in(s, d);
    s.typed.set_selection(0, s.typed.text.len());
    s.typed.focused = true;
}

fn fill_in(s: &mut App, d: Dial) { s.typed = TextEdit::new(d.plain(d.of(s.library.tune)).to_string()) }

/// Takes what is in the text box. Something that isn't a number changes nothing.
fn take(s: &mut App, d: Dial) {
    if let Some(value) = d.read(&s.typed.text) { d.set(s, value) }
    fill_in(s, d);
}

/// Takes the place of the cover.
pub fn page(s: &App, t: Theme) -> El {
    let reset = button(t, "tune-reset", "Back to normal", &icons::RETRY, true);
    let reset = if s.library.tune == Tune::default() { reset.opacity(0.0).inert() } else {
        reset.on_press(|s: &mut App| {
            s.typing = None;
            s.change(Change::Tune(Tune::default()));
        })
    };
    col().w_full().grow(1.0).min_h(0.0).items_center().scroll(ScrollSpec::default())
        .child(col().w_full().max_w(CARD).grow(1.0).justify_center().gap(XL).items_center().child(dial(s, t, Pitch)).child(dial(s, t, Speed)).child(reset))
}

/// The settings in short, for beside the song's clock. Nothing when the music plays as it was made.
pub fn summary(s: &App, t: Theme) -> Option<El> {
    let parts = [Pitch, Speed].into_iter().map(|d| (d, d.of(s.library.tune))).filter(|(d, now)| *now != d.range().1);
    let words = parts.map(|(d, now)| d.show(now)).collect::<Vec<_>>().join("  ");
    (!words.is_empty()).then(|| text(words).font(SMALL).color(t.text))
}

fn dial(s: &App, t: Theme, d: Dial) -> El {
    let ((low, rest, high), now) = (d.range(), d.of(s.library.tune));
    let part = move |value: i64| (value - low) as f32 / (high - low) as f32;
    let stops = (low..=high).step_by(d.stop() as usize).map(part);
    let slider = slider(t, stops, part(rest), part(now)).key(d.key("slider")).role("slider").label(d.name()).focusable(true)
        .range_value(d.plain(now), d.plain(low), d.plain(high))
        .on_drag(move |s: &mut App, g: &mut Drag, tx: &mut Tx| {
            let at = slid(g.x, g.w) * ((high - low) / d.stop()) as f32;
            // A quick finger can be gone before a move was told, so where it lets go counts too.
            if !g.cancelled() { d.set(s, low + at.round() as i64 * d.stop()) }
            if s.typing == Some(d) { fill_in(s, d) }
            tx.instant();
        })
        .on_step(move |s: &mut App, n, _: &mut Tx| d.step_by(s, n.into()))
        .on_step_limit(move |s: &mut App, end, _: &mut Tx| d.set(s, if end { high } else { low }));
    let name = row().grow(1.0).gap(M).center_y().child(icon(d.icon(), ICON).color(t.dim)).child(text(d.name()).font(BODY).color(t.text));
    let head = row().w_full().h(HIT).center_y().gap(S).child(name);
    let head = if s.typing == Some(d) { head.child(nudge(t, d, -1)).child(nudge(t, d, 1)).child(typed(s, t, d)) } else { head.child(value(t, d, now)) };
    col().w_full().gap(S).child(head).child(slider)
}

/// Width of a value and of its text box, so nothing moves when one turns into the other.
const VALUE: f32 = HIT * 2.0;

fn value(t: Theme, d: Dial, now: i64) -> El {
    el().key(d.key("value")).role("button").label(format!("{} {}, exact value", d.name(), d.show(now))).help("Exact value").focusable(true)
        .w(VALUE).h(HIT).center().radius(RADIUS).fill(t.raised).hover_fill(t.hover)
        .child(text(d.show(now)).font(TITLE).color(if now == d.range().1 { t.dim } else { t.text }))
        .on_press(move |s: &mut App, tx: &mut Tx| {
            type_in(s, d);
            tx.focus(d.key("typed"), false);
        })
}

fn typed(s: &App, t: Theme, d: Dial) -> El {
    // A phone's keys for decimals have no minus.
    let keys = match d { Pitch => InputMode::Text, Speed => InputMode::Decimal };
    let input = rune::text_input(&s.typed, TITLE).key(d.key("typed")).label(d.name()).placeholder(d.show(d.range().1), t.faint)
        .single_line().color(t.text).w_full().align(Align::Center).input_mode(keys)
        .on_edit(|s: &mut App| &mut s.typed)
        .on_input_key(|s: &mut App, e, _| {
            let gone = e.key == Key::Escape;
            if gone { s.typing = None }
            gone
        })
        .on_submit(move |s: &mut App, _: &mut Tx| {
            take(s, d);
            s.typing = None;
        })
        .on_focus_change(move |s: &mut App, on, _: &mut Tx| if !on && s.typing == Some(d) { take(s, d) })
        .on_step(move |s: &mut App, n, _: &mut Tx| {
            take(s, d);
            d.step_by(s, n.into());
            fill_in(s, d);
            s.typed.focused = true;
        });
    el().w(VALUE).h(HIT).px(S).center().radius(RADIUS).fill(t.raised).border(1.0, t.dim).child(input)
}

fn nudge(t: Theme, d: Dial, by: i64) -> El {
    let (name, i) = if by > 0 { ("Higher", &icons::PLUS) } else { ("Lower", &icons::MINUS) };
    let name = match (d, by > 0) { (Pitch, _) => name, (Speed, true) => "Faster", (Speed, false) => "Slower" };
    button(t, &d.key(if by > 0 { "up" } else { "down" }), name, i, true).on_press(move |s: &mut App| {
        take(s, d);
        d.step_by(s, by);
        fill_in(s, d);
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_values_are_read_kindly_and_nonsense_is_ignored() {
        for (typed, value) in [("1.15", Some(115)), (" 1,5 ", Some(150)), ("1.25\u{d7}", Some(125)), ("2x", Some(200)), (".75", Some(75)), ("1.005", Some(100)), ("99", Some(9900)), ("-1", Some(-100)), ("", None), ("fast", None), ("1.2.3", None), ("nan", None), ("inf", None)] {
            assert_eq!(Speed.read(typed), value, "{typed}");
        }
        for (typed, value) in [("3", Some(3)), ("+3", Some(3)), ("-7", Some(-7)), ("\u{2212}2", Some(-2)), ("1e99", Some(i64::MAX)), ("-", None)] {
            assert_eq!(Pitch.read(typed), value, "{typed}");
        }
    }

    #[test]
    fn values_are_short() {
        assert_eq!([Pitch.show(0), Pitch.show(4), Pitch.show(-4), Speed.show(100), Speed.show(50), Speed.show(115)], ["0", "+4", "\u{2212}4", "1\u{d7}", "0.5\u{d7}", "1.15\u{d7}"]);
    }
}
