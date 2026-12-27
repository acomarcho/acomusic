//! Stands in for Discord in tests: it listens in a place of its own, speaks the same protocol, and refuses what Discord
//! refuses. What friends would see is in `profile`. It stays there when the app only hangs up, because nobody has seen
//! the real one take it away then.

use super::{BYE, FRAME, HELLO, PING, PONG, Pipe, frame, message};
use rune_json::{Node, json};
use std::{io::{self, Write}, path::PathBuf, sync::{Arc, Mutex, atomic::{AtomicBool, Ordering::Relaxed}}, thread::{JoinHandle, sleep}, time::{Duration, Instant}};

#[derive(Default, Clone)]
pub struct Seen {
    /// The activity in view, as JSON.
    pub profile: Option<String>,
    /// When each update came.
    pub updates: Vec<Instant>,
    /// When it was told to show nothing.
    pub clears: Vec<Instant>,
    pub calls: usize,
    /// How often a ping was answered.
    pub pongs: usize,
    /// Why something was refused.
    pub refused: Vec<String>,
}

pub struct Standin { seen: Arc<Mutex<Seen>>, stop: Arc<AtomicBool>, thread: Option<JoinHandle<()>> }

impl Standin {
    /// `mute` takes calls and never answers.
    pub fn start(place: PathBuf, mute: bool) -> Standin {
        let (seen, stop) = (Arc::new(Mutex::new(Seen::default())), Arc::new(AtomicBool::new(false)));
        let door = Door::open(&place).expect("a place to listen");
        let (all, end) = (seen.clone(), stop.clone());
        let thread = std::thread::spawn(move || {
            while !end.load(Relaxed) {
                sleep(Duration::from_millis(5));
                let Some(pipe) = door.answer() else { continue };
                all.lock().unwrap().calls += 1;
                // Any error ends the call, as does whoever called.
                talk(pipe, &all, &end, mute).ok();
            }
        });
        Standin { seen, stop, thread: Some(thread) }
    }

    pub fn seen(&self) -> Seen { self.seen.lock().unwrap().clone() }
}

impl Seen {
    /// More than five messages in 20 s, which Discord doesn't take.
    pub fn too_fast(&self) -> bool {
        let mut all = [&self.updates[..], &self.clears].concat();
        all.sort();
        all.windows(6).any(|six| six[5] - six[0] < Duration::from_secs(20))
    }
}

/// Discord quits.
impl Drop for Standin {
    fn drop(&mut self) {
        self.stop.store(true, Relaxed);
        if let Some(thread) = self.thread.take() { thread.join().ok(); }
    }
}

fn talk(mut pipe: Pipe, seen: &Mutex<Seen>, stop: &AtomicBool, mute: bool) -> io::Result<()> {
    let (mut got, mut hello) = (vec![], false);
    while !stop.load(Relaxed) {
        pipe.take(&mut got)?;
        while let Some((kind, body)) = message(&mut got)? {
            if mute { continue }
            let text = String::from_utf8(body).map_err(io::Error::other)?;
            let doc = rune_json::parse(&text).map_err(io::Error::other)?;
            let word = |key: &str| doc.root().get(key).and_then(|x| x.as_str());
            let mut say = |kind, body| pipe.0.write_all(&frame(kind, rune_json::to_string(&body).unwrap().as_bytes()));
            if !hello {
                if kind != HELLO || word("client_id") != Some(super::APP_ID) || doc.root().get("v").and_then(|v| v.as_u64()) != Some(1) {
                    return say(BYE, json!({ "code": 4000, "message": "Invalid Client ID" }));
                }
                hello = true;
                say(FRAME, json!({ "cmd": "DISPATCH", "evt": "READY", "data": json!({ "v": 1 }), "nonce": null }))?;
                say(PING, json!({ "n": 7 }))?;
                continue;
            }
            if kind == PONG && doc.root().get("n").and_then(|n| n.as_u64()) == Some(7) {
                seen.lock().unwrap().pongs += 1;
                continue;
            }
            assert_eq!((kind, word("cmd")), (FRAME, Some("SET_ACTIVITY")));
            let activity = doc.root().get("args").and_then(|args| { args.get("pid")?.as_u64()?; args.get("activity") });
            let mut seen = seen.lock().unwrap();
            let nonce = word("nonce").unwrap();
            let Some(activity) = activity else {
                seen.clears.push(Instant::now());
                seen.profile = None;
                say(FRAME, json!({ "cmd": "SET_ACTIVITY", "data": null, "evt": null, "nonce": nonce }))?;
                continue;
            };
            seen.updates.push(Instant::now());
            match wrong(activity) {
                None => {
                    // The node as it came, so a test sees every word.
                    let (from, to) = (text.find("\"activity\":").unwrap() + 11, text.len());
                    seen.profile = Some(text[from..to].to_owned());
                    say(FRAME, json!({ "cmd": "SET_ACTIVITY", "evt": null, "nonce": nonce }))?;
                }
                Some(why) => {
                    seen.refused.push(why.clone());
                    say(FRAME, json!({ "cmd": "SET_ACTIVITY", "evt": "ERROR", "data": json!({ "code": 4000, "message": why.as_str() }), "nonce": nonce }))?;
                }
            }
        }
        sleep(Duration::from_millis(5));
    }
    Ok(())
}

/// What Discord would refuse about an activity.
fn wrong(a: Node<'_>) -> Option<String> {
    let word = |at: &[&str]| at.iter().try_fold(a, |n, key| n.get(key)).and_then(|x| x.as_str().map(str::to_owned));
    if a.get("type").and_then(|x| x.as_u64()).is_none_or(|x| ![0, 2, 3, 5].contains(&x)) { return Some("type".into()) }
    for at in [&["details"][..], &["state"], &["assets", "large_text"]] {
        if word(at).is_some_and(|x| !(2..=128).contains(&x.trim().encode_utf16().count())) { return Some(format!("the length of {at:?}")) }
    }
    for at in [&["details_url"][..], &["assets", "large_image"]] {
        if word(at).is_some_and(|x| !x.starts_with("https://") || x.len() > 256) { return Some(format!("the link of {at:?}")) }
    }
    None
}

/// Where calls come in, one at a time.
#[cfg(unix)]
struct Door(std::os::unix::net::UnixListener, PathBuf);

#[cfg(unix)]
impl Door {
    fn open(place: &PathBuf) -> io::Result<Door> {
        let door = std::os::unix::net::UnixListener::bind(place)?;
        door.set_nonblocking(true)?;
        Ok(Door(door, place.clone()))
    }

    fn answer(&self) -> Option<Pipe> {
        let (stream, _) = self.0.accept().ok()?;
        stream.set_nonblocking(true).ok()?;
        Some(Pipe(stream))
    }
}

#[cfg(unix)]
impl Drop for Door {
    fn drop(&mut self) { std::fs::remove_file(&self.1).ok(); }
}

#[cfg(windows)]
struct Door(std::cell::RefCell<std::fs::File>, Vec<u16>);

#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateNamedPipeW(name: *const u16, open: u32, mode: u32, most: u32, out: u32, into: u32, wait: u32, security: *const u8) -> std::os::windows::io::RawHandle;
    fn ConnectNamedPipe(pipe: std::os::windows::io::RawHandle, overlapped: *const u8) -> i32;
}

#[cfg(windows)]
impl Door {
    fn open(place: &PathBuf) -> io::Result<Door> {
        use std::os::windows::ffi::OsStrExt;
        let name: Vec<u16> = place.as_os_str().encode_wide().chain([0]).collect();
        Ok(Door(Door::next(&name)?.into(), name))
    }

    /// A pipe for the next call: both ways, not waiting, and up to four at once.
    fn next(name: &[u16]) -> io::Result<std::fs::File> {
        use std::os::windows::io::FromRawHandle;
        // SAFETY: a documented call with a name that ends in a zero. The handle is ours alone.
        unsafe {
            let pipe = CreateNamedPipeW(name.as_ptr(), 3, 1, 4, 4096, 4096, 0, std::ptr::null());
            if pipe as isize == -1 { Err(io::Error::last_os_error()) } else { Ok(std::fs::File::from_raw_handle(pipe)) }
        }
    }

    fn answer(&self) -> Option<Pipe> {
        use std::os::windows::io::AsRawHandle;
        const CONNECTED: i32 = 535;
        // SAFETY: a documented call on a live handle.
        let called = unsafe { ConnectNamedPipe(self.0.borrow().as_raw_handle(), std::ptr::null()) } == 0 && io::Error::last_os_error().raw_os_error() == Some(CONNECTED);
        if !called { return None }
        Some(Pipe(self.0.replace(Door::next(&self.1).ok()?)))
    }
}
