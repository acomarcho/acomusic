//! The picture of the song that is on, for systems that want the picture itself and not a link to it.

use crate::{App, core};
use rune::AppHandle;
use std::{sync::{Arc, Mutex}, time::{Duration, Instant}};

/// The bytes of a picture's file.
pub type Bytes = Arc<Vec<u8>>;

enum State { Busy, Here, Failed(Instant) }

struct Now { song: String, link: String, state: State, picture: Option<Bytes> }

/// Holds the latest picture asked for. `get` is what fetches one.
pub struct Cover<F> { get: F, now: Arc<Mutex<Now>> }

/// A picture that failed is tried again after this.
const AGAIN: Duration = if cfg!(test) { Duration::from_millis(600) } else { Duration::from_secs(60) };

/// Reads the file of a saved song, or downloads.
pub fn read(link: &str) -> Option<Vec<u8>> {
    match link.strip_prefix("file://") {
        Some(file) => std::fs::read(file).ok(),
        None => core::fetch(link, 4 << 20).ok(),
    }
}

impl<F: Fn(&str) -> Option<Vec<u8>> + Copy + Send + 'static> Cover<F> {
    pub fn new(get: F) -> Cover<F> {
        Cover { get, now: Arc::new(Mutex::new(Now { song: String::new(), link: String::new(), state: State::Here, picture: None })) }
    }

    /// The picture of `song` behind `link` if it is here. If not it gets fetched, and `came` runs once it is. A song that has
    /// just been saved has another link, and keeps the picture it had until then.
    pub fn of(&self, song: &str, link: &str, came: impl FnOnce() + Send + 'static) -> Option<Bytes> {
        if link.is_empty() { return None }
        let mut now = self.now.lock().unwrap();
        let known = now.link == link;
        if !known && now.song != song { now.picture = None }
        now.song = song.to_owned();
        if known && match now.state { State::Failed(when) => when.elapsed() < AGAIN, _ => true } { return now.picture.clone() }
        (now.link, now.state) = (link.to_owned(), State::Busy);
        let (get, link, all) = (self.get, link.to_owned(), self.now.clone());
        std::thread::spawn(move || {
            let bytes = get(&link);
            let mut now = all.lock().unwrap();
            // Another song is on by now.
            if now.link != link { return }
            let Some(bytes) = bytes else { now.state = State::Failed(Instant::now()); return };
            (now.state, now.picture) = (State::Here, Some(Arc::new(bytes)));
            drop(now);
            came()
        });
        now.picture.clone()
    }
}

/// Has the app tell the system about the song again.
pub fn tell_again(app: &AppHandle<App>) {
    app.update_if(|s: &mut App, _| { s.tell_system(); false });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{sync::{atomic::{AtomicUsize, Ordering::Relaxed}, mpsc::{Sender, channel}}};

    #[test]
    fn a_picture_is_fetched_once_and_a_failed_one_again_when_asked() {
        static ASKED: AtomicUsize = AtomicUsize::new(0);
        fn get(link: &str) -> Option<Vec<u8>> {
            let n = ASKED.fetch_add(1, Relaxed);
            if link == "slow" { std::thread::sleep(Duration::from_millis(200)) }
            (link != "bad" || n > 1).then(|| link.into())
        }
        let (tell, told) = channel();
        let came = |tell: &Sender<()>| { let tell = tell.clone(); move || tell.send(()).unwrap() };
        let soon = Duration::from_millis(300);
        let cover = Cover::new(get);
        assert!(cover.of("a", "", came(&tell)).is_none() && ASKED.load(Relaxed) == 0);
        // Skipped before it came, so nobody hears of it.
        assert!(cover.of("a", "slow", came(&tell)).is_none());
        assert!(cover.of("b", "bad", came(&tell)).is_none());
        assert!(told.recv_timeout(soon).is_err(), "told about one that isn't here");
        assert!(cover.of("b", "bad", came(&tell)).is_none() && ASKED.load(Relaxed) == 2, "asked again right away");
        std::thread::sleep(AGAIN);
        assert!(cover.of("b", "bad", came(&tell)).is_none());
        told.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(**cover.of("b", "bad", came(&tell)).unwrap(), *b"bad");
        assert_eq!(ASKED.load(Relaxed), 3);
        // Saved by now, so the link is another. The picture stays until the new one is here.
        assert_eq!(**cover.of("b", "file", came(&tell)).unwrap(), *b"bad");
        told.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(**cover.of("b", "file", came(&tell)).unwrap(), *b"file");
        assert!(cover.of("c", "slow", came(&tell)).is_none(), "the picture of another song");
    }
}
