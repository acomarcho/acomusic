//! Where the music is in a song's file. YouTube cuts its files into fragments of ten seconds and lists them in an
//! index (`sidx`) near the start, so it is known as soon as the song begins to arrive.

use crate::sound::Reader;
use rune::ByteStream;

pub struct Index {
    /// What comes before the index: how to understand the fragments.
    pub head: Vec<u8>,
    /// Counts of one second in `Fragment::len`. For music that is the sample rate.
    pub scale: u32,
    pub fragments: Vec<Fragment>,
}

pub struct Fragment {
    /// Its place in the file.
    pub at: u64,
    pub bytes: u32,
    /// The music before it, and in it.
    pub from: u64,
    pub len: u32,
}

impl Index {
    /// `None` if the file has no index.
    pub fn read(song: &Reader) -> Option<Index> {
        let mut at = 0;
        let index = loop {
            let head = bytes(song, at, 8)?;
            let size = number(&head, 0)?;
            if &head[4..] == b"sidx" { break bytes(song, at, size as usize)? }
            // The index comes before the music.
            if size < 8 || &head[4..] == b"moof" { return None }
            at += u64::from(size);
        };
        let scale = number(&index, 16).filter(|s| *s > 0)?;
        // Two of the fields are longer in version 1.
        let rows = if index[8] == 0 { 32 } else { 40 };
        let count = number(&index, rows - 4)? & 0xffff;
        let mut next = at + index.len() as u64 + u64::from(number(&index, rows - 8)?);
        let mut from = 0;
        let fragments = (0..count as usize).map(|i| {
            let (bytes, len) = (number(&index, rows + i * 12)? & 0x7fff_ffff, number(&index, rows + i * 12 + 4)?);
            let new = Fragment { at: next, bytes, from, len };
            next += u64::from(bytes);
            from += u64::from(len);
            Some(new)
        }).collect::<Option<_>>()?;
        Some(Index { head: bytes(song, 0, at as usize)?, scale, fragments })
    }

    /// Length of the music.
    pub fn len(&self) -> u64 { self.fragments.last().map_or(0, |f| f.from + u64::from(f.len)) }
}

/// Exactly these bytes of the file.
pub fn bytes(song: &Reader, at: u64, len: usize) -> Option<Vec<u8>> {
    // A damaged file can claim any size.
    if at + len as u64 > song.len() { return None }
    let mut got = vec![0; len];
    song.read_at(at, &mut got).ok().filter(|n| *n == len).map(|_| got)
}

pub fn number(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}
