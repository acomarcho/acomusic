//! The lyrics in view.

use crate::core::{self, Lyrics, Song, Trouble};
use rune::{Latest, Waker};

/// Looks up lyrics whenever the song in view is another one, however it came to be that. Rune's `Latest` does what
/// people use an effect with a dependency for in React: told the song before every frame, it asks once per song, and
/// drops the answer for one that is no longer wanted.
pub struct Words {
    finder: Latest<Found>,
    found: Option<Found>,
    /// Where they come from. Pictures and tests bring their own.
    pub source: fn(&Song) -> Result<Lyrics, Trouble>,
}

struct Found { song: String, lyrics: Result<Lyrics, Trouble> }

impl Words {
    /// `waker` makes a frame, for the answer to be picked up.
    pub fn new(waker: Waker) -> Words { Words { finder: Latest::new(waker), found: None, source: core::lyrics } }

    /// Call before each frame with the song whose lyrics are in view, if any. True when lyrics came in.
    pub fn follow(&mut self, song: Option<&Song>) -> bool {
        match song {
            // Back before the next song's came. Those are no longer wanted.
            Some(song) if self.of(song).is_some() => self.finder.cancel(),
            Some(song) => {
                let (song, source) = (song.clone(), self.source);
                self.finder.request_if_changed(&song.id.clone(), move |id| Found { song: id, lyrics: source(&song) });
            }
            None => {}
        }
        let found = self.finder.take();
        let news = found.is_some();
        if news { self.found = found }
        news
    }

    /// The lyrics of this song, or why there are none. `None` while they are on their way.
    pub fn of(&self, song: &Song) -> Option<&Result<Lyrics, Trouble>> {
        self.found.as_ref().filter(|f| f.song == song.id).map(|f| &f.lyrics)
    }

    /// Forgets what was found, so the next frame asks again.
    pub fn retry(&mut self) {
        self.finder.cancel();
        self.found = None;
    }
}
