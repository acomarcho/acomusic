//! Runs a list of commands against the real app and logs what it does, for tests on a machine
//! nobody may touch. Only in builds with `--features drive`, which also keep the player silent.
//!
//! `acomusic --drive SCRIPT --log FILE`, one command a line. See scripts/mac/*.txt.

use crate::{App, Load, Page, Side, core::{self, Change, Kind, Repeat, Source}, updates::{Step, VERSION}};
use rune::{AppHandle, Tx};
use std::{fs::File, io::Write, sync::{Arc, Mutex, atomic::{AtomicBool, Ordering::Relaxed}}, thread::sleep, time::{Duration, Instant}};

/// The hands and eyes of a test: clicks, keys and pictures.
#[cfg_attr(target_os = "macos", path = "drive/mac.rs")]
#[cfg_attr(windows, path = "drive/windows.rs")]
mod shot;
pub mod friends;

/// Stops the log's own looks at the app, which would count as its CPU use.
static QUIET: AtomicBool = AtomicBool::new(false);

/// After `network off`, no piece of a song arrives.
pub static CUT: AtomicBool = AtomicBool::new(false);

/// What the script's thread needs to know about the app.
#[derive(Default, Clone)]
struct Seen { at: Option<usize>, playing: bool, loading: bool, waiting: bool, over: bool, pos: f64, lyrics: bool, roman: bool, found: bool, opened: bool, saved: bool, shown: bool, hidden: bool, ready: bool }

fn arg(name: &str) -> Option<String> {
    let args = rune::extra_args();
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned()
}

/// Silent, unless `--loud` says something else. Rune's Windows player doesn't open the speaker for a silent song, so tests
/// of that need a little: 0.002 can be measured but not heard.
pub fn loud() -> f32 { arg("--loud").map_or(0.0, |n| n.parse().expect("a number")) }

/// `--look light` or `--look dark`, for pictures of both without a change to the computer's own setting.
pub fn dark() -> Option<bool> {
    static LOOK: std::sync::OnceLock<Option<bool>> = std::sync::OnceLock::new();
    *LOOK.get_or_init(|| arg("--look").map(|look| look == "dark"))
}

pub fn attach(app: rune::App<App>, handle: AppHandle<App>) -> rune::App<App> {
    let Some(script) = arg("--drive") else { return app };
    // A script plays, skips and saves. Never with the library of whoever uses this computer.
    assert!(std::env::var_os("RUNE_DIRS_ROOT").is_some_and(|root| !root.is_empty()), "set RUNE_DIRS_ROOT to a folder for this run");
    let script = std::fs::read_to_string(script).expect("read the script");
    // After an update the new version runs the same script, and goes on in the same log.
    let again = std::env::var_os("RUNE_RELAUNCH_AFTER").is_some();
    let log = File::options().create(true).write(true).append(again).truncate(!again).open(arg("--log").expect("--log"));
    let log = Arc::new(Mutex::new(log.expect("create the log")));
    let mut started = false;
    app.on_ready(move |window| {
        if std::mem::replace(&mut started, true) { return }
        let (script, log, handle, window) = (script.clone(), log.clone(), handle.clone(), shot::number(window));
        let began = Instant::now();
        let note = move |what: &str| {
            writeln!(log.lock().unwrap(), "{:>6.2} {what}", began.elapsed().as_secs_f64()).ok();
        };
        let seen = Arc::new(Mutex::new(Seen::default()));
        note(&format!("window ready {:.2}s after launch", shot::age()));
        watch(handle.clone(), seen.clone(), note.clone());
        std::thread::spawn(move || {
            for line in script.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
                note(&format!("> {line}"));
                let (cmd, rest) = line.split_once(' ').unwrap_or((line, ""));
                match cmd {
                    "wait" => sleep(Duration::from_secs_f64(rest.parse().expect("seconds"))),
                    "until" => if let Some(took) = until(&seen, rest) {
                        note(&took);
                    } else {
                        note("TIMED OUT, quitting");
                        return handle.update(|_, tx| tx.quit());
                    },
                    // What a screen reader finds in the window.
                    "heard" => if let Some(w) = window { note(&format!("heard {:?}", shot::heard(w))) },
                    "usage" => note(&usage(rest.parse().expect("seconds"))),
                    // What a Dock click does.
                    "reopen" => {
                        let exe = std::env::current_exe().unwrap();
                        std::process::Command::new("open").arg("-g").arg(exe.ancestors().nth(3).unwrap()).status().ok();
                    }
                    _ => {
                        let (cmd, rest, note) = (cmd.to_owned(), rest.to_owned(), note.clone());
                        let app = handle.clone();
                        let (tell, told, seen) = { let (a, b) = std::sync::mpsc::channel(); (a, b, seen.clone()) };
                        handle.update(move |s, tx| {
                            act(s, tx, &app, window, &cmd, &rest, &note);
                            *seen.lock().unwrap() = look(s);
                            tell.send(()).ok();
                        });
                        // Or the next line would find what was there before this one.
                        told.recv_timeout(Duration::from_secs(5)).ok();
                    }
                }
            }
        });
    })
}

fn look(s: &App) -> Seen {
    let p = &s.playback;
    let friends = friends::see(s);
    Seen {
        at: s.library.at, playing: p.is_playing() && !p.is_loading(), loading: p.is_loading(), waiting: s.waiting,
        pos: p.time(), lyrics: matches!(s.lyrics(), Some(Ok(_))), roman: s.library.roman && s.song().is_some_and(|x| s.roman.lines(x).iter().any(|l| !l.is_empty()) && s.roman.trouble(x).is_none()),
        found: matches!(&s.results(s.tab).found, Load::Ready(r) if !r.songs.is_empty() || !r.links.is_empty()),
        opened: s.opened().is_some_and(|x| !x.songs.is_empty()),
        over: p.at_end(), saved: !s.library.saved.is_empty() && s.library.saved.len() == s.library.kept.len(),
        shown: friends == Some(true), hidden: friends.is_none(),
        ready: s.updates.newer.as_ref().is_some_and(|x| x.step == Step::Ready),
    }
}

/// Logs the player every half second, from the UI thread but not from `poll`, so the log also shows
/// what still runs when the window is hidden.
fn watch(handle: AppHandle<App>, seen: Arc<Mutex<Seen>>, note: impl Fn(&str) + Clone + Send + 'static) {
    std::thread::spawn(move || for i in 0u64.. {
        sleep(Duration::from_millis(100));
        if QUIET.load(Relaxed) { sleep(Duration::from_secs(2)); continue }
        let (seen, note) = (seen.clone(), note.clone());
        // `update_if` with false: looking must not cause a redraw or a poll by itself.
        handle.update_if(move |s, _| {
            let (p, now) = (&s.playback, look(s));
            if i % 5 == 0 {
                let state = if s.waiting { "waiting" } else if p.has_failed() { "failed" } else if now.loading { "loading" } else if now.playing { "playing" } else { "still" };
                let line = match (s.lyrics(), s.line()) {
                    (Some(Ok(l)), Some(n)) => format!("  line {n} due {:.1}s", l.lines[n].0 as f64 / 1000.0),
                    _ => String::new(),
                };
                let id = s.song().map_or("-", |x| x.id.as_str());
                if let Some(why) = p.failure() { note(&format!("player says: {why}")) }
                note(&format!("song {:?} {id} {state} {:.2}/{:.2} queue {}{line}{}", now.at, now.pos, p.duration(), s.library.queue.len(), p.by()));
            }
            *seen.lock().unwrap() = now;
            false
        });
    });
}

/// `playing N`: song N plays and its position moves. `still`: nothing plays. `waiting`: for more of a list. `lyrics`, `found`: they
/// arrived. `roman`: the lyrics are there in Latin letters. `opened`: so did the songs of the page in view. `saved`: every song to keep is there. `over`: the queue played to its end.
/// `shown`: Discord shows this song at this place. `hidden`: it shows nothing. `ready`: a new version is in place.
fn until(seen: &Mutex<Seen>, what: &str) -> Option<String> {
    let began = Instant::now();
    let limit = began + Duration::from_secs(match what { "over" | "saved" => 120, _ => 25 });
    while Instant::now() < limit {
        let s = seen.lock().unwrap().clone();
        let done = match what.split_once(' ') {
            Some(("playing", n)) => s.playing && s.pos > 0.2 && s.at == Some(n.parse().expect("a number")),
            _ if what == "waiting" => s.waiting,
            _ if what == "still" => !s.playing && !s.loading,
            _ if what == "found" => s.found,
            _ if what == "opened" => s.opened,
            _ if what == "saved" => s.saved,
            _ if what == "over" => s.over && !s.loading && s.pos > 1.0,
            _ if what == "lyrics" => s.lyrics,
            _ if what == "roman" => s.roman,
            _ if what == "shown" => s.shown,
            _ if what == "hidden" => s.hidden,
            _ if what == "ready" => s.ready,
            _ => unknown(what),
        };
        if done {
            let took = began.elapsed().as_secs_f64();
            // The position tells when sound began, however late this looked.
            return Some(format!("  after {took:.2}s, sound since {:.2}s", took - s.pos));
        }
        sleep(Duration::from_millis(20));
    }
    None
}

/// Stops the run, because a misspelled word would test something else.
fn unknown(word: &str) -> ! { panic!("unknown word {word:?}") }

fn usage(secs: u64) -> String {
    QUIET.store(true, Relaxed);
    let (cpu, wakes, _) = shot::usage();
    sleep(Duration::from_secs(secs));
    let (cpu2, wakes2, memory) = shot::usage();
    QUIET.store(false, Relaxed);
    let secs = secs as f64;
    format!("usage {:.2}% CPU, {:.0} wakeups/s, {:.1} MB", (cpu2 - cpu) / secs * 100.0, (wakes2 - wakes) as f64 / secs, memory as f64 / 1e6)
}

fn act(s: &mut App, tx: &mut Tx, app: &AppHandle<App>, window: Option<u32>, cmd: &str, rest: &str, note: &dyn Fn(&str)) {
    let n = || rest.parse::<usize>().expect("a number");
    // After `aim panel`, clicks and pictures are of the small panel, until `aim window`.
    let main = window;
    static PANEL: AtomicBool = AtomicBool::new(false);
    let window = if PANEL.load(Relaxed) { crate::tray::panel(s).and_then(shot::number) } else { window };
    match cmd {
        "aim" => PANEL.store(match rest { "panel" => true, "window" => false, _ => unknown(rest) }, Relaxed),
        // A press on the icon in the menu bar or the taskbar, through the system's own way in.
        "icon" => shot::icon(match rest { "left" => false, "right" => true, _ => unknown(rest) }),
        #[cfg(target_os = "macos")]
        "icon-shot" => note(&format!("shot {:?}", shot::icon_window(rest))),
        "place" => note(&format!("icon at {:?}, panel {}", crate::tray::place(s), crate::tray::panel(s).and_then(shot::number).map_or("closed".into(), |w| shot::frame(w).1))),
        // `expect panel open`, `expect window closed`.
        "expect" => {
            let (what, how) = rest.split_once(' ').expect("two words");
            let of = match what { "panel" => crate::tray::panel(s).and_then(shot::number), "window" => main, _ => unknown(what) };
            let is = if of.is_some_and(|w| !shot::frame(w).1.contains("closed")) { "open" } else { "closed" };
            note(&format!("{}the {what} is {is}", if is == how { "" } else { "WRONG: " }));
        }
        // Pictures of the screen around the icon, `area FILE LEFT BELOW WIDTH HEIGHT AFTER`: from so many points left of the icon and
        // above or below it, after so many seconds, so that a menu can open meanwhile.
        "area" => {
            let all: Vec<&str> = rest.split(' ').collect();
            let n: Vec<f64> = all[1..].iter().map(|n| n.parse().expect("a number")).collect();
            let Some(icon) = crate::tray::place(s) else { return note("no icon") };
            let path = all[0].to_owned();
            std::thread::spawn(move || {
                sleep(Duration::from_secs_f64(n[4]));
                if let Err(why) = shot::area(icon, [n[0], n[1], n[2], n[3]], &path) { eprintln!("WRONG: no picture, {why}") }
                shot::end_menu();
            });
        }
        // `pick quit`: chooses that from the icon's menu a second later, when the next command has opened it.
        "pick" => {
            let which = match rest { "open" => 0, "quit" => 1, _ => unknown(rest) };
            std::thread::spawn(move || { sleep(Duration::from_secs(1)); shot::pick(which) });
        }
        // The same calls the buttons make.
        "album" => s.change(Change::PlayList(Source::Album(s.library.albums[0].id), n())),
        // The song alone, as the first of a made-up list. After `network off` the rest never comes.
        "unfinished" => {
            let songs = s.library.queue[..1].to_vec();
            s.change(Change::PlayFound { id: "VLx".into(), songs, next: Some("x".into()), at: 0, mix: false });
        }
        // The system's window to choose a folder, for `choose`. The rest is about the first folder in the library.
        "pick-folder" => s.pick_folder(tx),
        "refresh" => s.look_into(s.library.folders[0].id, true),
        "play-folder" => s.play_folder(s.library.folders[0].id, n(), false),
        "forget-folder" => s.forget_folder(s.library.folders[0].id),
        "folder" => {
            let songs = s.library.folders.first().and_then(|f| s.folders.get(&f.id)).map_or(0, |x| x.songs.len());
            note(&format!("{}{songs} songs in the folder: {:?}", if songs == n() { "" } else { "WRONG: " }, s.library.folders));
        }
        // `copy FROM to TO`, as when someone puts a new file there.
        "copy" => {
            let (from, to) = rest.split_once(" to ").expect("two files");
            if let Err(why) = std::fs::copy(from, to) { note(&format!("WRONG: no copy, {why}")) }
        }
        "toggle" => s.toggle(),
        // The queue from the prepared library.
        "play" => s.change(Change::Jump(0)),
        "keep" => s.keep(s.library.queue.clone()),
        "keep-album" => s.keep(s.library.albums[0].songs.clone()),
        "next" => s.change(Change::Next),
        "prev" => s.previous(),
        "seek" => s.seek(rest.parse().expect("seconds")),
        "seek-end" => s.seek(s.playback.duration() - rest.parse::<f64>().expect("seconds")),
        "repeat" => s.change(Change::Repeat(match rest { "one" => Repeat::One, "all" => Repeat::All, "off" => Repeat::Off, _ => unknown(rest) })),
        "page" => {
            let page = match rest {
                "library" => Page::Library,
                "offline" => Page::Offline,
                "album" => Page::Album(s.library.albums[0].id),
                "history" => Page::History,
                "search" => Page::Search,
                "settings" => Page::Settings,
                _ => unknown(rest),
            };
            s.go(page);
        }
        // One of scenes.rs, on top of what is saved by now.
        "scene" => {
            s.go(Page::Search);
            s.clear_search();
            (s.open, s.side, s.sheet) = (false, Side::Cover, crate::Sheet::None);
            crate::scenes::ALL.iter().find(|(name, _)| *name == rest).expect("a scene").1(s);
        }
        "results" => {
            s.query = rune::TextEdit::new("nujabes feather");
            let songs = core::read_songs(&std::fs::read_to_string(rest).expect("read songs"));
            s.results[Kind::Songs as usize].found = Load::Ready(core::Found { songs, ..Default::default() });
            s.asked = "nujabes feather".into();
        }
        // Asks YouTube for real. Keep these few: too many get the address blocked.
        "search" => {
            s.go(Page::Search);
            s.query = rune::TextEdit::new(rest);
            s.search();
        }
        // Another kind of results, by its name on screen, and the result at this place. Both ask YouTube too.
        "tab" => s.show_tab(crate::found::TABS.iter().find(|(_, label)| *label == rest).expect("a tab").0),
        "open-result" => {
            let Load::Ready(found) = &s.results(s.tab).found else { return note("WRONG: no results") };
            let link = found.links[n()].clone();
            note(&format!("opens {:?} by {:?}", link.title, link.by));
            s.open_link(link);
        }
        "play-result" | "queue-result" | "add-result" => {
            let Load::Ready(core::Found { songs: found, .. }) = &s.results(Kind::Songs).found else { return note("no results") };
            let song = found[n()].clone();
            note(&format!("result {} of {}: {} by {}", rest, found.len(), song.title, song.artist));
            if cmd == "play-result" { return s.change(Change::Play { songs: vec![song], at: 0 }) }
            if cmd == "queue-result" { return s.change(Change::Enqueue(song)) }
            s.change(Change::CreateAlbum(if song.album.is_empty() { song.title.clone() } else { song.album.clone() }));
            if let Some(id) = s.library.albums.last().map(|a| a.id) { s.change(Change::AddSong(id, song)) }
        }
        "newest-album" => if let Some(a) = s.library.albums.last() {
            note(&format!("album {:?} with {:?}", a.title, a.songs.iter().map(|x| x.title.as_str()).collect::<Vec<_>>()));
            let id = a.id;
            s.change(Change::PlayList(Source::Album(id), 0));
            s.go(Page::Album(id));
        },
        "open" => s.open = true,
        "side" => {
            let side = match rest { "lyrics" => Side::Lyrics, "queue" => Side::Queue, "tune" => Side::Tune, "cover" => Side::Cover, _ => unknown(rest) };
            if s.side != side { s.show(side) }
        }
        "roman" => s.change(Change::Roman(match rest { "on" => true, "off" => false, _ => unknown(rest) })),
        // `tune -3 125`: semitones and percent.
        "tune" => {
            let (semitones, percent) = rest.split_once(' ').expect("two numbers");
            s.change(Change::Tune(core::Tune { semitones: semitones.parse().expect("a number"), percent: percent.parse().expect("a number") }));
        }
        // `loop 62 83.4`, `loop 62 end` or `loop off`.
        "loop" => s.set_loop(rest.split_once(' ').map(|(from, to)| crate::ab::Loop { from: from.parse().expect("seconds"), to: (to != "end").then(|| to.parse().expect("seconds")) })),
        // What the system's own panel says.
        "panel" => {
            let right = shot::panel().zip(s.song()).is_some_and(|((title, speed), song)| title == song.title && speed == s.playback.speed());
            note(if right { "the panel shows this song" } else { "WRONG: the panel shows something else" });
        }
        // The rest of it: place, speed, cover, and whether there is a next song.
        "knows" => note(&format!("the panel knows: {}", shot::knows())),
        // `discord on` and `off` is the switch, `start` and `quit` is Discord itself, `log` says what it saw.
        "discord" => friends::act(s, rest, note),
        // A press on the row in the settings. The newest version has nothing to press, and ends the script.
        "update" => {
            note(&format!("this is {VERSION}, newer: {:?}", s.updates.newer.as_ref().map(|x| (&x.update.version, &x.step))));
            if s.updates.newer.is_some() { s.press_update(tx) } else { tx.quit() }
        }
        "network" => CUT.store(match rest { "off" => true, "on" => false, _ => unknown(rest) }, Relaxed),
        "close" => tx.close_window(),
        "menu" => note(&shot::menu().join(", ")),
        "hide" => app.hide(),
        // Brings the window to the front, as a second start does.
        "front" => app.open(),
        // `click X Y`, in points from the window's top left, and `wheel X Y BY`, where less than zero goes down a list.
        "click" | "double-click" | "right-click" | "move" | "wheel" => if let Some(w) = window {
            use shot::{CLICK, DOUBLE, MOVE, RIGHT};
            let at: Vec<f64> = rest.split(' ').map(|n| n.parse().expect("a number")).collect();
            match cmd {
                "wheel" => shot::wheel(w, at[0], at[1], at[2] as i32),
                _ => shot::mouse(w, at[0], at[1], match cmd { "click" => CLICK, "double-click" => DOUBLE, "right-click" => RIGHT, _ => MOVE }),
            }
        },
        // `drag X Y DX DY` and `double X Y`, with the same points but from the right or bottom when negative.
        "drag" | "double" => if let Some(w) = window {
            let n: Vec<f64> = rest.split(' ').map(|n| n.parse().expect("a number")).collect();
            let by = if cmd == "drag" { (n[2], n[3]) } else { (0.0, 0.0) };
            note(&shot::drag(w, (n[0], n[1]), by, if cmd == "drag" { 1 } else { 2 }));
        },
        // `frame N`: how the window is, and whether the app asked macOS to move it N times since the last look.
        "frame" => if let Some(w) = window {
            let (moves, now) = shot::frame(w);
            note(&format!("{}asked to move {moves}x, {now}", if moves == n() as u32 { "" } else { "WRONG: " }));
        },
        "button" => if let Some(w) = window { shot::button(w, n()) },
        "behind" => if let Some(w) = window { shot::behind(w) },
        "peek" => if let Some(w) = window { shot::peek(w) },
        "shot" => {
            let shot = window.ok_or("no window".to_owned()).and_then(|w| shot::window(w, rest));
            note(&format!("shot {shot:?}"));
        }
        // Answers the system's file window with a file.
        "choose" => shot::choose(rest),
        "albums" => note(&format!("albums {:?}", s.library.albums.iter().map(|a| (a.title.as_str(), a.songs.len())).collect::<Vec<_>>())),
        // As when someone presses the panel, or something else.
        #[cfg(windows)]
        "focus" => if let Some(w) = window { shot::focus(w, match rest { "on" => true, "off" => false, _ => unknown(rest) }) },
        #[cfg(windows)]
        "system" => shot::system(rest),
        "key" => shot::media_key(match rest { "play" => 0, "pause" => 1, "toggle" => 2, "next" => 4, "prev" => 5, _ => unknown(rest) }),
        "cmd" => note(&format!("menu took it: {}", shot::cmd(rest))),
        "quit" => tx.quit(),
        _ => note("UNKNOWN COMMAND"),
    }
}
