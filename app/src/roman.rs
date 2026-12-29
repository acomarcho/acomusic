//! Lyrics in Latin letters under the original, for someone who can't read its script. See `romanize/` for how that is done.

use crate::{App, core::{self, Lyrics, Song, Trouble}};
use acomusic_romanize::{Readings, Scripts, Sung};
use rune::{Latest, Tx, Waker};
use std::{sync::Arc, time::{Duration, Instant}};

/// Writes the lyrics in view in Latin letters while the switch is on, as `Words` looks them up. Japanese needs its
/// readings for that, which come from the network the first time.
pub struct Roman {
    writer: Latest<Written>,
    written: Option<Written>,
    /// Asked once for all songs that wait for it: only four requests of the app run at a time, and lyrics need them too.
    finder: Latest<Result<Readings, Trouble>>,
    /// Takes some megabytes, so it is only here while a song is being written.
    readings: Option<Result<Arc<Readings>, Trouble>>,
    /// Since when a song waits for the readings.
    since: Option<Instant>,
    /// That takes so long that something should say why.
    pub slow: bool,
    pub patience: Duration,
    /// Where the readings come from. Pictures and tests bring their own.
    pub source: fn() -> Result<Readings, Trouble>,
    /// Asks for one song at a time, or a slow answer for each of a few songs in a row would hold up all lyrics.
    listener: Latest<Heard>,
    heard: Option<Heard>,
    /// Where it comes from how a song is sung.
    pub ear: fn(&Song, &Lyrics) -> Result<String, Trouble>,
}

/// A song in Latin letters by someone who heard it. Nothing when there is none.
struct Heard { song: String, typed: String }

/// One line for each of the lyrics, empty where there is nothing to add. With `trouble` the Japanese ones are missing.
/// `heard`: with the readings of someone who heard it.
struct Written { song: String, lines: Vec<String>, trouble: Option<Trouble>, heard: bool }

pub fn scripts(lyrics: &Lyrics) -> Scripts { Scripts::of(lyrics.lines.iter().map(|l| &*l.1)) }

impl Roman {
    /// `waker` makes a frame, for the lines to be picked up.
    pub fn new(waker: Waker) -> Roman {
        Roman {
            writer: Latest::new(waker.clone()), written: None, finder: Latest::new(waker.clone()), readings: None,
            since: None, slow: false, patience: Duration::from_secs(1), source: core::readings,
            listener: Latest::new(waker), heard: None, ear: core::sung,
        }
    }

    /// Asks how the song in view is sung. It is written without that first, and again when the answer is there.
    fn listen(&mut self, wanted: Option<(&Song, &Lyrics)>) {
        if let Some(heard) = self.listener.take() { self.heard = Some(heard) }
        let Some((song, lyrics)) = wanted.filter(|(song, lyrics)| !self.listener.is_busy() && self.typed(song).is_none() && scripts(lyrics).japanese) else { return };
        let ear = self.ear;
        // Without an answer the dictionary has to do.
        self.listener.request((song.clone(), lyrics.clone()), move |(song, lyrics)| Heard { typed: ear(&song, &lyrics).unwrap_or_default(), song: song.id });
    }

    /// How this song is sung. `None` before anyone was asked.
    fn typed(&self, song: &Song) -> Option<&str> { self.heard.as_ref().filter(|h| h.song == song.id).map(|h| &*h.typed) }

    /// Whether there is nothing left to do for this song.
    fn done(&self, song: &Song) -> bool {
        self.of(song).is_some_and(|w| w.heard || w.trouble.is_some() || self.typed(song).is_none_or(str::is_empty))
    }

    /// Call before each frame with the lyrics to write, if any. True when something came in.
    fn follow(&mut self, wanted: Option<(&Song, &Lyrics)>, tx: &mut Tx) -> bool {
        self.listen(wanted);
        let was = self.slow;
        let Some((song, lyrics)) = wanted.filter(|(song, _)| !self.done(song)) else {
            // Nobody waits any more. Lines on their way may still land, for when someone comes back to them. The readings
            // are on the disk by then, and why they didn't come may no longer be true.
            if self.finder.take().is_some() { self.finder.cancel() }
            (self.readings, self.since, self.slow) = (None, None, false);
            return self.slow != was;
        };
        let scripts = scripts(lyrics);
        if scripts.japanese && self.readings.is_none() {
            let source = self.source;
            self.finder.request_if_changed(&(), move |()| source());
            let Some(found) = self.finder.take() else {
                match self.patience.checked_sub(self.since.get_or_insert_with(Instant::now).elapsed()) {
                    Some(left) if !left.is_zero() => tx.wake_after(left),
                    _ => self.slow = true,
                }
                return self.slow != was;
            };
            // So the next song asks again.
            self.finder.cancel();
            self.readings = Some(found.map(Arc::new));
        }
        (self.since, self.slow) = (None, false);
        let (lyrics, readings) = (lyrics.clone(), self.readings.clone().filter(|_| scripts.japanese));
        let typed = self.typed(song).filter(|t| !t.is_empty()).map(str::to_owned);
        self.writer.request_if_changed(&(song.id.clone(), typed.is_some()), move |(song, heard)| {
            let (readings, trouble) = match readings { None => (None, None), Some(Ok(r)) => (Some(r), None), Some(Err(t)) => (None, Some(t)) };
            Written { song, lines: scripts.romanize(lyrics.lines.iter().map(|l| &*l.1), readings.as_deref(), typed.as_deref().map(Sung::new)), trouble, heard }
        });
        let written = self.writer.take();
        let news = written.is_some();
        if news { self.written = written }
        news || self.slow != was
    }

    fn of(&self, song: &Song) -> Option<&Written> { self.written.as_ref().filter(|w| w.song == song.id) }

    /// The lines of this song, or none while they are on their way.
    pub fn lines(&self, song: &Song) -> &[String] { self.of(song).map_or(&[], |w| &w.lines) }

    /// Why the Japanese ones are missing.
    pub fn trouble(&self, song: &Song) -> Option<&Trouble> { self.of(song)?.trouble.as_ref() }

    /// Whether someone who heard this song says how it is read.
    pub fn heard(&self, song: &Song) -> bool { self.of(song).is_some_and(|w| w.heard && w.trouble.is_none()) }

    /// Forgets what was written, for lyrics that are new.
    pub fn forget(&mut self) {
        self.writer.cancel();
        self.written = None;
    }

    /// Forgets lines that miss something, so the next frame asks again.
    pub fn retry(&mut self) { if self.written.as_ref().is_some_and(|w| w.trouble.is_some()) { self.forget() } }
}

impl App {
    /// Keeps the Latin letters those of the lyrics in view. True when there is something new to see.
    pub fn follow_roman(&mut self, tx: &mut Tx) -> bool {
        let song = self.library.at.filter(|_| self.shows_lyrics() && self.library.roman).and_then(|at| self.library.queue.get(at));
        let wanted = song.and_then(|song| Some((song, self.words.of(song)?.as_ref().ok()?))).filter(|(_, l)| scripts(l).any());
        let news = self.roman.follow(wanted, tx);
        // The lines moved, so go to the one being sung again.
        if news { self.tick.1 = None }
        news
    }
}
