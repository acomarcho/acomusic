//! Notices a song that hangs just before its end.
//!
//! At the end of the file, Rune's Android player tells the decoder once that this was all. When the decoder has no
//! room at that moment the message is lost, and the song never ends: it stands about a second before its end, and
//! still says that it plays.

use std::{sync::{Arc, Condvar, Mutex}, time::{Duration, Instant}};

/// Only this close to the end, in seconds. Anywhere else a song that stands still has another reason.
const NEAR: f64 = 3.0;
/// Standing still for this long isn't a slow moment any more. The position normally moves about every 0.12 s.
const STILL: Duration = Duration::from_secs(2);

#[derive(Default)]
pub struct Hang {
    /// Where the song stood at the last look, and since when.
    stood: Option<(f64, Instant)>,
}

impl Hang {
    /// Look now and then while the song should be moving, with its position and what is left in seconds. True once it hangs.
    pub fn look(&mut self, at: f64, left: f64, now: Instant) -> bool {
        if left > NEAR { self.stood = None; return false }
        match self.stood {
            Some((there, since)) if there == at => now - since >= STILL,
            _ => { self.stood = Some((at, now)); false }
        }
    }

    /// The song has a reason to stand still.
    pub fn forget(&mut self) { self.stood = None }
}

/// How long until it is worth looking again at a song with this much left, in seconds.
pub fn next_look(left: f64) -> Duration {
    if left > NEAR { Duration::from_secs_f64(left) } else { STILL }
}

/// Rings once at a time that can still be changed. One thread does it for as long as the app runs.
pub struct Alarm(Arc<(Mutex<Option<Instant>>, Condvar)>);

impl Alarm {
    pub fn new(ring: impl Fn() + Send + 'static) -> Alarm {
        let shared = Arc::new((Mutex::new(None::<Instant>), Condvar::new()));
        let (alarm, own) = (Alarm(shared.clone()), shared);
        std::thread::spawn(move || {
            let (due, changed) = &*own;
            let mut at = due.lock().unwrap();
            loop {
                let now = Instant::now();
                at = match *at {
                    None => changed.wait(at).unwrap(),
                    Some(due) if due > now => changed.wait_timeout(at, due - now).unwrap().0,
                    Some(_) => {
                        *at = None;
                        drop(at);
                        ring();
                        due.lock().unwrap()
                    }
                }
            }
        });
        alarm
    }

    /// An earlier time that is already set stays. It rings too soon, and whoever hears it sets the next one.
    pub fn set(&self, due: Instant) {
        let mut at = self.0.0.lock().unwrap();
        if at.is_some_and(|at| at <= due) { return }
        *at = Some(due);
        self.0.1.notify_one();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Looks every 0.25 s, as frames do, at a song of 100 s. Returns after how many seconds it counts as hanging.
    fn hangs(at: impl Fn(f64) -> Option<f64>) -> Option<f64> {
        let (mut hang, began) = (Hang::default(), Instant::now());
        (0..80).map(|i| f64::from(i) * 0.25).find(|secs| match at(*secs) {
            Some(at) => hang.look(at, 100.0 - at, began + Duration::from_secs_f64(*secs)),
            None => { hang.forget(); false }
        })
    }

    #[test]
    fn a_song_that_stands_still_before_its_end_hangs() {
        assert_eq!(hangs(|secs| Some((95.0 + secs).min(98.9))), Some(6.0));
    }

    #[test]
    fn a_song_that_moves_or_stands_elsewhere_does_not() {
        assert_eq!(hangs(|secs| Some(90.0 + secs * 0.5)), None, "it moves");
        assert_eq!(hangs(|_| Some(50.0)), None, "far from the end");
        assert_eq!(hangs(|secs| Some(98.0 + (secs / 1.75).floor() * 0.1)), None, "slow, but it moves");
    }

    #[test]
    fn with_the_screen_off_two_looks_are_enough() {
        // Nobody looks between the ones `next_look` asks for. This song hangs at 98.9 s.
        let (mut hang, began, mut secs, mut looks) = (Hang::default(), Instant::now(), 0.0_f64, 0);
        loop {
            let at = (10.0 + secs).min(98.9);
            if hang.look(at, 100.0 - at, began + Duration::from_secs_f64(secs)) { break }
            secs += next_look(100.0 - at).as_secs_f64();
            looks += 1;
            assert!(looks < 5, "never noticed");
        }
        assert_eq!((looks, secs), (2, 92.0), "2 s after it should have ended");
    }

    #[test]
    fn an_alarm_rings_once_at_the_earliest_time() {
        let (ring, rung) = std::sync::mpsc::channel();
        let (alarm, began) = (Alarm::new(move || ring.send(Instant::now()).unwrap()), Instant::now());
        let at = |ms| began + Duration::from_millis(ms);
        for ms in [60_000, 100, 200] { alarm.set(at(ms)) }
        assert!((at(100)..at(5_000)).contains(&rung.recv_timeout(Duration::from_secs(10)).unwrap()));
        assert!(rung.recv_timeout(Duration::from_millis(300)).is_err(), "once is enough");
        alarm.set(at(0));
        assert!(rung.recv_timeout(Duration::from_secs(10)).is_ok(), "and again when asked");
    }

    #[test]
    fn a_pause_starts_the_count_again() {
        // Paused, waiting or held for a moment every second and a half, always at the same place.
        assert_eq!(hangs(|secs| (secs % 1.5 != 0.0).then_some(98.9)), None);
        assert_eq!(hangs(|secs| (secs >= 10.0).then_some(98.9)), Some(12.0));
    }
}
