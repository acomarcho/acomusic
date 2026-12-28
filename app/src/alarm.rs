//! An alarm clock, for what has to happen while no frames run.

use std::{sync::{Arc, Condvar, Mutex}, time::Instant};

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
    use std::time::Duration;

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
}
