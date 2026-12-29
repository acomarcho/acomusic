//! Stands in for Discord in tests: it listens in a place of its own, speaks the same protocol, and refuses what Discord
//! refuses. What friends would see is in `profile`. It stays there when the app only hangs up, because nobody has seen
//! the real one take it away then.

use super::{BYE, FRAME, HELLO, PING, PONG, Pipe, Wire, Wires, frame, message};
use rune_json::{Node, json};
use std::{io, path::PathBuf, sync::{Arc, Mutex, atomic::{AtomicBool, Ordering::Relaxed}}, thread::{JoinHandle, sleep}, time::{Duration, Instant}};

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
        let door = Wires.listen(&place).expect("a place to listen");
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

fn talk(mut pipe: Box<dyn Pipe>, seen: &Mutex<Seen>, stop: &AtomicBool, mute: bool) -> io::Result<()> {
    let (mut got, mut hello) = (vec![], false);
    while !stop.load(Relaxed) {
        pipe.take(&mut got)?;
        while let Some((kind, body)) = message(&mut got)? {
            if mute { continue }
            let text = String::from_utf8(body).map_err(io::Error::other)?;
            let doc = rune_json::parse(&text).map_err(io::Error::other)?;
            let word = |key: &str| doc.root().get(key).and_then(|x| x.as_str());
            let mut say = |kind, body| pipe.write_all(&frame(kind, rune_json::to_string(&body).unwrap().as_bytes()));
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
