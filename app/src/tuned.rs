//! Plays a song at another pitch or speed. The system's players can't do that well, so here the song is decoded
//! (`music.rs`), changed (the `acomusic-stretch` crate) and sent to the speaker by us. At normal pitch and speed the
//! system's player does it all, and nothing in here runs. Except on Windows, where this plays every song.

use crate::{index::Index, music::Music, sound::Reader};
use acomusic_stretch::{Frame, Stretch, Tune};
use rune::PlayerState;
use std::{collections::VecDeque, sync::{Arc, Mutex, MutexGuard}, time::{Duration, Instant}};

/// As the song was made.
pub const NORMAL: Tune = Tune { pitch: 1.0, speed: 1.0 };
/// Seconds of a fade. Long enough not to click.
const FADE: f32 = 0.06;
/// The music fades out this many seconds before the end of what is here of the song.
const MARGIN: f64 = 0.3;
/// How much faster or slower it plays to get in step with another player, which nobody hears.
const LEAN: f64 = 0.03;
/// The speaker tells how far it is about this often. In between, a clock counts on.
const REPORT: Duration = Duration::from_millis(50);

type News = Arc<dyn Fn() + Send + Sync>;

/// Has the same methods as the system's player, and a few to trade places with it.
pub struct Tuned {
    reader: Arc<Reader>,
    index: Arc<Index>,
    news: News,
    /// The sound from the latest play until the next pause or jump.
    run: Option<Arc<Run>>,
    /// Where it is while nothing runs, in seconds.
    at: f64,
    tune: Tune,
    volume: f32,
}

impl Tuned {
    /// `None` if this isn't the kind of file YouTube has for songs.
    pub fn new(reader: &Arc<Reader>, news: News) -> Option<Tuned> {
        let index = Arc::new(Index::read(reader)?);
        Music::new(reader.clone(), index.clone())?;
        Some(Tuned { reader: reader.clone(), index, news, run: None, at: 0.0, tune: NORMAL, volume: 1.0 })
    }

    pub fn play(&mut self) {
        if self.run.is_some() { return }
        let Some(run) = self.run().map(Arc::new) else { return };
        self.run = Some(run.clone());
        #[cfg(target_os = "android")]
        crate::phone::speak(run);
        #[cfg(not(target_os = "android"))]
        std::thread::spawn(move || if speak(&run).is_none() { run.fail() });
    }

    fn run(&self) -> Option<Run> {
        let music = Music::new(self.reader.clone(), self.index.clone())?;
        let (rate, at) = (self.index.scale, self.at * f64::from(self.index.scale));
        let mut stretch = Stretch::new(rate as f32);
        stretch.seek(at);
        Some(Run {
            rate,
            news: self.news.clone(),
            talk: Mutex::new(Talk {
                tune: self.tune, volume: self.volume, stop: false, shift: 0.0,
                heard: 0, when: Instant::now(), marks: [Mark { frame: 0, at, speed: 0.0, volume: 0.0 }].into(),
                shifted: 0, waits: false, over: false, broke: false,
            }),
            work: Mutex::new(Work { music, stretch, at, len: self.index.len() as f64, volume: 0.0, ready: VecDeque::new(), fresh: vec![], made: 0, last: None }),
        })
    }

    /// The sound fades out by itself, so what comes next can already begin.
    pub fn pause(&mut self) {
        self.at = self.time();
        if let Some(run) = self.run.take() { run.talk().stop = true }
    }

    pub fn seek(&mut self, secs: f64) {
        let on = self.run.is_some();
        self.pause();
        self.at = secs;
        if on { self.play() }
    }

    /// What is heard right now.
    pub fn time(&self) -> f64 { self.run.as_ref().map_or(self.at, |r| r.talk().now(r.rate).0 / f64::from(r.rate)) }
    pub fn duration(&self) -> f64 { self.index.len() as f64 / f64::from(self.index.scale) }

    pub fn is_playing(&self) -> bool { self.run.as_ref().is_some_and(|r| { let t = r.talk(); !t.over && !t.broke }) }

    pub fn state(&self) -> PlayerState {
        let Some(run) = &self.run else { return PlayerState::Ready };
        let t = run.talk();
        if t.broke { PlayerState::Failed("no speaker".into()) }
        else if t.over { PlayerState::Ended }
        else if t.waits { PlayerState::Loading }
        else { PlayerState::Playing }
    }

    pub fn set_tune(&mut self, tune: Tune) {
        self.tune = tune;
        if let Some(run) = &self.run { run.talk().tune = tune }
    }

    /// Fades to 0 or 1.
    pub fn set_volume(&mut self, volume: f32) {
        self.volume = volume;
        if let Some(run) = &self.run { run.talk().volume = volume }
    }

    /// How loud it is right now.
    pub fn volume(&self) -> f32 { self.run.as_ref().map_or(0.0, |r| r.talk().now(r.rate).1) }

    /// Goes ahead by this many seconds, or back. At once while it is silent, else by playing a bit faster or slower.
    pub fn shift(&self, secs: f64) {
        if let Some(run) = &self.run { run.talk().shift = secs * f64::from(run.rate) }
    }

    /// Sound is coming out, and the latest shift is done.
    pub fn is_steady(&self) -> bool {
        self.run.as_ref().is_some_and(|r| { let t = r.talk(); t.shift == 0.0 && t.heard > t.shifted })
    }
}

impl Drop for Tuned {
    fn drop(&mut self) { self.pause() }
}

/// Sound on its way to the speaker, from one play to the next pause or jump.
pub struct Run {
    pub rate: u32,
    news: News,
    talk: Mutex<Talk>,
    work: Mutex<Work>,
}

/// What the app and the speaker's thread tell each other.
struct Talk {
    tune: Tune,
    volume: f32,
    stop: bool,
    /// Samples of music to get ahead by.
    shift: f64,
    /// Frames that left the speaker, and when that was.
    heard: u64,
    when: Instant,
    /// What was made, oldest first. The first one is being heard.
    marks: VecDeque<Mark>,
    /// The frame from which the latest shift is done.
    shifted: u64,
    /// The rest of the song isn't here yet.
    waits: bool,
    over: bool,
    broke: bool,
}

/// From this frame on it is sample `at` of the music, moving on at `speed`.
struct Mark { frame: u64, at: f64, speed: f64, volume: f32 }

impl Talk {
    /// Place in the music and loudness of what is heard now.
    fn now(&self, rate: u32) -> (f64, f32) {
        let since = if self.heard > 0 { self.when.elapsed().min(REPORT).as_secs_f64() } else { 0.0 };
        let heard = self.heard as f64 + since * f64::from(rate);
        let mark = self.marks.iter().rfind(|m| m.frame as f64 <= heard).unwrap_or(&self.marks[0]);
        (mark.at + (heard - mark.frame as f64).max(0.0) * mark.speed, mark.volume)
    }
}

/// What makes the sound.
struct Work {
    music: Music,
    stretch: Stretch,
    /// Where the next sound is from, and the length of the song, in samples.
    at: f64,
    len: f64,
    volume: f32,
    ready: VecDeque<Frame>,
    fresh: Vec<Frame>,
    /// Frames made so far, and how many there will be once that is known.
    made: u64,
    last: Option<u64>,
}

impl Run {
    fn talk(&self) -> MutexGuard<'_, Talk> { self.talk.lock().unwrap() }

    /// The next sound for the speaker, which has played `heard` frames of it so far. False once it has played all
    /// there is.
    pub fn fill(&self, to: &mut [Frame], heard: u64) -> bool {
        let mut work = self.work.lock().unwrap();
        while work.ready.len() < to.len() { work.make(&self.talk) }
        let new = work.ready.drain(..to.len());
        to.iter_mut().zip(new).for_each(|(to, new)| *to = new);
        let mut t = self.talk();
        (t.heard, t.when) = (heard, Instant::now());
        while t.marks.get(1).is_some_and(|m| m.frame <= heard) { t.marks.pop_front(); }
        let done = work.last.is_some_and(|last| heard >= last);
        t.over = done && !t.stop;
        let waits = work.waits();
        let news = t.over || std::mem::replace(&mut t.waits, waits) != waits;
        drop(t);
        if news { (self.news)() }
        !done
    }

    pub fn fail(&self) {
        self.talk().broke = true;
        (self.news)();
    }
}

impl Work {
    /// What is here of the song is used up.
    fn waits(&mut self) -> bool { !self.music.has((self.at + MARGIN * f64::from(self.stretch.rate())) as i64) && self.volume == 0.0 }

    /// Adds a bit of sound to `ready`.
    fn make(&mut self, talk: &Mutex<Talk>) {
        let rate = self.stretch.rate();
        let short = !self.music.has((self.at + MARGIN * f64::from(rate)) as i64);
        let mut t = talk.lock().unwrap();
        if self.at >= self.len || t.stop && self.volume == 0.0 { self.last.get_or_insert(self.made); }
        let mut mark = Mark { frame: self.made, at: self.at, speed: 0.0, volume: self.volume };
        self.fresh.clear();
        if self.last.is_some() || short && self.volume == 0.0 {
            self.fresh.resize(256, [0.0; 2]);
        } else {
            let (mut tune, mut lean) = (t.tune, 0.0);
            if t.shift != 0.0 {
                if t.volume == 0.0 && self.volume == 0.0 {
                    self.at += std::mem::take(&mut t.shift);
                    self.stretch.seek(self.at);
                    (mark.at, t.shifted) = (self.at, self.made);
                } else {
                    lean = LEAN.copysign(t.shift);
                    tune.speed += lean;
                }
            }
            let volume = if t.stop || short { 0.0 } else { t.volume };
            // The app may look at the time while this works.
            drop(t);
            let music = &mut self.music;
            self.at = self.stretch.next(tune, &mut |from, to| music.read(from, to), &mut self.fresh);
            for frame in &mut self.fresh {
                self.volume += (volume - self.volume).clamp(-1.0 / (FADE * rate), 1.0 / (FADE * rate));
                *frame = frame.map(|x| x * self.volume);
            }
            mark.speed = tune.speed;
            t = talk.lock().unwrap();
            if lean != 0.0 {
                t.shift -= self.fresh.len() as f64 * lean;
                if t.shift * lean <= 0.0 { (t.shift, t.shifted) = (0.0, self.made) }
            }
        }
        t.marks.push_back(mark);
        self.made += self.fresh.len() as u64;
        self.ready.extend(&self.fresh);
    }
}

/// Sends the sound to the speaker until it is over. `None` if the speaker fails.
#[cfg(not(target_os = "android"))]
fn speak(run: &Run) -> Option<()> {
    use rune::{AudioOutput, AudioOutputSpec, AudioPushError, SampleFormat};
    // A short queue, so changes are heard soon.
    let spec = AudioOutputSpec::new(SampleFormat::F32, run.rate, 2).buffer_duration(Duration::from_millis(100));
    let out = AudioOutput::open(spec).ok()?;
    if cfg!(feature = "drive") { out.set_volume(crate::player::drive_loud()) }
    out.play();
    let mut sound = [[0.0; 2]; 512];
    while run.fill(&mut sound, out.heard_frames()) {
        let mut rest = sound.as_flattened();
        while !rest.is_empty() {
            match out.push_f32(rest) {
                Ok(frames) => rest = &rest[frames * 2..],
                Err(AudioPushError::Full) => std::thread::sleep(Duration::from_millis(15)),
                Err(_) => return None,
            }
        }
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{core::Piece, music::tests::{stairs, tone}, sound::Sound};

    /// A speaker that hears everything 4410 frames after it was made, and keeps it.
    struct Speaker { run: Arc<Run>, sound: Vec<Frame>, over: bool }

    impl Speaker {
        fn new(p: &mut Tuned) -> Speaker {
            let run = Arc::new(p.run().unwrap());
            p.run = Some(run.clone());
            Speaker { run, sound: vec![], over: false }
        }

        fn heard(&self) -> usize { self.sound.len().saturating_sub(4410) }

        fn listen(&mut self, secs: f64) {
            let end = self.sound.len() + (secs * 44100.0) as usize;
            while self.sound.len() < end && !self.over {
                let mut new = [[0.0; 2]; 512];
                self.over = !self.run.fill(&mut new, self.heard() as u64);
                self.sound.extend(new);
            }
        }

        /// Hz between two moments, counted in heard seconds.
        fn tone(&self, from: f64, to: f64) -> f64 { tone(&self.sound[(from * 44100.0) as usize..(to * 44100.0) as usize], 44100.0) }

        /// The biggest step from one sample to the next. A click is a big one.
        fn step(&self) -> f32 { step(&self.sound) }
    }

    fn step(sound: &[Frame]) -> f32 { sound.windows(2).map(|w| (w[1][0] - w[0][0]).abs()).fold(0.0, f32::max) }
    fn player(sound: &Arc<Sound>) -> Tuned { Tuned::new(&Reader::new(sound.clone()), Arc::new(|| ())).unwrap() }
    fn tune(semitones: i32, speed: f64) -> Tune { Tune { pitch: 2f64.powf(f64::from(semitones) / 12.0), speed } }
    fn close(a: f64, b: f64, by: f64) { assert!((a - b).abs() < by, "{a} should be {b}") }

    /// The steepest tone of the fixture, a bit louder than it is, because two overlap for a moment.
    fn steepest(tune: Tune) -> f32 { 0.6 * std::f32::consts::TAU * 780.0 * tune.pitch as f32 / 44100.0 }

    #[test]
    fn pitch_speed_time_and_end_fit_together() {
        let (sound, _) = stairs(|all| all);
        for (semitones, speed) in [(7, 1.0), (0, 1.5), (-7, 0.5), (4, 2.0)] {
            let mut p = player(&sound);
            p.set_tune(tune(semitones, speed));
            let mut out = Speaker::new(&mut p);
            for second in 0..9 {
                // The middle of each second of the song, when it is heard.
                let at = (f64::from(second) + 0.5) / speed;
                out.listen(at + 0.12 / speed + 0.1 - out.sound.len() as f64 / 44100.0);
                close(out.tone(at - 0.12 / speed, at + 0.12 / speed), f64::from(300 + 60 * second) * tune(semitones, 1.0).pitch, 1.0);
                // Between two reports the clock runs on, by up to 50 ms.
                close(p.time(), out.heard() as f64 / 44100.0 * speed, 0.08 * speed);
            }
            assert_eq!(p.state(), PlayerState::Playing);
            out.listen(20.0);
            assert!(out.over && p.state() == PlayerState::Ended);
            // The fixture itself clicks where a tone begins, so only what is in between counts.
            for tone in out.sound[..(9.0 / speed * 44100.0) as usize].chunks((44100.0 / speed) as usize) {
                let step = step(&tone[tone.len() / 4..tone.len() * 3 / 4]);
                assert!(step < steepest(tune(semitones, 1.0)), "a click of {step} at {semitones} {speed}");
            }
            close(out.heard() as f64 / 44100.0, 9.0 / speed, 0.03 + 0.02 / speed);
        }
    }

    #[test]
    fn changes_are_heard_soon_and_dont_click_or_lose_the_place() {
        let (sound, _) = stairs(|all| all);
        let mut p = player(&sound);
        let mut out = Speaker::new(&mut p);
        out.listen(1.4);
        p.set_tune(tune(5, 1.0));
        out.listen(0.5);
        // 100 ms are on their way to the speaker and a long frame is half in use.
        close(out.tone(1.55, 1.8), 360.0 * tune(5, 1.0).pitch, 1.0);
        let mut place = out.sound.len() as f64;
        for i in 0..30 {
            let speed = 1.0 + f64::from(i % 15 - 7) / 14.0;
            p.set_tune(tune(i % 15 - 7, speed));
            let before = out.sound.len();
            out.listen(0.05);
            place += (out.sound.len() - before) as f64 * speed;
        }
        close(p.time(), place / 44100.0 - 0.1 * 1.5, 0.05 * 1.5 + 0.02);
        assert!(out.step() < steepest(tune(7, 1.0)), "a click of {}", out.step());
    }

    #[test]
    fn a_song_that_is_still_coming_waits_and_goes_on_where_it_was() {
        let (sound, piece) = stairs(|all| all / 2);
        let mut p = player(&sound);
        p.set_tune(tune(-3, 2.0));
        let mut out = Speaker::new(&mut p);
        out.listen(6.0);
        assert_eq!(p.state(), PlayerState::Loading);
        let stopped = p.time();
        assert!((3.0..6.0).contains(&stopped) && !out.over, "{stopped}");
        let silent = out.sound.len();
        assert!(out.sound[silent - 44100..].iter().all(|f| *f == [0.0; 2]));
        assert!(sound.grow(&Piece { have: piece.bytes, ..piece }));
        out.listen(0.2);
        assert_eq!(p.state(), PlayerState::Playing);
        close(p.time(), stopped + 0.2, 0.06);
        out.listen(20.0);
        close((out.heard() - silent) as f64 / 44100.0, (9.0 - stopped) / 2.0, 0.1);
        out.sound.truncate(out.heard() - 8820);
        assert!(out.step() < steepest(NORMAL), "a click of {}", out.step());
    }

    #[test]
    fn a_pause_fades_out_and_play_goes_on_from_there() {
        let (sound, _) = stairs(|all| all);
        let mut p = player(&sound);
        p.seek(3.2);
        let mut out = Speaker::new(&mut p);
        out.listen(0.6);
        close(p.time(), 3.7, 0.03);
        p.pause();
        let at = p.time();
        assert!(p.state() == PlayerState::Ready && !p.is_playing());
        out.listen(1.0);
        assert!(out.over && out.sound.len() < 44100 && out.step() < steepest(NORMAL));
        let mut out = Speaker::new(&mut p);
        out.listen(0.3);
        close(p.time(), at + 0.2, 0.03);
        close(out.tone(0.1, 0.25), 480.0, 2.0);
    }

    #[test]
    fn gets_in_step_with_another_player() {
        let (sound, _) = stairs(|all| all);
        let mut p = player(&sound);
        p.set_volume(0.0);
        p.seek(1.0);
        let mut out = Speaker::new(&mut p);
        assert!(!p.is_steady());
        out.listen(0.3);
        assert!(p.is_steady());
        // Nobody hears it yet, so it jumps.
        p.shift(0.5);
        assert!(!p.is_steady());
        out.listen(0.15);
        assert!(p.is_steady());
        close(p.time(), 1.0 + 0.5 + out.heard() as f64 / 44100.0, 0.02);
        p.set_volume(1.0);
        out.listen(0.3);
        assert_eq!(p.volume(), 1.0);
        // Now it only leans, and nothing is to be heard of that.
        let (at, frames) = (p.time(), out.heard());
        p.shift(-0.02);
        out.listen(0.5);
        assert!(!p.is_steady());
        out.listen(0.5);
        assert!(p.is_steady());
        close(p.time(), at + (out.heard() - frames) as f64 / 44100.0 - 0.02, 0.005);
        assert!(out.step() < steepest(NORMAL), "a click of {}", out.step());
    }

    #[test]
    fn other_files_are_refused() {
        let file = concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/songs.json");
        let sound = Sound::open(&Piece { file: file.into(), have: 1000, bytes: 1000 }).unwrap();
        assert!(Tuned::new(&Reader::new(sound), Arc::new(|| ())).is_none());
    }
}
