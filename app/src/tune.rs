//! Pitch and speed: what the two can be, and the page to set them, which has the loop of `ab.rs` too. There is a slider
//! for each, with buttons for small steps around the value. A tap on the value opens a text box for an exact one.

use crate::{App, ab::{self, End}, core::{Change, Tune}, icons, ui::*};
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
    /// From one mark of the slider to the next, and how far a button or an arrow key goes.
    fn step(self) -> i64 { match self { Pitch => 1, Speed => 5 } }
    /// The values written under the slider. Their marks are longer.
    fn named(self) -> &'static [i64] { match self { Pitch => &[-7, 0, 7], Speed => &[50, 100, 150, 200] } }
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

/// What can be typed in.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Field { Dial(Dial), Loop(End) }

impl Field {
    fn name(self) -> &'static str { match self { Field::Dial(d) => d.name(), Field::Loop(e) => e.name() } }
    /// Width of a value and of its text box, so nothing moves when one turns into the other. A time can be as long as "1:23:45".
    fn width(self) -> f32 { match self { Field::Dial(_) => HIT + M, Field::Loop(_) => HIT + M + S } }
    fn key(self, part: &str) -> String { match self { Field::Dial(d) => d.key(part), Field::Loop(e) => e.key(part) } }
    fn now(self, s: &App) -> String { match self { Field::Dial(d) => d.plain(d.of(s.library.tune)).to_string(), Field::Loop(e) => e.show(s) } }
    fn step_by(self, s: &mut App, steps: i64) { match self { Field::Dial(d) => d.step_by(s, steps), Field::Loop(e) => e.step_by(s, steps) } }
}

/// Opens the text box, with everything selected so typing replaces it.
pub fn type_in(s: &mut App, d: Field) {
    s.typing = Some(d);
    fill_in(s, d);
    s.typed.set_selection(0, s.typed.text.len());
    s.typed.focused = true;
}

pub fn fill_in(s: &mut App, d: Field) {
    s.filled = d.now(s);
    s.typed = TextEdit::new(s.filled.clone());
}

/// Takes what is in the text box. Something that isn't a number, or that nobody changed, does nothing.
fn take(s: &mut App, d: Field) {
    match d {
        Field::Dial(d) => if let Some(value) = d.read(&s.typed.text) { d.set(s, value) },
        Field::Loop(e) => if s.typed.text != s.filled && let Some(at) = ab::read(&s.typed.text) { e.set(s, at) },
    }
    fill_in(s, d);
}

/// The two dials and the loop in one frame, and a way back to normal under it once something is changed.
pub fn panel(s: &App, t: Theme) -> El {
    let line = || el().w_full().h(1.0).fill(t.line);
    let card = col().w_full().radius(RADIUS).border(1.0, t.line).child(dial(s, t, Pitch)).child(line()).child(dial(s, t, Speed)).child(line()).child(ab::part(s, t));
    let reset = row().key("tune-reset").role("button").label("Reset").focusable(true)
        .h(HIT).px(M).gap(S).center_y().radius(RADIUS).hover_group()
        .child(icon(&icons::RETRY, M).color(t.dim).group_color(t.text)).child(text("Reset").font(SMALL).color(t.dim).group_color(t.text));
    let reset = if !is_changed(s) { reset.opacity(0.0).inert() } else {
        reset.on_press(|s: &mut App| {
            s.typing = None;
            s.change(Change::Tune(Tune::default()));
            s.set_loop(None);
        })
    };
    col().w_full().max_w(PANEL).items_center().gap(S).child(card).child(reset)
}

/// The music doesn't play from start to end as it was made.
pub fn is_changed(s: &App) -> bool { s.library.tune != Tune::default() || ab::shown(s).is_some() }

/// The panel in the middle of the place it gets on a phone. It scrolls where that is too low.
pub fn page(s: &App, t: Theme, roomy: bool) -> El {
    // As much air above as the button takes below, so the frame itself is in the middle.
    let middle = col().w_full().grow(1.0).justify_center().items_center().pt(if roomy { HIT + S } else { 0.0 }).child(panel(s, t));
    col().w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec::default()).scroll_edge_fade(L).child(middle)
}

/// Wide enough for the marks to be easy to hit, and no wider.
pub const PANEL: f32 = 480.0;

/// What is changed, in short. Nothing when the music plays as it was made.
pub fn summary(s: &App, t: Theme) -> Option<El> {
    let parts = [Pitch, Speed].into_iter().map(|d| (d, d.of(s.library.tune))).filter(|(d, now)| *now != d.range().1);
    let mut parts: Vec<_> = parts.map(|(d, now)| row().center_y().gap(S / 2.0)
        .child(icon(d.icon(), SMALL.size).color(t.dim).opacity(0.7)).child(text(d.show(now)).font(digits(SMALL)).color(t.dim))).collect();
    parts.extend(ab::summary(s, t));
    (!parts.is_empty()).then(|| row().center_y().gap(M).children(parts))
}

fn dial(s: &App, t: Theme, d: Dial) -> El {
    let ((low, rest, high), now) = (d.range(), d.of(s.library.tune));
    let part = move |value: i64| (value - low) as f32 / (high - low) as f32;
    let long = |i: usize| d.named().contains(&(low + i as i64 * d.step()));
    let slider = scale(t, ((high - low) / d.step()) as usize + 1, long, part(rest), part(now)).key(d.key("slider")).role("slider").label(d.name()).focusable(true)
        .range_value(d.plain(now), d.plain(low), d.plain(high))
        .on_drag(move |s: &mut App, g: &mut Drag, tx: &mut Tx| {
            let at = slid(g.x, g.w) * ((high - low) / d.step()) as f32;
            // A quick finger can be gone before a move was told, so where it lets go counts too.
            if !g.cancelled() { d.set(s, low + at.round() as i64 * d.step()) }
            if s.typing == Some(Field::Dial(d)) { fill_in(s, Field::Dial(d)) }
            tx.instant();
        })
        .on_step(move |s: &mut App, n, _: &mut Tx| d.step_by(s, n.into()))
        .on_step_limit(move |s: &mut App, end, _: &mut Tx| d.set(s, if end { high } else { low }));
    // Each name is centred under its mark, except the outer ones, which line up with the ends.
    let names = d.named().iter().map(|&v| {
        let word = text(d.show(v)).font(digits(SMALL)).color(t.dim);
        let word = if v == low || v == high { word } else { col().w(0.0).items_center().child(word) };
        row().absolute(0.0, 0.0).w_full().child(el().grow(part(v)).min_w(0.0)).child(word).child(el().grow(1.0 - part(v)).min_w(0.0))
    });
    let typing = s.typing == Some(Field::Dial(d));
    let value = if typing { typed(s, t, Field::Dial(d)) } else { value(t, Field::Dial(d), d.show(now), now != rest) };
    let head = row().w_full().center_y().gap(S)
        .child(icon(d.icon(), M).color(t.dim)).child(text(d.name()).font(BODY).color(t.text).grow(1.0))
        .child(stepper(t, nudge(t, d, -1), value, nudge(t, d, 1), typing));
    col().w_full().px(L).pt(M).pb(L).gap(S)
        .child(head).child(col().w_full().child(slider).child(el().w_full().h(M).children(names)))
}

/// What it is set to, brighter once that is something of the user's. A press opens the text box.
pub fn value(t: Theme, d: Field, now: String, set: bool) -> El {
    el().key(d.key("value")).role("button").label(format!("{} {now}, exact value", d.name())).help("Exact value").focusable(true)
        .w(d.width()).shrink().min_w(HIT + S / 2.0).h(HIT).center()
        .child(text(now).font(digits(BODY)).color(if set { t.text } else { t.dim }))
        .on_press(move |s: &mut App, tx: &mut Tx| {
            type_in(s, d);
            tx.focus(d.key("typed"), false);
        })
}

pub fn typed(s: &App, t: Theme, d: Field) -> El {
    // A phone's keys for decimals have no minus and no colon.
    let (keys, hint) = match d {
        Field::Dial(d) => (if d == Speed { InputMode::Decimal } else { InputMode::Text }, d.show(d.range().1)),
        Field::Loop(_) => (InputMode::Text, "0:00".into()),
    };
    let input = rune::text_input(&s.typed, digits(BODY)).key(d.key("typed")).label(d.name()).placeholder(hint, t.faint)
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
    el().w(d.width()).shrink().min_w(HIT + S / 2.0).h(HIT).center().child(input)
}

fn nudge(t: Theme, d: Dial, by: i64) -> El {
    let (name, i) = if by > 0 { ("Higher", &icons::PLUS) } else { ("Lower", &icons::MINUS) };
    let name = match (d, by > 0) { (Pitch, _) => name, (Speed, true) => "Faster", (Speed, false) => "Slower" };
    step(t, &d.key(if by > 0 { "up" } else { "down" }), name, i).on_press(move |s: &mut App| {
        let d = Field::Dial(d);
        if s.typing == Some(d) { take(s, d) }
        d.step_by(s, by);
        if s.typing == Some(d) { fill_in(s, d) }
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
