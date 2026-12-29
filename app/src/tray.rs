//! The icon in the menu bar or the taskbar, and the small panel a click on it opens. With it the music can go on without
//! the window. The system's `Bar` puts both where they belong, on those that have one.

use crate::{App, core::Change, icons, platform::bar::{Bar, Icon, Menu, Screen}, ui::*, view};
use rune::{AppHandle, Cx, El, Key, KeyEvent, SharedWindowSpec, Tx, WindowHandle, WindowOptions, col, el, row, text};
use std::time::{Duration, Instant};

const WIDTH: f32 = 320.0;
const ART: f32 = 56.0;
/// Between the icon and the panel, and between the panel and the edge of the screen.
const GAP: f64 = 8.0;
/// A press on the icon first takes the focus from the panel, which closes it, and must not open it again.
const SAME_PRESS: Duration = Duration::from_millis(500);

/// How long a panel stays that never got the focus, and so has none to lose.
const STAY: Duration = Duration::from_secs(8);

const MENU: Menu = &[("Open acomusic", |s, _| full(s)), ("Quit acomusic", |_, tx| tx.quit())];

pub struct Tray {
    bar: &'static dyn Bar,
    icon: Option<Box<dyn Icon>>,
    panel: Option<WindowHandle>,
    closed: Option<Instant>,
    /// The panel had the focus. Losing it closes the panel, but Windows may also open one without.
    focused: bool,
    /// The pointer is over the panel.
    hovered: bool,
    /// When the panel opened, or the pointer last left it.
    alone: Option<Instant>,
    /// The second the panel shows.
    second: u64,
}

impl Tray {
    pub fn new(bar: &'static dyn Bar) -> Tray {
        Tray { bar, icon: None, panel: None, closed: None, focused: false, hovered: false, alone: None, second: 0 }
    }

    /// How long the panel may still stay when nobody uses it. Nothing when only the focus decides, or the pointer is over it.
    fn left(&self) -> Option<Duration> {
        if self.focused || self.hovered { return None }
        self.alone.map(|since| STAY.saturating_sub(since.elapsed()))
    }
}

/// Puts the icon there once the app runs.
pub fn start(app: &AppHandle<App>) {
    if !rune::is_headless() { app.update(|s, _| s.tray.icon = s.tray.bar.put(&s.handle, glyph, toggle, close, MENU)) }
}

/// What a press on the icon does.
pub fn toggle(s: &mut App) {
    if s.tray.panel.is_some() { return close(s) }
    if s.tray.closed.is_some_and(|at| at.elapsed() < SAME_PRESS) { return }
    let size = (WIDTH, height(s));
    // Rune has the last one among the Mac's options and heeds it everywhere. Without it, a second start on Windows closes
    // the panel and shows no window (rune#13328).
    let options = WindowOptions::default().borderless(true).transparent(true).resizable(false).always_on_top(true).min_size((0.0, 0.0))
        .macos(|m| m.nonactivating_panel(true));
    let bar = s.tray.bar;
    let at = Spot::find(s.tray.icon.as_ref().and_then(|t| t.rect()), bar.pointer(), &bar.screens()).map(|spot| spot.place((size.0 as f64, size.1 as f64)));
    let panel = SharedWindowSpec::new("tray", "acomusic", size, root)
        .poll(poll).on_key(on_key)
        .on_focus(|s, on, _| if std::mem::replace(&mut s.tray.focused, on) && !on { close(s) })
        .on_close(|s, _| forget(s));
    if let Some(icon) = &s.tray.icon { icon.highlight(true) }
    s.tray.alone = Some(Instant::now());
    s.tray.panel = Some(s.handle.open_shared_window(bar.window(panel, options, at)));
}

/// The panel's window while it is open, for scripted runs.
#[cfg(feature = "drive")]
pub fn panel(s: &App) -> Option<&WindowHandle> { s.tray.panel.as_ref() }

/// Where the system says the icon is.
#[cfg(feature = "drive")]
pub fn place(s: &App) -> Option<[i32; 4]> { s.tray.icon.as_ref()?.rect() }

pub fn close(s: &mut App) {
    if let Some(panel) = &s.tray.panel { panel.close() }
    forget(s);
}

fn forget(s: &mut App) {
    if s.tray.panel.take().is_none() { return }
    (s.tray.closed, s.tray.focused, s.tray.hovered) = (Some(Instant::now()), false, false);
    s.drag = None;
    if let Some(icon) = &s.tray.icon { icon.highlight(false) }
}

/// Brings the window back, the way it was left.
pub fn full(s: &mut App) {
    close(s);
    s.handle.open();
}

/// Runs before each frame of the panel, whose window may be the only one there is.
fn poll(s: &mut App, _: f64, tx: &mut Tx) -> bool {
    let news = s.follow_sound() | s.end_notice(tx);
    match s.tray.left() {
        Some(Duration::ZERO) => close(s),
        Some(left) => tx.wake_after(left),
        None => {}
    }
    if s.playback.is_playing() { tx.wake_after(Duration::from_millis(250)) }
    let second = s.playback.time() as u64;
    news | (std::mem::replace(&mut s.tray.second, second) != second)
}

fn on_key(s: &mut App, e: &KeyEvent, tx: &mut Tx) -> bool {
    if e.key != Key::Escape { return crate::on_key(s, e, tx) }
    close(s);
    true
}

fn height(s: &App) -> f32 {
    let song = M + ART + M;
    if s.song().is_some() { S + song + L + S + HIT } else { song }
}

fn root(s: &App, cx: &mut Cx<App>) -> El {
    let t = theme(cx);
    let edge = s.tray.bar.edge();
    let panel = col().w_full().h_full().radius(edge.round).fill(t.bg).border(edge.line, t.line).px(M).pt(M).hover_group()
        .on_hover_change(|s: &mut App, over, _| (s.tray.hovered, s.tray.alone) = (over, Some(Instant::now())));
    let open = button(t, "tray-open", "Open acomusic", &icons::OPEN, false).mr(-EDGE).on_press(full);
    // The button has room of its own around its icon.
    let head = |art: El, words: El| row().key("tray-song").w_full().h(ART).center_y().child(art).child(words.ml(M).mr(S)).child(open);
    let Some(song) = s.song() else {
        let words = text("Nothing playing").font(BODY).color(t.dim).grow(1.0);
        return panel.child(head(framed(t, &icons::DISC).size(ART, ART), words).on_press(full));
    };
    let under = s.notice.as_ref().map_or(&song.artist, |(words, _)| words);
    let names = col().grow(1.0).min_w(0.0).gap(2.0)
        .child(text(song.title.clone()).font(BODY).color(t.text).truncate().help_when_truncated(song.title.clone()))
        .child(text(under.clone()).font(SMALL).color(t.dim).truncate().help_when_truncated(under.clone()));
    let head = head(cover(t, s.art(song, ART, cx.env().scale).as_ref(), ART), names);
    let clock = |secs: f64| text(time(secs as u64)).font(digits(SMALL)).color(t.dim).group_opacity(0.0, 1.0);
    let (label, i) = view::play_icon(s);
    // Clear without words, which would cover the line above.
    let quiet = |button: El| button.help("");
    let keys = row().absolute(0.0, 0.0).w_full().h(HIT).center().gap(M)
        .child(quiet(button(t, "tray-prev", "Previous", &icons::PREV, true)).on_press(|s: &mut App| s.previous()))
        .child(quiet(primary(t, "tray-play", label, i)).opacity(view::play_light(s)).on_press(|s: &mut App| s.toggle()))
        .child(quiet(button(t, "tray-next", "Next", &icons::NEXT, true)).on_press(|s: &mut App| s.change(Change::Next)));
    panel
        .child(head.on_press(full))
        .child(view::scrubber(s, t, "tray-seek").mt(S))
        .child(el().w_full().h(HIT).mt(S)
            .child(row().w_full().h(HIT).center_y().justify_between().child(clock(view::position(s))).child(clock(s.playback.duration().ceil())))
            .child(keys))
}

fn within([x, y, w, h]: [f64; 4], (px, py): (f64, f64)) -> bool { (x..x + w).contains(&px) && (y..y + h).contains(&py) }

/// Where the icon is, the room on its screen, and the units in a point.
#[derive(Clone, Copy)]
struct Spot { icon: [f64; 4], room: [f64; 4], scale: f64 }

impl Spot {
    fn find(icon: Option<[i32; 4]>, pointer: Option<(f64, f64)>, screens: &[Screen]) -> Option<Spot> {
        let told = icon.and_then(|icon| screens.iter().find_map(|s| {
            let icon @ [x, y, w, h] = icon.map(|n| f64::from(n) / s.pixels);
            within(s.all, (x + w / 2.0, y + h / 2.0)).then_some(Spot { icon, room: s.room, scale: s.scale })
        }));
        // A Mac shows the icon on every screen but tells of one. When another was pressed, the pointer is in the bar there.
        let pressed = pointer.filter(|at| told.is_none_or(|t| !within(t.icon, *at))).and_then(|at| screens.iter().find_map(|s| {
            let [x, y, w, _] = s.all;
            let bar = [x, y, w, s.room[1] - y];
            within(bar, at).then_some(Spot { icon: [at.0, y, 0.0, bar[3]], room: s.room, scale: s.scale })
        }));
        // Without a place for the icon: the corner where the system has its icons.
        pressed.or(told).or_else(|| screens.first().map(|s| Spot { icon: [s.corner.0, s.corner.1, 0.0, 0.0], room: s.room, scale: s.scale }))
    }

    /// The panel's top left corner: centred on the icon, on the side with room for it, and beside the bar the icon is in.
    fn place(&self, size: (f64, f64)) -> (f64, f64) {
        let ([x, y, w, h], [left, top, wide, high]) = (self.icon, self.room);
        let (pw, ph, gap) = (size.0 * self.scale, size.1 * self.scale, GAP * self.scale);
        let (cx, cy) = (x + w / 2.0, y + h / 2.0);
        let inside = |at: f64, from: f64, room: f64, own: f64| at.min(from + room - own - gap).max(from + gap);
        // A bar at the side of the screen.
        let beside = !(left..left + wide).contains(&cx);
        let py = if beside { cy - ph / 2.0 } else if cy < top + high / 2.0 { (y + h).max(top) + gap } else { y.min(top + high) - ph - gap };
        (inside(cx - pw / 2.0, left, wide, pw), inside(py, top, high, ph))
    }
}

/// The app's icon in one colour, `px` pixels wide: a filled square with the play sign cut out. The system gives it a
/// colour that suits the bar. Drawn here, so that it is sharp at every size.
fn glyph(px: u32) -> Vec<u8> {
    const FINE: u32 = 8;
    let edge = (px as f32 / 12.0).round();
    let side = px as f32 - edge * 2.0;
    let inside = |x: f32, y: f32| {
        // From the middle of the square, whose half is 1.
        let (x, y) = ((x - edge) / side * 2.0 - 1.0, (y - edge) / side * 2.0 - 1.0);
        let corner = 0.46;
        let (dx, dy) = ((x.abs() - 1.0 + corner).max(0.0), (y.abs() - 1.0 + corner).max(0.0));
        let square = x.abs() <= 1.0 && y.abs() <= 1.0 && dx * dx + dy * dy <= corner * corner;
        let (from, to, half) = (-0.32, 0.52, 0.5);
        let sign = x >= from && y.abs() <= half * (to - x) / (to - from);
        square && !sign
    };
    let part = |i: u32| (i as f32 + 0.5) / FINE as f32;
    (0..px * px).flat_map(|i| {
        let (x, y) = ((i % px) as f32, (i / px) as f32);
        let hits = (0..FINE * FINE).filter(|j| inside(x + part(j % FINE), y + part(j / FINE))).count() as u32;
        [0, 0, 0, (hits * 255 / (FINE * FINE)) as u8]
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const PANEL: (f64, f64) = (320.0, 176.0);

    fn spot(icon: [f64; 4], room: [f64; 4], scale: f64) -> (f64, f64) { Spot { icon, room, scale }.place(PANEL) }

    #[cfg(feature = "dev")]
    #[test]
    fn a_press_on_the_icon_opens_the_panel_or_closes_it() {
        let (mut s, _one) = crate::tests::app((1080.0, 760.0));
        let open = |s: &App| s.tray.panel.is_some();
        toggle(&mut s);
        assert!(open(&s));
        toggle(&mut s);
        assert!(!open(&s));
        // As when the press took the focus first, and with it the panel.
        toggle(&mut s);
        assert!(!open(&s), "opened again by the press that closed it");
        s.tray.closed = Instant::now().checked_sub(SAME_PRESS);
        toggle(&mut s);
        assert!(open(&s));
        full(&mut s);
        assert!(!open(&s), "in the way of the window");
    }

    #[cfg(feature = "dev")]
    #[test]
    fn a_panel_that_never_had_the_focus_goes_by_itself() {
        use rune::{Env, Runtime};
        let (mut s, _one) = crate::tests::app((1080.0, 760.0));
        toggle(&mut s);
        let mut rt = Runtime::new(s, root, (WIDTH, 88.0), Env::new(true, 2.0));
        // Whether it is still open so much later.
        let open_after = |rt: &mut Runtime<App>, secs| {
            rt.state.tray.alone = rt.state.tray.alone.and_then(|at| at.checked_sub(Duration::from_secs(secs)));
            rt.update(|s, tx| { poll(s, 0.0, tx); });
            rt.state.tray.panel.is_some()
        };
        let draw = |rt: &mut Runtime<App>| for _ in 0..5 { rt.frame(1.0 / 60.0); };
        draw(&mut rt);
        assert!(open_after(&mut rt, 7), "went too soon");
        rt.pointer_move(100.0, 40.0);
        draw(&mut rt);
        assert!(open_after(&mut rt, 60), "went from under the pointer");
        rt.pointer_leave();
        draw(&mut rt);
        assert!(open_after(&mut rt, 7), "went as soon as the pointer left");
        rt.state.tray.focused = true;
        assert!(open_after(&mut rt, 60), "it has the focus to lose");
        rt.state.tray.focused = false;
        assert!(!open_after(&mut rt, 1), "stayed for good");
    }

    #[test]
    fn the_panel_stays_next_to_the_icon_and_on_the_screen() {
        // The menu bar of a Mac: below the icon, and not past the right edge.
        let mac = [0.0, 33.0, 1512.0, 949.0];
        assert_eq!(spot([1000.0, 0.0, 30.0, 33.0], mac, 1.0), (855.0, 41.0));
        assert_eq!(spot([1480.0, 0.0, 30.0, 33.0], mac, 1.0), (1184.0, 41.0));
        // The taskbar of Windows at the bottom, at twice the size, on a screen left of the main one.
        assert_eq!(spot([-400.0, 1980.0, 48.0, 96.0], [-3840.0, 0.0, 3840.0, 1968.0], 2.0), (-696.0, 1600.0));
        // At the top, the left and the right.
        assert_eq!(spot([1700.0, 0.0, 24.0, 48.0], [0.0, 48.0, 1920.0, 1032.0], 1.0), (1552.0, 56.0));
        assert_eq!(spot([0.0, 1000.0, 48.0, 24.0], [48.0, 0.0, 1872.0, 1080.0], 1.0), (56.0, 896.0));
        assert_eq!(spot([1872.0, 600.0, 48.0, 24.0], [0.0, 0.0, 1872.0, 1080.0], 1.0), (1544.0, 524.0));
        // The icon of a Mac is lower than its bar, but the panel hangs from the bar.
        assert_eq!(spot([1000.0, 5.5, 34.0, 22.0], mac, 1.0), (857.0, 41.0));
        // A bar that hides leaves the whole screen, so the panel keeps clear of the icon itself.
        assert_eq!(spot([1700.0, 1032.0, 24.0, 48.0], [0.0, 0.0, 1920.0, 1080.0], 1.0), (1552.0, 848.0));
    }

    #[test]
    fn the_panel_opens_on_the_screen_that_was_pressed() {
        // A Mac with a second, coarser screen on its left. Its bar is 30 points high, the first one's 33.
        let screens = [
            Screen { all: [0.0, 0.0, 1512.0, 982.0], room: [0.0, 33.0, 1512.0, 949.0], corner: (1512.0, 0.0), scale: 1.0, pixels: 2.0 },
            Screen { all: [-1920.0, -98.0, 1920.0, 1080.0], room: [-1920.0, -68.0, 1920.0, 1050.0], corner: (0.0, -98.0), scale: 1.0, pixels: 1.0 },
        ];
        let at = |pointer| Spot::find(Some([2000, 11, 68, 44]), pointer, &screens).unwrap().place(PANEL);
        assert_eq!(at(None), (857.0, 41.0));
        assert_eq!(at(Some((1010.0, 10.0))), (857.0, 41.0), "on the icon");
        assert_eq!(at(Some((700.0, 500.0))), (857.0, 41.0), "a screen reader pressed it");
        assert_eq!(at(Some((-500.0, -80.0))), (-660.0, -60.0), "on the other screen");
        // The system doesn't say, or says something odd: never off the screen.
        for lost in [None, Some([90000, 90000, 10, 10])] {
            assert_eq!(Spot::find(lost, None, &screens).unwrap().place(PANEL), (1184.0, 41.0));
        }
        assert!(Spot::find(None, None, &[]).is_none(), "no screen at all");
        // Windows, with the taskbar at the bottom of a screen at one and a half times the size.
        let screens = [Screen { all: [0.0, 0.0, 1920.0, 1200.0], room: [0.0, 0.0, 1920.0, 1128.0], corner: (1920.0, 1200.0), scale: 1.5, pixels: 1.0 }];
        assert_eq!(Spot::find(Some([1503, 1128, 48, 72]), None, &screens).unwrap().place(PANEL), (1287.0, 852.0));
        assert_eq!(Spot::find(None, None, &screens).unwrap().place(PANEL), (1428.0, 852.0), "it doesn't say");
    }

    #[test]
    fn the_icon_is_a_square_with_a_play_sign_at_every_size() {
        for px in [16, 18, 20, 24, 28, 32, 36, 40, 48] {
            let bits = glyph(px);
            let alpha = |x: u32, y: u32| bits[((y * px + x) * 4 + 3) as usize];
            assert_eq!(bits.len() as u32, px * px * 4);
            assert_eq!((alpha(0, 0), alpha(px / 2, px / 2)), (0, 0), "outside and in the play sign at {px}");
            assert_eq!((alpha(px / 5, px / 2), alpha(px / 2, px / 6)), (255, 255), "beside and above the sign at {px}");
            for y in 0..px { for x in 0..px { assert_eq!(alpha(x, y), alpha(x, px - 1 - y), "lopsided at {px}") } }
        }
    }
}
