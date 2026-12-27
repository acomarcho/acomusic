//! What media keys, headsets and the system's own controls can ask for. Each system says it in its own way, see
//! `platform.rs`, and it all ends up here.

use crate::{App, core::{Change, Repeat, Tune}};
use rune::MediaKey;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Ask {
    PlayPause,
    Play,
    Pause,
    /// A pause that goes back to the start of the song.
    Stop,
    Next,
    Previous,
    /// Jumps to a place in the song, or this far from where it is, in seconds.
    To(f64),
    By(f64),
    Repeat(Repeat),
    /// The next of the three, as the app's own button does.
    TurnRepeat,
    Speed(f64),
}

impl Repeat {
    pub fn next(self) -> Repeat { match self { Repeat::Off => Repeat::All, Repeat::All => Repeat::One, Repeat::One => Repeat::Off } }
}

impl App {
    /// Does it, and tells the system what became of it. No frames run while the window is hidden, so nobody else would.
    pub fn obey(&mut self, ask: Ask) {
        match ask {
            Ask::PlayPause => self.toggle(),
            Ask::Play => if !self.is_on() { self.toggle() },
            Ask::Pause => self.pause(),
            Ask::Stop => {
                self.pause();
                self.seek(0.0);
            }
            Ask::Next => self.change(Change::Next),
            Ask::Previous => self.previous(),
            Ask::To(secs) => self.seek(secs.max(0.0)),
            Ask::By(secs) => {
                let (to, length) = (self.playback.time() + secs, self.playback.duration());
                if length > 0.0 && to >= length { self.change(Change::Next) } else { self.seek(to.max(0.0)) }
            }
            Ask::Repeat(repeat) => self.change(Change::Repeat(repeat)),
            Ask::TurnRepeat => self.change(Change::Repeat(self.library.repeat.next())),
            Ask::Speed(speed) => self.change(Change::Tune(Tune { percent: (speed * 100.0).round() as i64, ..self.library.tune })),
        }
        self.follow_sound();
    }

    /// A media key while the window has the focus. False for one that does nothing here.
    pub fn media_key(&mut self, key: MediaKey) -> bool {
        self.obey(match key {
            MediaKey::PlayPause => Ask::PlayPause,
            MediaKey::Play => Ask::Play,
            MediaKey::Pause => Ask::Pause,
            MediaKey::Stop => Ask::Stop,
            MediaKey::Next => Ask::Next,
            MediaKey::Previous => Ask::Previous,
            _ => return false,
        });
        true
    }

    /// Whether "next" leads anywhere. Songs of the list that are still on their way count.
    pub fn has_next(&self) -> bool {
        let l = &self.library;
        l.at.is_some_and(|at| at + 1 < l.queue.len()) || l.repeat == Repeat::All || l.rest.is_some()
    }
}
