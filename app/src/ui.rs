//! The design system. Every size, colour, radius and type style in acomusic comes from here, and the
//! screens only combine these pieces, so nothing can drift.

use crate::{App, core::Song, icons};
use rune::tok::TextStyle;
use rune::{Align, Color, Cx, El, Icon, Pixels, SurfaceFit, Tx, col, el, icon, row, text};

pub const S: f32 = 8.0;
pub const M: f32 = 16.0;
pub const L: f32 = 24.0;
pub const XL: f32 = 40.0;
pub const RADIUS: f32 = 10.0;
pub const HIT: f32 = 44.0;
pub const ICON: f32 = 20.0;
/// Height of the strip a Mac window's own buttons are centred in.
pub const TITLEBAR: f32 = HIT + S;
pub const COVER: f32 = 48.0;
pub const ROW: f32 = 64.0;
/// Width of the big cover, and of the controls that go with it.
pub const CARD: f32 = 400.0;
/// Text columns stop growing here so wide windows keep their white space.
pub const COLUMN: f32 = 720.0;

/// The name on top of a list, where there is room for it.
pub const HERO: TextStyle = TextStyle::new(28.0, 600.0);
pub const TITLE: TextStyle = TextStyle::new(22.0, 600.0);
pub const BODY: TextStyle = TextStyle::new(15.0, 500.0);
pub const SMALL: TextStyle = TextStyle::new(13.0, 400.0);
/// Digits of one width, so a number doesn't wobble while it changes.
pub const fn digits(style: TextStyle) -> TextStyle { TextStyle { features: "'tnum' 1", ..style } }

#[derive(Clone, Copy)]
pub struct Theme {
    pub bg: Color,
    pub raised: Color,
    pub hover: Color,
    pub line: Color,
    pub text: Color,
    pub dim: Color,
    pub faint: Color,
}

pub fn theme<S>(cx: &Cx<S>) -> Theme {
    let c = Color::srgb;
    let dark = cx.system_dark();
    #[cfg(feature = "drive")]
    let dark = crate::drive::dark().unwrap_or(dark);
    if dark {
        Theme { bg: c(0x0a0a0a), raised: c(0x161616), hover: c(0x1f1f1f), line: c(0x262626), text: c(0xededed), dim: c(0x8f8f8f), faint: c(0x454545) }
    } else {
        Theme { bg: c(0xffffff), raised: c(0xf6f6f6), hover: c(0xededed), line: c(0xe6e6e6), text: c(0x171717), dim: c(0x707070), faint: c(0xc4c4c4) }
    }
}

/// A 44-point icon button. `label` is its tooltip, and its name for screen readers.
pub fn button(t: Theme, key: &str, label: &str, i: &'static Icon, on: bool) -> El {
    el().key(key.to_owned()).role("button").label(label.to_owned()).help(label.to_owned()).focusable(true)
        .size(HIT, HIT).center().radius(RADIUS).hover_fill(t.hover)
        .child(icon(i, ICON).color(if on { t.text } else { t.dim }))
}

/// A button for something that stays on. A dot under the icon says so, since a brighter grey alone is
/// easy to miss.
pub fn toggle(t: Theme, key: &str, label: &str, i: &'static Icon, on: bool) -> El {
    let button = button(t, key, label, i, on);
    if on { button.child(dot(t)) } else { button }
}

/// The dot under the icon of a button.
pub fn dot(t: Theme) -> El {
    col().absolute(0.0, 0.0).size(HIT, HIT).justify_end().items_center().pb(S / 2.0)
        .child(el().size(S / 2.0, S / 2.0).radius(S / 4.0).fill(t.text))
}

/// Space that lines the icon of an edge button up with the content below it.
pub const EDGE: f32 = (HIT - ICON) / 2.0;

/// The one filled button on a screen.
pub fn primary(t: Theme, key: &str, label: &str, i: &'static Icon) -> El {
    el().key(key.to_owned()).role("button").label(label.to_owned()).help(label.to_owned()).focusable(true)
        .size(HIT, HIT).center().radius(RADIUS).fill(t.text).press_scale(0.96)
        .child(icon(i, ICON).color(t.bg))
}

/// Thickness of a line to drag.
pub const LINE: f32 = 4.0;

pub fn track(t: Theme) -> El { row().w_full().h(LINE).radius(LINE / 2.0).fill(t.line) }

/// The look of a slider that stops at every one of `marks` marks, like the scale on a radio. A longer mark where
/// `long` says so. From `rest`, the value that changes nothing, to the needle at `at` they are lit. Both go from 0 to 1.
pub fn scale(t: Theme, marks: usize, long: impl Fn(usize) -> bool, rest: f32, at: f32) -> El {
    let (low, high) = (rest.min(at) - 0.001, rest.max(at) + 0.001);
    let part = |i: usize| i as f32 / (marks - 1) as f32;
    el().w_full().h(HIT).hover_group()
        .child(notches(t, marks, long, |i| rest != at && (low..=high).contains(&part(i)))).child(needle(at, LINE, t.text))
}

/// The same for a part of a song that is `secs` long: a mark every few seconds, a needle at both ends of the part, and a
/// thin one where the music is. The part is lit once it is `on`.
pub fn ruler(t: Theme, secs: f32, (from, to): (f32, f32), on: bool, now: f32) -> El {
    // As many as can be told apart on a phone.
    let (step, every) = [(5.0, 6), (10.0, 6), (30.0, 10), (60.0, 5), (300.0, 6)].into_iter().find(|(step, _)| secs / step <= 32.0).unwrap_or(((secs / 32.0).max(1.0), 6));
    let count = (secs / step) as usize + 1;
    // The last mark is seldom at the very end.
    let wide = if secs > 0.0 { (count - 1) as f32 * step / secs } else { 0.0 };
    let marks = notches(t, count, |i| i % every == 0, |i| on && (from..=to).contains(&(i as f32 * step / secs)));
    let end = if on { t.text } else { t.dim };
    el().w_full().h(HIT).hover_group()
        .child(el().absolute(0.0, 0.0).w_frac(wide).h(HIT).child(marks))
        .child(needle(now, HAIR, t.dim)).child(needle(from, LINE, end)).child(needle(to, LINE, end))
}

fn layer() -> El { row().absolute(0.0, 0.0).w_full().h(HIT).center_y() }

fn notches(t: Theme, count: usize, long: impl Fn(usize) -> bool, lit: impl Fn(usize) -> bool) -> El {
    let mark = |i: usize| {
        let lit = lit(i);
        el().size(HAIR, if long(i) { M } else { S }).fill(if lit { t.text } else if long(i) { t.dim } else { t.faint }).group_fill(if lit { t.text } else { t.dim })
    };
    layer().px((LINE - HAIR) / 2.0).justify_between().children((0..count).map(mark))
}

/// An upright line at this share of the width.
fn needle(at: f32, wide: f32, color: Color) -> El {
    let gap = |share: f32| el().grow(share).min_w(0.0);
    layer().child(gap(at)).child(el().size(wide, L).radius(wide / 2.0).fill(color)).child(gap(1.0 - at))
}

/// The thinnest line.
pub const HAIR: f32 = 1.0;

/// Where on a scale `w` wide a finger at `x` is, from 0 to 1.
pub fn slid(x: f32, w: f32) -> f32 { ((x - LINE / 2.0) / (w - LINE).max(1.0)).clamp(0.0, 1.0) }

/// Corners of something that sits `S / 2` inside a frame with the usual ones.
pub const INNER: f32 = RADIUS - S / 2.0;

/// A thin frame around a value and the buttons at both of its sides. It looks smaller than what a thumb can hit.
pub fn stepper(t: Theme, less: El, value: El, more: El, typing: bool) -> El {
    row().shrink().min_w(0.0).h(HIT).center_y()
        .child(col().absolute(0.0, 0.0).w_full().h(HIT).py(S / 2.0)
            .child(el().w_full().grow(1.0).radius(RADIUS).border(1.0, if typing { t.dim } else { t.line })))
        .child(less).child(value).child(more)
}

/// One of the buttons in a `stepper`.
pub fn step(t: Theme, key: &str, label: &str, i: &'static Icon) -> El {
    el().key(key.to_owned()).role("button").label(label.to_owned()).help(label.to_owned()).focusable(true)
        .size(HIT, HIT).center().hover_group()
        .child(el().size(HIT - M, HIT - M).center().radius(INNER).fill(t.hover.alpha(0.0)).group_fill(t.hover).child(icon(i, M).color(t.dim).group_color(t.text)))
}

/// A small button with a letter for its icon, in a frame of its own.
pub fn letter(t: Theme, key: &str, label: &str, letter: &'static str) -> El {
    el().key(key.to_owned()).role("button").label(label.to_owned()).help(label.to_owned()).focusable(true)
        .size(HIT, HIT).center().hover_group()
        .child(el().size(HIT - M, HIT - M).center().radius(INNER).border(1.0, t.line).fill(t.hover.alpha(0.0)).group_fill(t.hover).child(text(letter).font(SMALL).color(t.dim).group_color(t.text)))
}

/// The thin edge keeps a white cover from melting into a white page.
pub fn cover(t: Theme, art: Option<&Pixels>, size: f32) -> El { framed_art(t, art, size, RADIUS, &icons::DISC) }

/// A picture with corners this round, and `i` in its place until it is there.
pub fn framed_art(t: Theme, art: Option<&Pixels>, size: f32, radius: f32, i: &'static Icon) -> El {
    let frame = el().size(size, size).radius(radius).fill(t.hover).center().clip_rounded(radius);
    match art {
        Some(p) => frame.child(el().size(size, size).radius(radius).pixels_fit(p, SurfaceFit::Fill))
            .child(el().absolute(0.0, 0.0).size(size, size).radius(radius).border(1.0, t.line)),
        None => frame.child(icon(i, (size * 0.4).min(XL)).color(t.faint)),
    }
}

/// An icon where an album has its picture.
pub fn plain_cover(t: Theme, i: &'static Icon, size: f32) -> El {
    el().size(size, size).radius(RADIUS).fill(t.raised).center().child(icon(i, XL).color(t.dim))
}

/// The round tick on something that can be picked.
pub fn tick(t: Theme, on: bool) -> El {
    let ring = el().size(L, L).radius(L / 2.0).center();
    if on { ring.fill(t.text).child(icon(&icons::CHECK, M).color(t.bg)) } else { ring.fill(t.bg).border(1.0, t.dim) }
}

/// Shows whether something is on. What it is in takes the press.
#[cfg_attr(target_os = "android", allow(dead_code))]
pub fn switch(t: Theme, on: bool) -> El {
    let knob = el().key("knob").size(M, M).radius(M / 2.0).fill(t.bg);
    let track = row().size(M * 2.0 + S / 2.0, M + S / 2.0).padding(S / 4.0).radius(M).fill(if on { t.text } else { t.faint });
    if on { track.justify_end().child(knob) } else { track.child(knob) }
}

/// With a capital. The core's reasons start small, because they also follow a song's title.
pub fn sentence(words: &str) -> String {
    let mut rest = words.chars();
    rest.next().map_or(String::new(), |first| first.to_uppercase().to_string()) + rest.as_str()
}

/// Title over a dimmer second line, both cut to one line.
pub fn names(t: Theme, title: &str, under: &str) -> El { names_and(t, title, under, None) }

/// The same, with something small at the end of the second line. That can come and go without touching the words.
pub fn names_and(t: Theme, title: &str, under: &str, end: Option<El>) -> El {
    let lines = col().grow(1.0).min_w(0.0).gap(2.0).child(text(title.to_owned()).font(BODY).color(t.text).truncate());
    if under.is_empty() && end.is_none() { return lines }
    let under = text(under.to_owned()).font(SMALL).color(t.dim).truncate();
    lines.child(row().w_full().center_y().gap(M).child(under.grow(1.0).min_w(0.0)).children(end))
}

/// Its place in the album, instead of the cover that all songs there share.
pub fn number(t: Theme, n: usize) -> El {
    el().size(COVER, COVER).center().child(text(n.to_string()).font(digits(SMALL)).color(t.dim))
}

/// One song. `art` makes room for the mark when it plays, `under` is its second line, and `end` is whatever sits at the
/// right edge.
pub fn song_row(t: Theme, song: &Song, art: El, under: &str, playing: bool, end: El) -> El {
    let art = if playing { el().size(COVER, COVER).radius(RADIUS).fill(t.hover).center().child(icon(&icons::PLAYING, ICON).color(t.text)) } else { art };
    row().role("button").label(song.title.clone()).focusable(true)
        .w_full().h(ROW).px(S).gap(M).center_y().radius(RADIUS).hover_fill(t.raised)
        .child(art)
        .child(names(t, &song.title, under))
        .child(end)
}

pub fn time(secs: u64) -> String {
    let (hours, mins, secs) = (secs / 3600, secs / 60 % 60, secs % 60);
    if hours > 0 { format!("{hours}:{mins:02}:{secs:02}") } else { format!("{mins}:{secs:02}") }
}

/// A page with nothing to show: what goes here, a hint about what to do, and at most one button.
/// Either of the last two can be left out.
pub fn blank(t: Theme, i: &'static Icon, title: &str, hint: &str, action: Option<El>) -> El {
    let line = |words: &str, font, color| text(words.to_owned()).font(font).color(color).wrap().align(Align::Center);
    let mut words = col().items_center().gap(S / 2.0).child(line(title, BODY, t.text));
    if !hint.is_empty() { words = words.child(line(hint, SMALL, t.dim)) }
    // Its own key, or the words of one empty page slide over to where those of the next one go.
    let page = col().key(title.to_owned()).w_full().grow(1.0).min_h(0.0).center().px(L).pb(XL).gap(M).child(framed(t, i)).child(words);
    match action { Some(action) => page.child(action), None => page }
}

/// An icon in a thin frame, as big as a cover in a list.
pub fn framed(t: Theme, i: &'static Icon) -> El {
    el().size(COVER, COVER).radius(RADIUS).border(1.0, t.line).center().child(icon(i, ICON).color(t.dim))
}

/// A button with words, for a page that has little else.
pub fn action(t: Theme, key: &str, label: &str, i: &'static Icon) -> El {
    row().key(key.to_owned()).role("button").label(label.to_owned()).focusable(true)
        .h(HIT).px(M).gap(S).center_y().radius(RADIUS).border(1.0, t.line).hover_fill(t.raised)
        .child(icon(i, ICON).color(t.dim)).child(text(label.to_owned()).font(BODY).color(t.text))
}

/// The quiet name above a short list.
pub fn heading(t: Theme, words: &str) -> El {
    text(words.to_owned()).font(SMALL).color(t.dim).px(S).py(S)
}

/// A one-line text box with a button to empty it.
pub fn field(
    t: Theme, key: &str, label: &str, i: &'static Icon, edit: &rune::TextEdit,
    get: fn(&mut App) -> &mut rune::TextEdit, submit: fn(&mut App, &mut Tx), clear: fn(&mut App),
) -> El {
    let row = row().key("field").w_full().h(HIT).pl(M).gap(M).center_y().radius(RADIUS).fill(t.raised).no_window_drag()
        .child(icon(i, ICON).color(t.dim))
        .child(
            rune::text_input(edit, BODY).key(key.to_owned()).label(label.to_owned()).placeholder(label.to_owned(), t.dim).single_line()
                .color(t.text).grow(1.0).min_w(0.0)
                .on_edit(get).on_submit(submit),
        );
    if edit.text.is_empty() { return row.pr(M) }
    let name = key.to_owned();
    row.child(button(t, &format!("{key}-clear"), "Clear", &icons::CLOSE, false).on_press(move |s: &mut App, tx: &mut Tx| {
        clear(s);
        tx.focus(name.clone(), false);
    }))
}
