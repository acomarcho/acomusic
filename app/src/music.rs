//! A song file as plain sound, for `tuned.rs`: any stretch of it, decoded when asked for.

use crate::{index::{Index, bytes, number}, sound::Reader, track::Track};
use acomusic_stretch::Frame;
use rune_audio::AacDecoder;
use std::{collections::VecDeque, sync::Arc};

/// Samples in a packet of AAC.
const PACKET: i64 = 1024;
/// Decoded sound that is kept behind the latest one asked for. The stretcher looks back 3072 samples, and four times that at
/// the highest rates.
const BEHIND: i64 = 16384;

/// A file whose sound we can decode, and where the music in it is.
#[derive(Clone)]
pub enum File {
    /// In fragments, as YouTube has them. The rest of it may still be on its way.
    YouTube(Arc<Reader>, Arc<Index>),
    /// Any other, which is all here.
    Track(Arc<Track>),
}

impl File {
    /// `None` if this isn't a kind of file we can decode.
    pub fn read(reader: &Arc<Reader>) -> Option<File> {
        let file = match reader.track() {
            Some(track) => File::Track(track),
            None => File::YouTube(reader.clone(), Arc::new(Index::read(reader)?)),
        };
        file.music()?;
        Some(file)
    }

    pub fn music(&self) -> Option<Music> {
        let packets: Box<dyn Packets> = match self {
            File::YouTube(reader, index) => Box::new(Fragments::new(reader.clone(), index.clone())?),
            File::Track(track) => Box::new(track.packets()),
        };
        Some(Music { packets, lead: self.lead(), len: self.len() as i64, sound: VecDeque::new(), from: 0, next: 0, end: 0, fresh: vec![] })
    }

    /// Samples in a second.
    pub fn rate(&self) -> u32 { match self { File::YouTube(_, index) => index.scale, File::Track(track) => track.rate } }
    /// Length of the music in samples.
    pub fn len(&self) -> u64 { match self { File::YouTube(_, index) => index.len(), File::Track(track) => track.len } }
    /// Samples before it, which an encoder needs.
    fn lead(&self) -> i64 { match self { File::YouTube(_, index) => index.lead.into(), File::Track(track) => track.lead } }
}

/// The pieces a file is made of. Samples are counted from the start of the file, with the lead.
pub trait Packets: Send {
    /// Whether the file has arrived up to this sample.
    fn has(&mut self, sample: i64) -> bool;
    /// The packet with this sample in it.
    fn at(&self, sample: i64) -> usize;
    /// The first sample of a packet. For the one after the last it is the end.
    fn start(&self, packet: usize) -> i64;
    /// How far before a place to begin, so that the decoder is right by then. One packet at least, in any case.
    fn run_up(&self) -> i64;
    fn reset(&mut self);
    /// Adds the sound of a packet, and tells how many channels it has. Nothing when it can't be read.
    fn decode(&mut self, packet: usize, to: &mut Vec<f32>) -> usize;
}

pub struct Music {
    packets: Box<dyn Packets>,
    lead: i64,
    len: i64,
    /// What is decoded, starting with sample `from` of the file and ending with `end`, where packet `next` begins.
    sound: VecDeque<Frame>,
    from: i64,
    next: usize,
    end: i64,
    fresh: Vec<f32>,
}

impl Music {
    /// Whether the file has arrived up to this sample of the music.
    pub fn has(&mut self, sample: i64) -> bool { self.packets.has(sample.clamp(0, (self.len - 1).max(0)) + self.lead) }

    /// Fills `to` with the music from sample `from` on. Silence outside of the song, and where it can't be read.
    pub fn read(&mut self, from: i64, to: &mut [Frame]) {
        let from = from + self.lead;
        let end = (from + to.len() as i64).min(self.len + self.lead);
        let first = from.max(self.lead);
        if first < end && (first < self.from || first > self.end) {
            let there = self.packets.at(first);
            // The one before is needed too, because each one overlaps the next.
            self.next = self.packets.at((first - self.packets.run_up()).max(0)).min(there.saturating_sub(1));
            self.packets.reset();
            while self.next < there { self.decode() }
            self.sound.clear();
            self.from = self.end;
        }
        while self.end < end { self.decode() }
        let old = (first - BEHIND - self.from).clamp(0, self.sound.len() as i64);
        self.sound.drain(..old as usize);
        self.from += old;
        for (i, to) in (from..).zip(to) {
            *to = if i < first.max(self.from) || i >= end { [0.0; 2] } else { self.sound.get((i - self.from) as usize).copied().unwrap_or_default() };
        }
    }

    /// Adds the next packet's sound.
    fn decode(&mut self) {
        self.fresh.clear();
        let channels = self.packets.decode(self.next, &mut self.fresh).max(1);
        self.next += 1;
        let start = self.packets.start(self.next - 1);
        self.end = self.packets.start(self.next);
        // A packet that can't be read leaves a gap, and what follows stays in its place.
        self.fresh.resize((self.end - start).max(0) as usize * channels, 0.0);
        self.sound.extend(self.fresh.chunks_exact(channels).map(|s| [s[0], s[usize::from(channels > 1)]]));
    }
}

/// The packets of a file from YouTube.
struct Fragments {
    reader: Arc<Reader>,
    index: Arc<Index>,
    decoder: AacDecoder,
    /// Place and size of each packet of one fragment.
    packets: Vec<(u64, usize)>,
    /// Which fragment that is.
    fragment: Option<usize>,
}

impl Fragments {
    fn new(reader: Arc<Reader>, index: Arc<Index>) -> Option<Fragments> {
        // Where the decoder's settings are: behind the kind of sound (AAC in MP4), tag 5, and their length.
        let settings = &index.head[index.head.windows(4).position(|w| w == b"esds")?..];
        let settings = settings.get(settings.windows(2).position(|w| w == [0x40, 0x15])? + 14..)?;
        let decoder = AacDecoder::from_asc(&settings[settings.iter().position(|b| *b < 0x80)? + 1..]).ok()?;
        // Everything here counts in samples.
        if decoder.sample_rate() != index.scale { return None }
        Some(Fragments { reader, index, decoder, packets: vec![], fragment: None })
    }

    fn fragment_of(&self, sample: i64) -> usize {
        self.index.fragments.partition_point(|f| f.from as i64 <= sample).saturating_sub(1)
    }

    /// Where packet number `n` of the song is. `None` when even that hasn't arrived.
    fn packet(&mut self, n: i64) -> Option<(u64, usize)> {
        let i = self.fragment_of(n * PACKET);
        if self.fragment != Some(i) {
            self.packets = packets(&self.reader, self.index.fragments.get(i)?.at)?;
            self.fragment = Some(i);
        }
        self.packets.get((n - self.index.fragments[i].from as i64 / PACKET) as usize).copied()
    }
}

impl Packets for Fragments {
    fn has(&mut self, sample: i64) -> bool {
        let Some(f) = self.index.fragments.get(self.fragment_of(sample)) else { return true };
        if self.reader.has(f.at + u64::from(f.bytes)) { return true }
        self.packet(sample / PACKET).is_some_and(|(at, size)| self.reader.has(at + size as u64))
    }

    fn at(&self, sample: i64) -> usize { (sample / PACKET) as usize }
    fn start(&self, packet: usize) -> i64 { packet as i64 * PACKET }
    fn run_up(&self) -> i64 { 0 }
    fn reset(&mut self) { self.decoder.reset() }

    fn decode(&mut self, packet: usize, to: &mut Vec<f32>) -> usize {
        if let Some(packet) = self.packet(packet as i64).and_then(|(at, size)| bytes(&self.reader, at, size)) {
            self.decoder.decode_frame(&packet, to).ok();
        }
        self.decoder.channels().into()
    }
}

/// The packets of the fragment at `at`, from the table (`trun`) in its header (`moof`).
fn packets(song: &Arc<Reader>, at: u64) -> Option<Vec<(u64, usize)>> {
    if !song.has(at + 8) { return None }
    let head = bytes(song, at, 8)?;
    let size = number(&head, 0)? as usize;
    if &head[4..] != b"moof" || !song.has(at + size as u64) { return None }
    let moof = bytes(song, at, size)?;
    let table = &moof[moof.windows(4).position(|w| w == b"trun")?..];
    let (flags, count) = (number(table, 4)?, number(table, 8)?);
    // Without a place for the music, or with one size for all packets, it isn't YouTube's.
    if flags & 0x201 != 0x201 { return None }
    let fields = |mask: u32| (flags & mask).count_ones() as usize * 4;
    let mut next = at + u64::from(number(table, 12)?);
    (0..count as usize).map(|i| {
        let size = number(table, 12 + fields(0x005) + i * fields(0xf00) + fields(0x100))?;
        let packet = (next, size as usize);
        next += u64::from(size);
        Some(packet)
    }).collect()
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::{core::Piece, sound::Sound};

    /// Nine seconds in the shape of YouTube's files: three fragments, and 1600 samples before the music. Second number k
    /// is a tone of 300 + 60 k Hz, which begins with a wave going up.
    pub fn stairs(have: impl Fn(u64) -> u64) -> (Arc<Sound>, Piece) {
        let file = concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/stairs.m4a");
        let bytes = std::fs::metadata(file).unwrap().len();
        let piece = Piece { file: file.into(), have: have(bytes), bytes };
        (Sound::open(&piece).unwrap(), piece)
    }

    /// Hz, from how often the sound turns from down to up.
    pub fn tone(sound: &[Frame], rate: f64) -> f64 {
        let ups: Vec<f64> = sound.windows(2).enumerate().filter(|(_, w)| w[0][0] < 0.0 && w[1][0] >= 0.0)
            .map(|(i, w)| i as f64 + f64::from(w[0][0] / (w[0][0] - w[1][0]))).collect();
        (ups.len() - 1) as f64 / (ups[ups.len() - 1] - ups[0]) * rate
    }

    #[test]
    fn any_part_of_a_song_can_be_read_in_any_order() {
        let reader = Reader::new(stairs(|all| all).0);
        let index = Index::read(&reader).unwrap();
        assert_eq!((index.fragments.len(), index.len() / 44100), (3, 9));
        let mut music = File::read(&reader).unwrap().music().unwrap();
        // Back and forth, across fragments, and in small steps.
        for second in [0, 1, 5, 4, 8, 3, 2] {
            let mut sound = vec![[0.0; 2]; 20_000];
            for (i, part) in sound.chunks_mut(700).enumerate() { music.read(second * 44100 + 12_000 + i as i64 * 700, part) }
            let hz = tone(&sound, 44100.0);
            assert!((hz - (300 + 60 * second) as f64).abs() < 0.3, "second {second} is {hz}");
        }
        let mut around = [[1.0; 2]; 64];
        for at in [-64, 9 * 44100 + 9000] {
            music.read(at, &mut around);
            assert!(around.iter().all(|f| *f == [0.0; 2]));
        }
    }

    #[test]
    fn a_song_has_no_holes_and_is_in_its_place_to_the_sample() {
        let reader = Reader::new(stairs(|all| all).0);
        let index = Index::read(&reader).unwrap();
        assert_eq!((index.lead, index.len()), (1600, 9 * 44100));
        let mut sound = vec![[0.0; 2]; 9 * 44100];
        File::read(&reader).unwrap().music().unwrap().read(0, &mut sound);
        // The lowest tone has a wave every 147 samples.
        let hole = sound.chunks(147).position(|wave| wave.iter().all(|f| f[0] < 0.2));
        assert_eq!(hole, None);
        for second in 1..9 {
            let at = second * 44100;
            assert!(sound[at - 6..at - 2].iter().all(|f| f[0] < 0.0) && sound[at + 2..at + 6].iter().all(|f| f[0] > 0.0), "{second}: {:?}", &sound[at - 6..at + 6]);
        }
    }

    #[test]
    fn knows_to_the_packet_what_is_here() {
        let reader = Reader::new(stairs(|all| all / 2).0);
        let file = File::read(&reader).unwrap();
        let mut music = file.music().unwrap();
        let end = (0..file.len() as i64).step_by(1024).find(|at| !music.has(*at)).unwrap();
        // Half the bytes are about half the music, in the middle of the second fragment.
        assert!((3 * 44100..6 * 44100).contains(&end), "{end}");
        let mut sound = vec![[0.0; 2]; 8000];
        music.read(end - 8000, &mut sound);
        assert!(sound.iter().any(|f| f[0].abs() > 0.3));
    }
}
