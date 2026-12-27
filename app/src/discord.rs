//! Shows the song on Discord, for friends to see. Only when someone switched that on.
//!
//! Discord listens on a socket, or on a named pipe on Windows, on the same computer. A message is two numbers, what
//! kind it is and how long, and then JSON: https://docs.discord.com/developers/topics/rpc. One thread does all of the
//! talking, and the app only leaves the latest state for it. When nothing should show, it tells Discord so and hangs up.
//! An app that quits only hangs up.

use crate::{core::Song, platform::Playing};
use rune_json::{Value, json};
use std::{io::{self, Read, Write}, path::PathBuf, sync::{Arc, Condvar, Mutex}, time::{Duration, Instant, SystemTime, UNIX_EPOCH}};

#[cfg(any(test, feature = "drive"))]
pub mod standin;
#[cfg(test)]
pub mod tests;

/// The number of the app in Discord's developer portal. Everyone may know it. Discord shows the name it has there.
pub const APP_ID: &str = "1586663372357640204";

/// A song has to stay this long, so skipping through ten shows only the last.
const CALM: Duration = Duration::from_secs(1);
/// Between two songs.
const GAP: Duration = Duration::from_secs(5);
/// Discord takes five messages in 20 s. A song is never the fifth, so there is always room to take it away.
const SPAN: Duration = Duration::from_secs(21);
const SONGS: usize = 4;
/// Between two tries to reach Discord. Tests don't have that long.
const AGAIN: Duration = Duration::from_secs(if cfg!(test) { 3 } else { 15 });
/// How often to look whether Discord is still there.
const LOOK: Duration = Duration::from_secs(5);
/// It has this long to answer, and this is how often to look for that.
const PATIENCE: Duration = Duration::from_secs(5);
const SOON: Duration = Duration::from_millis(50);
/// Times that differ by less than this many milliseconds are the same.
const CLOSE: i64 = 1000;

/// What friends see.
#[derive(Clone)]
struct Activity {
    song: Song,
    /// When the song began and when it will end, in milliseconds since 1970. Nothing while it waits for bytes. Nothing either
    /// while a part of it repeats, or each turn would be news and use up the few messages Discord takes.
    times: Option<(i64, i64)>,
}

impl Activity {
    fn of(now: &Playing) -> Option<Activity> {
        if !now.on { return None }
        let clock = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
        // Friends' clocks run at normal speed, so a faster song is a shorter one.
        let pace = now.pace();
        let ms = |secs: f64| (secs / pace * 1000.0) as i64;
        Some(Activity { song: now.song.clone(), times: (pace > 0.0 && now.length > 0.0 && !now.loops).then(|| (clock - ms(now.at), clock - ms(now.at) + ms(now.length))) })
    }

    fn is_like(&self, other: &Activity) -> bool {
        self.song == other.song && match (self.times, other.times) {
            (Some(a), Some(b)) => (a.0 - b.0).abs() < CLOSE && (a.1 - b.1).abs() < CLOSE,
            (a, b) => a == b,
        }
    }

    fn json(&self) -> Value {
        let song = &self.song;
        // 2 is "Listening to", and shows the title instead of the app's name in the list of friends.
        let mut all = json!({ "type": 2, "status_display_type": 2, "details": fit(&song.title) });
        if is_youtube(&song.id) { all["details_url"] = format!("https://music.youtube.com/watch?v={}", song.id).into() }
        if !song.artist.is_empty() { all["state"] = fit(&song.artist).into() }
        if let Some((start, end)) = self.times { all["timestamps"] = json!({ "start": start, "end": end }) }
        // Discord fetches the cover by itself, so a file on this computer is no use to it.
        if song.art.starts_with("https://") {
            all["assets"] = json!({ "large_image": song.art.as_str() });
            if !song.album.is_empty() { all["assets"]["large_text"] = fit(&song.album).into() }
        }
        all
    }
}

/// Songs from elsewhere have another kind of id, and no page to link to.
fn is_youtube(id: &str) -> bool { id.len() == 11 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') }

/// Discord refuses texts of less than 2 or more than 128 characters, as JavaScript counts them.
fn fit(words: &str) -> String {
    let long = |words: &str| words.encode_utf16().count();
    // A letter that looks like a space, because Discord cuts real ones off.
    if long(words) < 2 { return format!("{words:\u{3164}<2}") }
    if long(words) <= 128 { return words.to_owned() }
    let mut cut = words.to_owned();
    while long(&cut) > 127 { cut.pop(); }
    cut.trim_end().to_owned() + "…"
}

/// What should show, and since when.
struct Want { activity: Option<Activity>, since: Instant }

pub struct Discord(Arc<(Mutex<Want>, Condvar)>);

impl Discord {
    pub fn new() -> Discord { Discord::at(places) }

    /// `places` tells where Discord may listen.
    fn at(places: impl Fn() -> Vec<PathBuf> + Send + 'static) -> Discord {
        let shared = Arc::new((Mutex::new(Want { activity: None, since: Instant::now() }), Condvar::new()));
        let own = shared.clone();
        std::thread::spawn(move || run(&own, Talk { places: Box::new(places), line: None, shown: None, told: None, sent: vec![], tried: None }));
        Discord(shared)
    }

    /// Shows this from now on, or nothing. Never waits for Discord.
    pub fn show(&self, now: Option<&Playing>) {
        let activity = now.and_then(Activity::of);
        let mut want = self.0.0.lock().unwrap();
        let same = match (&want.activity, &activity) { (Some(a), Some(b)) => a.is_like(b), (a, b) => a.is_none() && b.is_none() };
        if same { return }
        *want = Want { activity, since: Instant::now() };
        self.0.1.notify_one();
    }
}

fn run((want, changed): &(Mutex<Want>, Condvar), mut talk: Talk) {
    let mut now = want.lock().unwrap();
    loop {
        let (activity, since) = (now.activity.clone(), now.since);
        drop(now);
        let wait = match &activity {
            Some(activity) => talk.step(activity, since),
            None => { talk.end(); Duration::MAX }
        };
        now = want.lock().unwrap();
        if now.since == since { now = changed.wait_timeout(now, wait).unwrap().0 }
    }
}

/// How much of `time` is left since `then`.
fn left(then: Option<Instant>, time: Duration) -> Duration { then.map_or(Duration::ZERO, |then| time.saturating_sub(then.elapsed())) }

struct Talk {
    places: Box<dyn Fn() -> Vec<PathBuf> + Send>,
    line: Option<Line>,
    /// What Discord was told on this line.
    shown: Option<Activity>,
    told: Option<Instant>,
    /// When the last messages went out, on any line.
    sent: Vec<Instant>,
    /// The last try to reach Discord.
    tried: Option<Instant>,
}

impl Talk {
    /// Does what can be done now to show this, and tells how long until there is more to do.
    fn step(&mut self, activity: &Activity, since: Instant) -> Duration {
        if self.line.as_mut().is_some_and(|line| line.listen().is_err()) { self.clear(); self.lost() }
        if self.shown.as_ref().is_some_and(|shown| shown.is_like(activity)) { return LOOK }
        self.sent.retain(|sent| sent.elapsed() < SPAN);
        let early = left(Some(since), CALM).max(left(self.told, GAP)).max(left(self.sent.iter().rev().nth(SONGS - 1).copied(), SPAN));
        if !early.is_zero() { return early }
        let Some(line) = &mut self.line else {
            let early = left(self.tried, AGAIN);
            if !early.is_zero() { return early }
            self.tried = Some(Instant::now());
            self.line = (self.places)().iter().find_map(|place| Line::open(place).ok());
            return if self.line.is_some() { SOON } else { AGAIN };
        };
        if !line.ready {
            if left(self.tried, PATIENCE).is_zero() { self.lost() }
            return SOON;
        }
        self.told = Some(Instant::now());
        self.sent.push(Instant::now());
        match line.tell(Some(activity)) {
            Ok(()) => self.shown = Some(activity.clone()),
            Err(_) => self.lost(),
        }
        LOOK
    }

    /// Takes the song off the profile. Waits a moment for the answer, so Discord has read it before the line ends.
    fn clear(&mut self) {
        let Some(line) = self.line.as_mut().filter(|_| self.shown.is_some()) else { return };
        let now = Instant::now();
        self.sent.push(now);
        if line.tell(None).is_err() { return }
        while !line.cleared && now.elapsed() < Duration::from_secs(1) && line.listen().is_ok() { std::thread::sleep(Duration::from_millis(5)) }
    }

    fn lost(&mut self) { (self.line, self.shown) = (None, None) }

    /// Shows nothing and hangs up. When the music goes on there is no reason to wait before the next call.
    fn end(&mut self) {
        self.clear();
        if self.line.as_ref().is_some_and(|line| line.ready) { self.tried = None }
        self.lost();
    }
}

/// The kinds of messages.
const HELLO: u32 = 0;
const FRAME: u32 = 1;
const BYE: u32 = 2;
const PING: u32 = 3;
const PONG: u32 = 4;
/// Discord repeats this in its answer.
const CLEAR: &str = "clear";
/// No message is longer. A larger number means that this isn't Discord.
const LONGEST: usize = 64 << 10;

fn frame(kind: u32, body: &[u8]) -> Vec<u8> { [&kind.to_le_bytes(), &(body.len() as u32).to_le_bytes(), body].concat() }

/// Takes the first message out of `got`, once all of it is there.
fn message(got: &mut Vec<u8>) -> io::Result<Option<(u32, Vec<u8>)>> {
    let Some((head, rest)) = got.split_first_chunk::<8>() else { return Ok(None) };
    let number = |at: usize| u32::from_le_bytes([head[at], head[at + 1], head[at + 2], head[at + 3]]);
    let (kind, length) = (number(0), number(4) as usize);
    if length > LONGEST { return Err(io::ErrorKind::InvalidData.into()) }
    let Some(body) = rest.get(..length).map(<[u8]>::to_vec) else { return Ok(None) };
    got.drain(..8 + length);
    Ok(Some((kind, body)))
}

struct Line { pipe: Pipe, got: Vec<u8>, /** Discord said hello. */ ready: bool, /** It took the song away. */ cleared: bool }

impl Line {
    fn open(place: &PathBuf) -> io::Result<Line> {
        let mut line = Line { pipe: Pipe::open(place)?, got: vec![], ready: false, cleared: false };
        line.say(HELLO, &json!({ "v": 1, "client_id": APP_ID }))?;
        Ok(line)
    }

    /// In one piece, as Discord wants it.
    fn say(&mut self, kind: u32, body: &Value) -> io::Result<()> {
        self.pipe.0.write_all(&frame(kind, rune_json::to_string(body).map_err(io::Error::other)?.as_bytes()))
    }

    /// Without an activity, Discord shows nothing.
    fn tell(&mut self, activity: Option<&Activity>) -> io::Result<()> {
        let mut args = json!({ "pid": std::process::id() });
        if let Some(activity) = activity { args["activity"] = activity.json() }
        self.say(FRAME, &json!({ "cmd": "SET_ACTIVITY", "nonce": if activity.is_some() { "show" } else { CLEAR }, "args": args }))
    }

    /// Reads what came. An error when Discord is gone, or refused something and so still shows what was there before.
    fn listen(&mut self) -> io::Result<()> {
        self.pipe.take(&mut self.got)?;
        while let Some((kind, body)) = message(&mut self.got)? {
            match kind {
                PING => self.pipe.0.write_all(&frame(PONG, &body))?,
                BYE => return Err(io::ErrorKind::ConnectionAborted.into()),
                FRAME => {
                    let text = String::from_utf8_lossy(&body);
                    let reply = rune_json::parse(&text).map_err(io::Error::other)?;
                    match reply.root().get("evt").and_then(|evt| evt.as_str()) {
                        Some("READY") => self.ready = true,
                        Some("ERROR") => return Err(io::ErrorKind::InvalidInput.into()),
                        _ => self.cleared |= reply.root().get("nonce").and_then(|nonce| nonce.as_str()) == Some(CLEAR),
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }
}

/// Test builds only know a place of their own, so none ever writes on the profile of whoever uses the computer.
#[cfg(feature = "drive")]
fn places() -> Vec<PathBuf> { vec![crate::drive::friends::place()] }
#[cfg(all(feature = "dev", not(feature = "drive")))]
fn places() -> Vec<PathBuf> { std::env::var_os("ACOMUSIC_DISCORD").map(PathBuf::from).into_iter().collect() }
#[cfg(not(any(feature = "dev", feature = "drive")))]
fn places() -> Vec<PathBuf> { usual_places(|name| std::env::var_os(name)) }

/// Several Discords can run at once, and each takes the next number.
#[cfg_attr(any(feature = "dev", feature = "drive"), allow(dead_code))]
#[cfg(windows)]
fn usual_places(_: impl Fn(&str) -> Option<std::ffi::OsString>) -> Vec<PathBuf> {
    (0..10).map(|n| format!(r"\\.\pipe\discord-ipc-{n}").into()).collect()
}

/// Several Discords can run at once, and each takes the next number.
#[cfg_attr(any(feature = "dev", feature = "drive"), allow(dead_code))]
#[cfg(unix)]
fn usual_places(var: impl Fn(&str) -> Option<std::ffi::OsString>) -> Vec<PathBuf> {
    let mut folders: Vec<PathBuf> = ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"].into_iter().filter_map(&var).map(PathBuf::from).collect();
    folders.push("/tmp".into());
    // Flatpak and Snap give each app a folder of its own in there.
    if let Some(own) = var("XDG_RUNTIME_DIR").map(PathBuf::from) {
        let inside = |folder: PathBuf| std::fs::read_dir(folder).into_iter().flatten().flatten().map(|x| x.path());
        folders.extend(inside(own.join("app")));
        folders.extend(inside(own.join(".flatpak")).map(|app| app.join("xdg-run")));
        folders.extend(inside(own).filter(|x| x.file_name().is_some_and(|name| name.to_string_lossy().starts_with("snap."))));
    }
    folders.iter().flat_map(|folder| (0..10).map(move |n| folder.join(format!("discord-ipc-{n}")))).collect()
}

/// The connection. Reading never waits.
#[cfg(unix)]
struct Pipe(std::os::unix::net::UnixStream);
#[cfg(windows)]
struct Pipe(std::fs::File);

#[cfg(unix)]
impl Pipe {
    fn open(place: &PathBuf) -> io::Result<Pipe> {
        let stream = std::os::unix::net::UnixStream::connect(place)?;
        stream.set_nonblocking(true)?;
        Ok(Pipe(stream))
    }

    /// Adds what has arrived to `got`.
    fn take(&mut self, got: &mut Vec<u8>) -> io::Result<()> {
        let mut some = [0; 4096];
        loop {
            match self.0.read(&mut some) {
                Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
                Ok(n) => got.extend(&some[..n]),
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Ok(()),
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
    }
}

#[cfg(windows)]
impl Pipe {
    fn open(place: &PathBuf) -> io::Result<Pipe> {
        use std::os::windows::fs::OpenOptionsExt;
        // Whoever made the pipe may learn who we are, but not act in our name.
        const IDENTIFICATION: u32 = 1 << 16;
        std::fs::File::options().read(true).write(true).security_qos_flags(IDENTIFICATION).open(place).map(Pipe)
    }

    /// Adds what has arrived to `got`.
    fn take(&mut self, got: &mut Vec<u8>) -> io::Result<()> {
        use std::{ffi::c_void, os::windows::io::AsRawHandle, ptr::null_mut};
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn PeekNamedPipe(pipe: *mut c_void, out: *mut u8, cap: u32, read: *mut u32, there: *mut u32, left: *mut u32) -> i32;
        }
        let mut there = 0;
        // SAFETY: a documented getter on a live handle, which only writes that number.
        if unsafe { PeekNamedPipe(self.0.as_raw_handle(), null_mut(), 0, null_mut(), &mut there, null_mut()) } == 0 { return Err(io::Error::last_os_error()) }
        let old = got.len();
        got.resize(old + there as usize, 0);
        self.0.read_exact(&mut got[old..])
    }
}
