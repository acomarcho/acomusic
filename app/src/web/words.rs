//! The lyrics in view, like `words.rs`. Rune's `Latest` runs work that waits, and a page can't wait.

use crate::core::{self, Lyrics, Song, Trouble};
use rune::Waker;
use std::sync::{Arc, Mutex};

pub struct Words {
    waker: Waker,
    /// The song last asked about, and the latest answer.
    asked: String,
    inbox: Arc<Mutex<Option<Found>>>,
    found: Option<Found>,
}

struct Found { song: String, lyrics: Result<Lyrics, Trouble> }

impl Words {
    pub fn new(waker: Waker) -> Words { Words { waker, asked: String::new(), inbox: Arc::default(), found: None } }

    pub fn follow(&mut self, song: Option<&Song>) -> bool {
        if let Some(song) = song && self.asked != song.id {
            self.asked.clone_from(&song.id);
            if self.of(song).is_none() {
                let (id, inbox, waker) = (song.id.clone(), self.inbox.clone(), self.waker.clone());
                core::lyrics(song, move |lyrics| {
                    *inbox.lock().unwrap() = Some(Found { song: id, lyrics });
                    waker();
                });
            }
        }
        let found = self.inbox.lock().unwrap().take().filter(|f| f.song == self.asked);
        let news = found.is_some();
        if news { self.found = found }
        news
    }

    pub fn of(&self, song: &Song) -> Option<&Result<Lyrics, Trouble>> {
        self.found.as_ref().filter(|f| f.song == song.id).map(|f| &f.lyrics)
    }

    pub fn retry(&mut self) {
        self.asked.clear();
        self.found = None;
    }
}
