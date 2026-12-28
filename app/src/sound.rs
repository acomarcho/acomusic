//! A song file that grows while the player reads it. The Blood core adds a piece per call, so the
//! player only ever sees a local file, and a slow or lost network is a wait and never an error.

use crate::{core::Piece, track::Track};
use rune::{ByteStream, MediaSource, MediaStream, ReadCancel};
use std::{fs::File, io::{self, Read, Seek, SeekFrom}, path::{Path, PathBuf}, sync::{Arc, Condvar, Mutex, MutexGuard, atomic::{AtomicBool, Ordering::Relaxed}}};

pub struct Sound {
    /// Shared by all that read it, so each read first goes to its own place.
    file: Mutex<File>,
    bytes: u64,
    have: Mutex<u64>,
    grew: Condvar,
    local: Option<Local>,
}

/// What only a file of the user's own has.
struct Local {
    /// Taken apart, if we can decode it.
    track: Option<Arc<Track>>,
    mime: &'static str,
    ext: String,
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    path: Option<PathBuf>,
}

/// No more than this is read into memory at once. The system's player takes what is bigger.
const TRACK_MAX: u64 = 200 << 20;

impl Sound {
    pub fn open(piece: &Piece) -> io::Result<Arc<Sound>> {
        Ok(Arc::new(Sound {
            // Keeps working when the finished file gets its final name.
            file: Mutex::new(File::open(&piece.file)?),
            bytes: piece.bytes,
            have: Mutex::new(piece.have),
            grew: Condvar::new(),
            local: None,
        }))
    }

    /// One of the user's own files, which is called `name`. `path` is where other programs find it, if they can.
    pub fn local(mut file: File, name: &str, path: Option<PathBuf>) -> io::Result<Arc<Sound>> {
        let bytes = file.metadata()?.len();
        let ext = kind(name);
        let mut data = vec![];
        if bytes <= TRACK_MAX { (&mut file).take(TRACK_MAX).read_to_end(&mut data)?; }
        // Some of Android's apps don't say how much there is.
        let bytes = bytes.max(data.len() as u64);
        let mime = crate::local::KINDS.iter().find(|(known, _)| *known == ext).map_or("audio/mpeg", |(_, mime)| mime);
        let local = Local { track: Track::read(data).map(Arc::new), mime, ext, path };
        Ok(Arc::new(Sound { file: Mutex::new(file), bytes, have: Mutex::new(bytes), grew: Condvar::new(), local: Some(local) }))
    }

    pub fn is_local(&self) -> bool { self.local.is_some() }

    fn have(&self) -> MutexGuard<'_, u64> { self.have.lock().unwrap() }

    /// False when the core had to start over because YouTube now has another file for this song.
    pub fn grow(&self, piece: &Piece) -> bool {
        let mut have = self.have();
        if piece.bytes != self.bytes || piece.have < *have { return false }
        *have = piece.have;
        self.grew.notify_all();
        true
    }

    /// How much of the song is here, from 0 to 1.
    pub fn part(&self) -> f64 { *self.have() as f64 / self.bytes.max(1) as f64 }
}

/// The ending of a file's name, in small letters.
pub fn kind(name: &str) -> String { Path::new(name).extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase() }

/// One player's view of the sound. Closing it lets a player go that is still waiting for bytes.
pub struct Reader {
    sound: Arc<Sound>,
    closed: AtomicBool,
}

impl Reader {
    pub fn new(sound: Arc<Sound>) -> Arc<Reader> {
        Arc::new(Reader { sound, closed: AtomicBool::new(false) })
    }

    pub fn source(self: &Arc<Reader>) -> MediaSource {
        MediaSource::Stream(MediaStream::new(self.clone()))
    }

    /// Whether the first `bytes` of the file are here, so reading them doesn't wait.
    pub fn has(&self, bytes: u64) -> bool { *self.sound.have() >= bytes }

    /// Taken apart, for one of the user's own files.
    pub fn track(&self) -> Option<Arc<Track>> { self.sound.local.as_ref()?.track.clone() }

    /// Where other programs find the file, for one of the user's own.
    #[cfg(target_os = "macos")]
    pub fn path(&self) -> Option<&Path> { self.sound.local.as_ref()?.path.as_deref() }

    pub fn close(&self) {
        // Under the lock, so a reader can't miss it between its look at the flag and its wait.
        let _have = self.sound.have();
        self.closed.store(true, Relaxed);
        self.sound.grew.notify_all();
    }
}

impl ByteStream for Reader {
    fn len(&self) -> u64 { self.sound.bytes }
    fn mime(&self) -> &str { self.sound.local.as_ref().map_or("audio/mp4", |l| l.mime) }
    fn ext(&self) -> &str { self.sound.local.as_ref().map_or("m4a", |l| &l.ext) }

    fn read_at(&self, offset: u64, dst: &mut [u8]) -> io::Result<usize> { self.read_at_cancellable(offset, dst, &ReadCancel::new()) }

    /// A jump cancels a read that still waits for bytes.
    fn read_at_cancellable(&self, offset: u64, dst: &mut [u8], cancel: &ReadCancel) -> io::Result<usize> {
        if offset >= self.sound.bytes || dst.is_empty() { return Ok(0) }
        let sound = self.sound.clone();
        // Under the lock, for the same reason as in `close`.
        let _wakes = cancel.on_cancel(move || { let _have = sound.have(); sound.grew.notify_all() });
        let stopped = || self.closed.load(Relaxed) || cancel.is_cancelled();
        let have = *self.sound.grew.wait_while(self.sound.have(), |have| *have <= offset && !stopped()).unwrap();
        if stopped() { return Err(io::ErrorKind::Interrupted.into()) }
        let room = dst.len().min((have - offset) as usize);
        let mut file = self.sound.file.lock().unwrap();
        file.seek(SeekFrom::Start(offset))?;
        file.read(&mut dst[..room])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{thread, time::Duration};

    fn piece(name: &str, have: u64) -> Piece {
        let file = std::env::temp_dir().join(format!("acomusic-{name}-{}", std::process::id()));
        std::fs::write(&file, [7; 100]).unwrap();
        Piece { file, have, bytes: 100 }
    }

    #[test]
    fn reads_wait_for_bytes_and_go_on() {
        let first = piece("wait", 10);
        let sound = Sound::open(&first).unwrap();
        let reader = Reader::new(sound.clone());
        let mut buf = [0; 64];
        assert_eq!(reader.read_at(4, &mut buf).unwrap(), 6);
        let late = thread::spawn(move || reader.read_at(10, &mut [0; 64]).unwrap());
        thread::sleep(Duration::from_millis(50));
        assert!(!late.is_finished());
        assert!(sound.grow(&Piece { have: 100, ..first.clone() }));
        assert_eq!(late.join().unwrap(), 64);
        assert!(!sound.grow(&first), "a file that got shorter is another file");
        std::fs::remove_file(first.file).unwrap();
    }

    #[test]
    fn closing_frees_a_waiting_player() {
        let first = piece("close", 10);
        let reader = Reader::new(Sound::open(&first).unwrap());
        let waiting = { let reader = reader.clone(); thread::spawn(move || reader.read_at(50, &mut [0; 8])) };
        thread::sleep(Duration::from_millis(50));
        reader.close();
        assert!(waiting.join().unwrap().is_err());
        std::fs::remove_file(first.file).unwrap();
    }

    #[test]
    fn a_jump_frees_the_read_that_waits_and_only_that_one() {
        let first = piece("jump", 10);
        let reader = Reader::new(Sound::open(&first).unwrap());
        let cancel = ReadCancel::new();
        let waiting = { let (reader, cancel) = (reader.clone(), cancel.clone()); thread::spawn(move || reader.read_at_cancellable(50, &mut [0; 8], &cancel)) };
        thread::sleep(Duration::from_millis(50));
        assert!(!waiting.is_finished());
        cancel.cancel();
        assert_eq!(waiting.join().unwrap().unwrap_err().kind(), io::ErrorKind::Interrupted);
        assert_eq!(reader.read_at(4, &mut [0; 64]).unwrap(), 6);
        std::fs::remove_file(first.file).unwrap();
    }
}
