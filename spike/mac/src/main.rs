//! The macOS spike: a small Rune window over the Blood core, playing audio with Rune's player.
//!
//! `Pulse [--media PATH_OR_URL] [--volume 0.01] [--selftest LOG] [--close-at SECS] [--shot PNG]`

mod core;
mod nowplaying;
mod selftest;
mod shot;

use rune::tok::{self, type_};
use rune::{
    App, AppHandle, AppSpec, Cx, El, Icon, Image, ImageCache, Player, ScrollSpec, SurfaceFit, TextEdit,
    Titlebar, Tx, Waker, col, el, icon, row, text, text_input,
};
use selftest::{Ask, SelfTest};
use std::time::Duration;

const TITLEBAR: f32 = 44.0;
const COVER: &[u8] = include_bytes!("../assets/cover.jpg");
static PLAY: Icon = Icon::svg("play", r#"<svg viewBox="0 0 24 24"><path d="M7 4.5v15l12.5-7.5z" fill="currentColor"/></svg>"#);
static PAUSE: Icon = Icon::svg("pause", r#"<svg viewBox="0 0 24 24"><path d="M7 5h3.5v14H7zM13.5 5H17v14h-3.5z" fill="currentColor"/></svg>"#);
static SEARCH: Icon = Icon::svg("search", r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><circle cx="11" cy="11" r="6.5"/><path d="M16 16l4 4"/></svg>"#);

struct State {
    hello: String,
    fetched: String,
    query: TextEdit,
    cover: Option<Image>,
    player: Option<Player>,
    test: Option<SelfTest>,
}

fn arg(name: &str) -> Option<String> {
    let args = rune::extra_args();
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned()
}

fn init() -> State {
    let player = arg("--media").map(Player::audio);
    if let (Some(p), Some(v)) = (&player, arg("--volume").and_then(|v| v.parse().ok())) {
        p.set_volume(v);
    }
    let close_at = arg("--close-at").and_then(|v| v.parse().ok());
    State {
        hello: "waiting for Blood".into(),
        fetched: "waiting for the network".into(),
        query: TextEdit::new(""),
        cover: None,
        player,
        test: arg("--selftest").map(|path| SelfTest::new(&path, close_at)),
    }
}

fn setup(s: &mut State, waker: Waker) {
    s.cover = Some(ImageCache::new(waker.clone()).load(COVER));
    if let Some(p) = &s.player {
        p.set_waker(waker);
        p.preload();
    }
}

/// Runs the self-test. `true` when the view should redraw.
fn advance(s: &mut State, tx: &mut Tx, from: &str) -> bool {
    let (Some(p), Some(test)) = (&s.player, &mut s.test) else { return false };
    let was = p.is_playing();
    match test.tick(p, from) {
        Ask::CloseWindow => tx.close_window(),
        Ask::Quit => tx.quit(),
        Ask::Nothing => {}
    }
    if p.is_playing() != was {
        announce(p);
    }
    true
}

fn announce(p: &Player) {
    nowplaying::show("Pulse spike", "Rune + Blood", p.duration().unwrap_or(0.0), p.time(), p.is_playing());
}

fn poll(s: &mut State, _: f64, tx: &mut Tx) -> bool {
    if s.player.as_ref().is_some_and(Player::is_playing) || s.test.is_some() {
        tx.wake_after(Duration::from_millis(100));
    }
    advance(s, tx, "poll")
}

fn toggle(s: &mut State) {
    let Some(p) = &s.player else { return };
    if p.is_playing() { p.pause() } else { p.play() }
    announce(p);
}

fn clock(secs: f64) -> String {
    format!("{}:{:02}", secs as u64 / 60, secs as u64 % 60)
}

fn view(s: &State, cx: &mut Cx<State>) -> El {
    let t = tok::theme(cx.system_dark());
    let lights = cx.chrome_insets().leading;
    let titlebar = row().key("titlebar").w_full().h(TITLEBAR).pl(lights + 16.0).pr(12.0).gap(8.0).items_center().window_drag()
        .child(icon(&SEARCH, 14.0).color(t.text_secondary))
        .child(text_input(&s.query, type_::BODY).key("query").label("Search").placeholder("Search songs", t.text_secondary)
            .color(t.text).grow(1.0).on_edit(|s: &mut State| &mut s.query));
    let mut head = row().w_full().px(20.0).py(16.0).gap(16.0).items_center();
    if let Some(cover) = &s.cover {
        head = head.child(el().size(72.0, 72.0).radius(8.0).pixels_fit(cover.pixels(), SurfaceFit::Fill));
    }
    let head = head.child(col().gap(6.0).grow(1.0)
        .child(text(s.hello.as_str()).font(type_::TITLE).color(t.text))
        .child(text(s.fetched.as_str()).font(type_::BODY).color(t.text_secondary).truncate()));
    let rows = col().key("rows").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(
        col().w_full().virtual_rows(1000, 36.0, |_: &State, i| i.to_string().into(), |_: &State, i| {
            let t = tok::theme(true);
            row().w_full().h(36.0).px(20.0).items_center().hover(t.hover)
                .child(text(format!("Row {}", i + 1)).font(type_::BODY).color(t.text_secondary))
        }),
    );
    let (pos, dur, playing) = s.player.as_ref().map_or((0.0, 0.0, false), |p| (p.time(), p.duration().unwrap_or(0.0), p.is_playing()));
    let done = if dur > 0.0 { (pos / dur) as f32 } else { 0.0 };
    let bar = row().w_full().h(56.0).px(20.0).gap(12.0).items_center()
        .child(el().key("play").role("button").label("Play").size(32.0, 32.0).center().radius(16.0).fill(t.control_off)
            .on_press(toggle).child(icon(if playing { &PAUSE } else { &PLAY }, 16.0).color(t.text)))
        .child(text(clock(pos)).font(type_::LABEL).color(t.text_secondary))
        .child(row().grow(1.0).h(3.0).radius(1.5).fill(t.control_track)
            .child(el().h(3.0).grow(done).radius(1.5).fill(t.text)).child(el().grow(1.0 - done)))
        .child(text(clock(dur)).font(type_::LABEL).color(t.text_secondary));
    let line = || el().w_full().h(1.0).fill(t.separator);
    col().w_full().h_full().fill(t.bg).child(titlebar).child(line()).child(head).child(line()).child(rows).child(line()).child(bar)
}

/// The text of a core reply. The real app parses JSON; the spike shows whatever came back.
fn reply(op: &str) -> String {
    match core::call(&format!(r#"{{"op":"{op}"}}"#)) {
        Ok(json) => json.strip_prefix(r#"{"ok":""#).and_then(|s| s.strip_suffix(r#""}"#)).map_or(json.clone(), str::to_owned),
        Err(e) => e,
    }
}

fn ask_core(app: AppHandle<State>) {
    std::thread::spawn(move || {
        let hello = reply("hello");
        app.update(move |s, _| s.hello = hello);
        let fetched = reply("fetch");
        app.update(move |s, _| {
            if let Some(test) = &mut s.test {
                test.note(&format!("Blood: {} | {fetched}", s.hello));
            }
            s.fetched = fetched;
        });
    });
}

fn main() {
    let spec = AppSpec {
        min_size: Some((420.0, 360.0)),
        setup: Some(setup),
        poll: Some(poll),
        ..AppSpec::new("Pulse", (520.0, 440.0), init, view)
    };
    let app = App::new(spec).titlebar(Titlebar::new(TITLEBAR)).keep_running();
    let handle = app.handle();
    ask_core(handle.clone());
    let commands = handle.clone();
    let app = app.on_ready(move |window| {
        let commands = commands.clone();
        nowplaying::listen(move |which| {
            commands.update(move |s, _| {
                if let Some(test) = &mut s.test {
                    test.note(&format!("media command {which:?}"));
                }
                toggle(s);
            });
        });
        let Some(path) = arg("--shot") else { return };
        let (number, app) = (window.window_number(), handle.clone());
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(4));
            app.update(move |_, tx| {
                let result = number.ok_or("no window number".into()).and_then(|n| shot::window(n, &path));
                std::fs::write(format!("{path}.txt"), format!("{result:?}\n")).ok();
                tx.quit();
            });
        });
    });
    // Rune may stop polling once the window is closed; this shows whether plain updates still run.
    if arg("--close-at").is_some() {
        let ticker = app.handle();
        std::thread::spawn(move || loop {
            std::thread::sleep(Duration::from_millis(500));
            ticker.update(|s, tx| { advance(s, tx, "update"); });
        });
    }
    app.run();
}
