//! Test app for the Android path: Blood text, Blood HTTPS and Rune audio on one screen.
//!
//! Buttons work by touch. Scripts can press the same buttons with links such as
//! `adb shell am start -a android.intent.action.VIEW -d spike://seek/120`.

mod blood;

use rune::tok::{self, type_};
use rune::{App, AppSpec, Cx, El, Player, PlayerState, Tx, Waker, col, el, row, text};
use std::sync::Mutex;
use std::time::Duration;

const SONG: &str = "XFkzRNyygfk";

#[derive(Default)]
struct Screen {
    hello: String,
    net: String,
    file: String,
    playing_from: &'static str,
}

/// What background work writes and the screen shows.
static SCREEN: Mutex<Option<Screen>> = Mutex::new(None);
static PLAYER: Mutex<Option<Player>> = Mutex::new(None);
static WAKER: Mutex<Option<Waker>> = Mutex::new(None);

struct State;

fn update(change: impl FnOnce(&mut Screen)) {
    change(SCREEN.lock().unwrap().get_or_insert_default());
    let waker = WAKER.lock().unwrap().clone();
    if let Some(wake) = waker {
        wake();
    }
}

fn player() -> Option<Player> {
    PLAYER.lock().unwrap().clone()
}

/// Asks Blood for the song's link. The range makes YouTube send the whole file: it answers 403 to
/// open-ended requests, which is what Android's media stack sends.
fn song_url() -> Result<String, String> {
    let url = blood::call(&format!("song {SONG}"));
    if url.starts_with("error") {
        return Err(url);
    }
    let size: u64 = url.split_once("&clen=").and_then(|(_, r)| r.split('&').next()?.parse().ok()).ok_or("no size in link")?;
    Ok(format!("{url}&range=0-{}", size - 1))
}

fn local_file() -> std::path::PathBuf {
    rune::android::files_dir().unwrap_or_default().join("song.m4a")
}

fn play_from(source: &'static str) {
    let _ = rune::task::spawn("load", move || {
        let made = match source {
            "url" => song_url().map(|url| Player::audio(rune::MediaSource::Url(url))),
            _ if local_file().exists() => Ok(Player::audio(rune::MediaSource::File(local_file()))),
            _ => Err("save the file first".into()),
        };
        match made {
            Ok(player) => {
                if let Some(wake) = WAKER.lock().unwrap().clone() {
                    player.set_waker(wake);
                }
                player.play();
                *PLAYER.lock().unwrap() = Some(player);
                update(|s| s.playing_from = source);
            }
            Err(why) => update(|s| s.file = why),
        }
    });
}

/// One button press, from the screen or from a `spike://` link.
fn press(action: &str) {
    println!("spike: {action}");
    let current = player();
    match action {
        "net" => {
            let _ = rune::task::spawn("net", || {
                let reply = blood::call("net");
                println!("spike: {reply}");
                update(|s| s.net = reply);
            });
        }
        "save" => {
            let _ = rune::task::spawn("save", || {
                let reply = match song_url() {
                    Ok(url) => blood::call(&format!("save {url} {}", local_file().display())),
                    Err(why) => why,
                };
                println!("spike: {reply}");
                update(|s| s.file = reply);
            });
        }
        "url" => play_from("url"),
        "file" => play_from("file"),
        "toggle" => {
            if let Some(p) = current {
                if p.is_playing() { p.pause() } else { p.play() }
            }
        }
        _ => {
            if let (Some(p), Some(at)) = (current, action.strip_prefix("seek/").and_then(|s| s.parse().ok())) {
                p.seek(at);
            }
        }
    }
}

fn state_name(p: &Player) -> String {
    match p.state() {
        PlayerState::Failed(why) => format!("Failed: {why}"),
        other => format!("{other:?}"),
    }
}

fn setup(_: &mut State, waker: Waker) {
    *WAKER.lock().unwrap() = Some(waker);
    let _ = rune::task::spawn("hello", || {
        let reply = blood::call("hello");
        update(|s| s.hello = reply);
    });
    press("net");
    // Logs the position from its own thread, so it keeps reporting when the screen is off.
    std::thread::spawn(|| {
        loop {
            if let Some(p) = player() {
                println!("spike: {} {:.2} / {:.2}", state_name(&p), p.time(), p.duration().unwrap_or(0.0));
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    });
}

fn poll(_: &mut State, _: f64, tx: &mut Tx) -> bool {
    let playing = player().is_some_and(|p| p.is_playing() || p.is_seeking());
    if playing {
        tx.wake_after(Duration::from_millis(250));
    }
    true
}

fn button(label: &'static str, action: &'static str, t: &tok::Theme) -> El {
    el().key(action)
        .role("button")
        .label(label)
        .px(14.0)
        .py(12.0)
        .radius(10.0)
        .fill(t.card)
        .on_press(move |_: &mut State| press(action))
        .child(text(label).font(type_::BODY).color(t.text))
}

fn view(_: &State, cx: &mut Cx<State>) -> El {
    let t = tok::theme(cx.system_dark());
    let [top, right, bottom, left] = cx.safe_area();
    let guard = SCREEN.lock().unwrap();
    let empty = Screen::default();
    let s = guard.as_ref().unwrap_or(&empty);
    let line = |value: &str| text(value.to_owned()).font(type_::BODY).color(t.text_secondary);
    let now = match player() {
        Some(p) => format!("{} from {}: {:.1} / {:.1} s", state_name(&p), s.playing_from, p.time(), p.duration().unwrap_or(0.0)),
        None => "Nothing playing".into(),
    };
    col()
        .w_full()
        .h_full()
        .pt(24.0 + top)
        .pr(20.0 + right)
        .pb(20.0 + bottom)
        .pl(20.0 + left)
        .gap(16.0)
        .fill(t.bg)
        .child(text(s.hello.clone()).font(type_::TITLE).color(t.text))
        .child(line(&s.net))
        .child(line(&s.file))
        .child(line(&now))
        .child(row().gap(10.0).child(button("Fetch", "net", &t)).child(button("Save file", "save", &t)))
        .child(row().gap(10.0).child(button("Play URL", "url", &t)).child(button("Play file", "file", &t)))
        .child(row().gap(10.0).child(button("Play / pause", "toggle", &t)).child(button("Seek to 60", "seek/60", &t)))
}

pub fn start() {
    let spec = AppSpec { setup: Some(setup), poll: Some(poll), ..AppSpec::new("Pulse spike", (360.0, 800.0), || State, view) };
    App::new(spec)
        .on_open_url(|_, url, _| press(url.trim_start_matches("spike://")))
        .run();
}

rune::android_main!(start);
