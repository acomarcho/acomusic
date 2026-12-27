use crate::{music::{File, tests::tone}, sound::{Reader, Sound}};
use acomusic_stretch::Frame;

/// Every kind of file, as `scripts/make_sounds.sh` made them.
const FILES: [&str; 11] = ["1 cbr.mp3", "2 vbr.mp3", "10 bare.mp3", "Disc/aac.m4a", "Disc/adts.aac", "Disc/flac.flac", "Disc/vorbis.ogg", "Disc/opus.opus", "Disc/deep/16.wav", "Disc/deep/float.wav", "Disc/deep/24.aiff"];
/// These don't say how much silence their encoder put in front.
const LATE: [&str; 2] = ["10 bare.mp3", "Disc/adts.aac"];

fn path(name: &str) -> String { format!("{}/fixtures/folder/{name}", env!("CARGO_MANIFEST_DIR")) }

fn open(name: &str) -> Option<File> {
    let sound = Sound::local(std::fs::File::open(path(name)).unwrap(), name, None).unwrap();
    File::read(&Reader::new(sound))
}

fn part(music: &mut crate::music::Music, from: i64, len: usize) -> Vec<Frame> {
    let mut sound = vec![[0.0; 2]; len];
    for (i, part) in sound.chunks_mut(700).enumerate() { music.read(from + i as i64 * 700, part) }
    sound
}

#[test]
fn every_kind_of_file_plays_from_any_place() {
    for name in FILES.iter().chain(&["Disc/deep/little.aifc"]) {
        let file = open(name).unwrap_or_else(|| panic!("{name} can't be read"));
        let (rate, late) = (f64::from(file.rate()), LATE.contains(name));
        let secs = file.len() as f64 / rate;
        assert!((secs - 4.0).abs() < if late { 0.08 } else { 0.001 }, "{name} is {secs} s long");
        let mut music = file.music().unwrap();
        // Back and forth, and what comes from a jump is what comes without one.
        let whole = part(&mut music, 0, file.len() as usize);
        for second in [2, 0, 3, 1] {
            let (from, len) = (((f64::from(second) + 0.3) * rate) as usize, (0.5 * rate) as usize);
            let sound = part(&mut file.music().unwrap(), from as i64, len);
            let hz = tone(&sound, rate);
            assert!((hz - f64::from(300 + 60 * second)).abs() < 1.0, "{name}: second {second} is {hz}");
            let apart = sound.iter().zip(&whole[from..]).map(|(a, b)| (a[0] - b[0]).abs()).fold(0.0, f32::max);
            assert!(apart < 0.01, "{name}: a jump to second {second} is {apart} off");
            let loud = sound.iter().map(|f| f[1].abs()).fold(0.0, f32::max);
            assert!((0.4..0.9).contains(&loud), "{name} is {loud} loud");
            // The tone begins where it should.
            if second > 0 && !late {
                let at = f64::from(second) * rate;
                let up = |by: f64| whole[(at + by * rate) as usize][0];
                assert!(up(-0.0005) < 0.0 && up(0.0005) > 0.0, "{name}: second {second} is out of place");
            }
        }
        let mut around = [[1.0; 2]; 64];
        for at in [-64, file.len() as i64 + 100] {
            music.read(at, &mut around);
            assert_eq!(around, [[0.0; 2]; 64], "{name}");
        }
    }
}

#[test]
fn a_damaged_file_is_refused_or_plays_and_never_breaks_the_app() {
    assert!(open("Disc/broken.mp3").is_none());
    for name in FILES {
        let whole = std::fs::read(path(name)).unwrap();
        // Cut off, and with bytes that changed, always the same ones.
        for round in 0..12_usize {
            let mut data = whole[..whole.len() * (round + 1) / 12].to_vec();
            let mut place = round * 7919;
            for _ in 0..round * 3 {
                place = (place * 1_103_515_245 + 12_345) % (1 << 31);
                let at = place % data.len();
                data[at] ^= (place >> 16) as u8;
            }
            if let Some(track) = super::Track::read(data) {
                let file = File::Track(std::sync::Arc::new(track));
                let len = file.len() as i64;
                if let Some(mut music) = file.music() { for at in [0, len / 2, (len - 4000).max(0)] { part(&mut music, at, 4000); } }
            }
        }
    }
}

#[test]
fn a_file_whose_times_make_no_sense_is_refused() {
    // The length of a packet in an M4A, which is in `stts`.
    let mut m4a = std::fs::read(path("Disc/aac.m4a")).unwrap();
    let at = m4a.windows(4).position(|w| w == b"stts").unwrap() + 16;
    m4a[at..at + 4].fill(0xff);
    assert!(super::Track::read(m4a).is_none());
    // A WAV at a rate that nothing plays.
    let mut wav = std::fs::read(path("Disc/deep/16.wav")).unwrap();
    let at = wav.windows(4).position(|w| w == b"fmt ").unwrap() + 12;
    assert!(super::Track::read(wav.clone()).is_some());
    wav[at..at + 4].copy_from_slice(&384_000u32.to_le_bytes());
    assert!(super::Track::read(wav).is_none());
}

#[test]
fn a_file_with_a_high_rate_plays_at_another_pitch() {
    let rate = 192_000;
    let sound: Vec<u8> = (0..rate).flat_map(|i| {
        let x = ((f64::from(i) / f64::from(rate) * 440.0 * std::f64::consts::TAU).sin() * 16000.0) as i16;
        [x.to_le_bytes(), x.to_le_bytes()].concat()
    }).collect();
    let plain = super::Plain { aiff: false, channels: 2, frame: 4, format: [&[1, 0, 2, 0][..], &(rate as u32).to_le_bytes(), &(rate as u32 * 4).to_le_bytes(), &[4, 0, 16, 0]].concat() };
    let file = File::Track(std::sync::Arc::new(super::Track::read(plain.file(&sound, rate as usize).unwrap()).unwrap()));
    let (mut music, mut stretch) = (file.music().unwrap(), acomusic_stretch::Stretch::new(file.rate() as f32));
    let (mut out, mut at) = (vec![], 0.0);
    stretch.seek(0.0);
    while at < f64::from(rate) { at = stretch.next(acomusic_stretch::Tune { pitch: 1.5, speed: 1.0 }, &mut |from, to| music.read(from, to), &mut out) }
    let hz = tone(&out[out.len() / 3..out.len() * 2 / 3], f64::from(rate));
    assert!((hz - 660.0).abs() < 2.0, "{hz}");
}
