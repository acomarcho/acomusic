//! macOS: hands a song to Apple's player as a playlist (HLS) over a local web server.
//!
//! YouTube's files are cut into fragments of ten seconds. Given such a file, Apple's player visits every
//! fragment before the first sound, which takes longer than the song's first minute when it is long and
//! still arriving. It also counts the length twice. A playlist tells it where each fragment is and how
//! long it lasts, so it starts with the first one.

use crate::{index::{Fragment, Index}, sound::Reader};
use rune::ByteStream;
use std::{collections::HashMap, fmt::Write as _, io::{self, BufRead, BufReader, Write}, net::{Ipv4Addr, TcpListener, TcpStream}, sync::{Arc, Mutex, OnceLock, Weak, atomic::{AtomicU64, Ordering::Relaxed}}};

/// The songs that can be asked for, by the number in their link.
static SONGS: Mutex<Option<HashMap<u64, Weak<Reader>>>> = Mutex::new(None);
static NEXT: AtomicU64 = AtomicU64::new(1);
static PORT: OnceLock<Option<u16>> = OnceLock::new();

/// A link for Apple's player that works as long as `reader` lives. `None` if the file has no index.
pub fn link(reader: &Arc<Reader>) -> Option<String> {
    let port = (*PORT.get_or_init(|| serve().ok()))?;
    playlist(reader)?;
    let id = NEXT.fetch_add(1, Relaxed);
    let mut songs = SONGS.lock().unwrap();
    let songs = songs.get_or_insert_default();
    songs.retain(|_, song| song.strong_count() > 0);
    songs.insert(id, Arc::downgrade(reader));
    Some(format!("http://127.0.0.1:{port}/{id}.m3u8"))
}

/// Only this computer can reach it.
fn serve() -> io::Result<u16> {
    let server = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let port = server.local_addr()?.port();
    std::thread::spawn(move || for asked in server.incoming().flatten() {
        std::thread::spawn(move || while answer(&asked).unwrap_or(false) {});
    });
    Ok(port)
}

/// Answers one request. False when the player hung up.
fn answer(mut to: &TcpStream) -> io::Result<bool> {
    let (mut path, mut range) = (String::new(), None);
    for line in BufReader::new(to).lines() {
        let line = line?;
        if line.is_empty() { break }
        if path.is_empty() { path = line.split(' ').nth(1).unwrap_or("").to_owned() }
        else if let Some((name, value)) = line.split_once(": ") && name.eq_ignore_ascii_case("range") {
            range = value.strip_prefix("bytes=").and_then(|r| r.split_once('-')).and_then(|(a, b)| Some((a.parse::<u64>().ok()?, b.parse::<u64>().ok())));
        }
    }
    if path.is_empty() { return Ok(false) }
    let (id, kind) = path.trim_start_matches('/').split_once('.').unwrap_or_default();
    let song = SONGS.lock().unwrap().as_ref().and_then(|s| s.get(&id.parse().ok()?)?.upgrade());
    let Some(song) = song else {
        to.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n")?;
        return Ok(true);
    };
    if kind == "m3u8" {
        let list = playlist(&song).unwrap_or_default().replace("SONG", &format!("{id}.m4a"));
        write!(to, "HTTP/1.1 200 OK\r\nContent-Type: application/vnd.apple.mpegurl\r\nContent-Length: {}\r\n\r\n{list}", list.len())?;
        return Ok(true);
    }
    let len = song.len();
    let (from, to_) = range.unwrap_or((0, None));
    let end = to_.map_or(len, |b| b + 1).min(len);
    let mut at = from.min(end);
    write!(to, "HTTP/1.1 206 Partial Content\r\nContent-Type: audio/mp4\r\nContent-Length: {}\r\nContent-Range: bytes {at}-{}/{len}\r\n\r\n", end - at, end.saturating_sub(1))?;
    let mut buf = [0; 32 * 1024];
    while at < end {
        let room = buf.len().min((end - at) as usize);
        // Waits here when the song isn't that far yet, and fails once the player is gone.
        let got = song.read_at(at, &mut buf[..room])?;
        if got == 0 { return Ok(false) }
        to.write_all(&buf[..got])?;
        at += got as u64;
    }
    Ok(true)
}

/// The song's fragments as a playlist.
fn playlist(song: &Reader) -> Option<String> {
    let index = Index::read(song)?;
    let (mut parts, mut longest) = (String::new(), 0.0_f64);
    for Fragment { at, bytes, len, .. } in &index.fragments {
        let secs = f64::from(*len) / f64::from(index.scale);
        longest = longest.max(secs);
        writeln!(parts, "#EXTINF:{secs:.5},\n#EXT-X-BYTERANGE:{bytes}@{at}\nSONG").ok()?;
    }
    let (longest, head) = (longest.ceil(), index.head.len());
    Some(format!("#EXTM3U\n#EXT-X-VERSION:7\n#EXT-X-TARGETDURATION:{longest}\n#EXT-X-PLAYLIST-TYPE:VOD\n#EXT-X-MAP:URI=\"SONG\",BYTERANGE=\"{head}@0\"\n{parts}#EXT-X-ENDLIST\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{core::Piece, sound::Sound};
    use std::io::Read;

    fn get(link: &str, range: &str) -> String {
        let (host, path) = link.strip_prefix("http://").unwrap().split_once('/').unwrap();
        let mut to = TcpStream::connect(host).unwrap();
        write!(to, "GET /{path} HTTP/1.1\r\nHost: x\r\nRange: {range}\r\n\r\n").unwrap();
        to.shutdown(std::net::Shutdown::Write).unwrap();
        let mut got = vec![];
        to.read_to_end(&mut got).unwrap();
        String::from_utf8_lossy(&got).into_owned()
    }

    /// The first 1888 bytes of a real song of 16:28 and 15,999,375 bytes, up to its first fragment.
    #[test]
    fn a_song_that_just_began_to_arrive_has_its_whole_playlist() {
        let file = concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/song-head.m4a");
        let sound = Sound::open(&Piece { file: file.into(), have: 1888, bytes: 15_999_375 }).unwrap();
        let reader = Reader::new(sound);
        let link = link(&reader).unwrap();
        let list = get(&link, "");
        assert!(list.contains("BYTERANGE=\"668@0\"") && list.contains("#EXTINF:9.94830,\n#EXT-X-BYTERANGE:161856@1888\n1.m4a"), "{list}");
        let secs: f64 = list.lines().filter_map(|l| l.strip_prefix("#EXTINF:")?.trim_end_matches(',').parse::<f64>().ok()).sum();
        assert!((secs - 988.4016).abs() < 0.001, "{secs}");
        let (size, from) = list.lines().filter_map(|l| l.strip_prefix("#EXT-X-BYTERANGE:")?.split_once('@')).last().unwrap();
        assert_eq!(size.parse::<u64>().unwrap() + from.parse::<u64>().unwrap(), 15_999_375);
        let head = get(&link.replace("m3u8", "m4a"), "bytes=0-667");
        assert!(head.contains("Content-Length: 668") && head.contains("bytes 0-667/15999375") && head.contains("ftyp"));
        drop(reader);
        assert!(get(&link, "").starts_with("HTTP/1.1 404"));
    }
}
