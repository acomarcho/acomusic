//! Gets the songs to keep offline, one after the other, on a thread that lives as long as there is
//! something to do. All state worth keeping is in the files, so it can be killed at any point.

use crate::{App, core::{self, Song}, player};
use rune::AppHandle;
use std::sync::{Arc, Condvar, Mutex};

#[derive(Default)]
struct Work {
    todo: Vec<Song>,
    running: bool,
}

#[derive(Default)]
pub struct Saver {
    work: Arc<(Mutex<Work>, Condvar)>,
    /// The song being fetched and how much of it is here, from 0 to 1.
    pub now: Option<(String, f32)>,
    /// The disk is full. Saving waits until someone keeps or lets go of a song.
    pub full: bool,
    /// Songs YouTube refuses. Asked again when the app starts or someone presses the button.
    pub refused: Vec<String>,
}

impl Saver {
    /// Someone asked for these songs or let go of them, so tries that came to nothing no longer count.
    pub fn again(&mut self, songs: &[Song]) {
        self.full = false;
        self.refused.retain(|id| songs.iter().all(|x| x.id != *id));
    }

    /// Works on exactly these songs from now on. Also ends a wait for the network early.
    pub fn follow(&mut self, todo: Vec<Song>, handle: &AppHandle<App>) {
        if todo.is_empty() { self.now = None }
        let (lock, news) = &*self.work;
        let mut work = lock.lock().unwrap();
        let idle = !work.running && !todo.is_empty();
        work.running |= idle;
        work.todo = todo;
        news.notify_all();
        if idle {
            let (work, handle) = (self.work.clone(), handle.clone());
            std::thread::spawn(move || run(&work, &handle));
        }
    }
}

fn run((lock, news): &(Mutex<Work>, Condvar), handle: &AppHandle<App>) {
    let mut tries = 0;
    loop {
        let song = {
            let mut work = lock.lock().unwrap();
            let Some(song) = work.todo.first().cloned() else {
                work.running = false;
                return;
            };
            song
        };
        let done = |work: &mut Work| work.todo.retain(|x| x.id != song.id);
        match core::save(&song) {
            Ok(piece) => {
                tries = 0;
                let part = piece.have as f32 / piece.bytes.max(1) as f32;
                if piece.have == piece.bytes { done(&mut lock.lock().unwrap()) }
                handle.update(move |s, _| s.saving(&song.id, part));
            }
            Err(t) if t.refused || t.full => {
                let mut work = lock.lock().unwrap();
                if t.full { work.todo.clear() } else { done(&mut work) }
                handle.update(move |s, _| s.not_saved(&song, t));
            }
            Err(_) => {
                let mut work = lock.lock().unwrap();
                // The others may have more luck.
                if work.todo.first().is_some_and(|x| x.id == song.id) { work.todo.rotate_left(1) }
                let _ = news.wait_timeout(work, player::wait(tries)).unwrap();
                tries += 1;
            }
        }
    }
}
