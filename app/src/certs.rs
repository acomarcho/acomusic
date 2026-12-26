//! The certificates this Mac trusts, for the core to check servers with. Asking macOS takes 0.2 s, one request at a
//! time, so it is done once for all of them. Kept in memory only. Without a list the core asks macOS itself.

use std::{sync::{Arc, Condvar, Mutex, MutexGuard}, time::{Duration, SystemTime}};

/// A certificate the user blocks while the app is open counts from the next time the list is read. The first requests
/// after this long still go by the old one, while the new one is read.
const OLD: Duration = Duration::from_secs(3600);

pub struct Certs {
    state: Mutex<State>,
    done: Condvar,
    read: fn() -> Option<Vec<u8>>,
}

struct State {
    list: Option<Arc<Vec<u8>>>,
    /// When the last read ended, also one that failed.
    read_at: Option<SystemTime>,
    reading: bool,
}

impl Certs {
    pub const fn new(read: fn() -> Option<Vec<u8>>) -> Certs {
        Certs { state: Mutex::new(State { list: None, read_at: None, reading: false }), done: Condvar::new(), read }
    }

    fn state(&self) -> MutexGuard<'_, State> { self.state.lock().unwrap_or_else(|broken| broken.into_inner()) }

    /// Reads the list in the background, unless that is going on already.
    pub fn refresh(&'static self) {
        if std::mem::replace(&mut self.state().reading, true) { return }
        let work = move || {
            let list = (self.read)().map(Arc::new);
            self.finish(list);
        };
        // Without a thread there is no list, as when reading fails.
        if std::thread::Builder::new().spawn(work).is_err() { self.finish(None) }
    }

    fn finish(&self, list: Option<Arc<Vec<u8>>>) {
        *self.state() = State { list, read_at: Some(SystemTime::now()), reading: false };
        self.done.notify_all();
    }

    /// The list for one request. Waits for the first read, so not for the thread that draws.
    pub fn get(&'static self) -> Option<Arc<Vec<u8>>> {
        let state = self.done.wait_while(self.state(), |s| s.reading && s.read_at.is_none()).unwrap_or_else(|broken| broken.into_inner());
        let (list, old) = (state.list.clone(), state.read_at.is_some_and(|at| at.elapsed().map_or(true, |age| age > OLD)));
        drop(state);
        if old { self.refresh() }
        list
    }

    /// Asks with the list. `None` means that it wasn't enough for a server, so it may be out of date. Then one more try
    /// without it goes by what the system says now, and that answer stands.
    pub fn ask<T>(&'static self, ask: impl Fn(&[u8]) -> Option<T>) -> Option<T> {
        let Some(list) = self.get() else { return ask(&[]) };
        ask(&list).or_else(|| {
            let answer = ask(&[]);
            // Last, because macOS reads for one at a time.
            self.refresh();
            answer
        })
    }
}

#[cfg(test)]
mod tests;
