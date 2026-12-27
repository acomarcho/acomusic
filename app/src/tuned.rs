//! Plays a song at another pitch or speed. The system's players can't do that well, so here the song is decoded
//! (`music.rs`), changed (the `acomusic-stretch` crate) and sent to the speaker by us. At normal pitch and speed the
//! system's player does it all, and nothing in here runs, unless that one can't (`Habits::reads_youtube`).

use crate::{ab::{Loop, SHORT}, music::{File, Music}, platform::{News, Player, System}, seam::Seam, sound::Reader};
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

/// A player like the system's, that can also trade places with it.
pub struct Tuned {
    system: System,
    file: File,
    news: News,
    /// The sound from the latest play until the next pause or jump.
    run: Option<Arc<Run>>,
    /// Where it is while nothing runs, in seconds.
    at: f64,
    tune: Tune,
    volume: f32,
    gain: f32,
    looped: Option<Loop>,
}

impl Tuned {
    /// `None` if this isn't a kind of file we can decode.
    pub fn new(system: System, reader: &Arc<Reader>, news: News) -> Option<Tuned> {
        Some(Tuned { system, file: File::read(reader)?, news, run: None, at: 0.0, tune: NORMAL, volume: 1.0, gain: 1.0, looped: None })
    }

    fn run(&self) -> Option<Run> {
        let music = self.file.music()?;
        let rate = self.file.rate();
        let at = self.at * f64::from(rate);
        let mut stretch = Stretch::new(rate as f32);
        stretch.seek(at);
        Some(Run {
            rate,
            news: self.news.clone(),
            talk: Mutex::new(Talk {
                tune: self.tune, volume: self.volume, gain: self.gain, looped: self.looped, stop: false, shift: 0.0,
                heard: 0, when: Instant::now(), marks: [Mark { frame: 0, at, speed: 0.0, volume: 0.0 }].into(),
                shifted: 0, waits: false, turned: false, over: false, broke: false,
            }),
            work: Mutex::new(Work { music, stretch, at, len: self.file.len() as f64, volume: 0.0, gain: self.gain, looped: None, seam: None, ready: VecDeque::new(), fresh: vec![], made: 0, last: None }),
        })
    }

    pub fn set_tune(&mut self, tune: Tune) {
        self.tune = tune;
        if let Some(run) = &self.run { run.talk().tune = tune }
    }

    /// The user's volume. It lies on top of the fades and knows nothing of them.
    pub fn set_gain(&mut self, gain: f32) {
        self.gain = gain;
        if let Some(run) = &self.run { run.talk().gain = gain }
    }

    /// Repeats this part of the song. When the music is outside of it, it goes to its start.
    pub fn set_loop(&mut self, looped: Option<Loop>) {
        self.looped = looped;
        if let Some(run) = &self.run { run.talk().looped = looped }
    }

    /// How far a fade is right now, whatever the user's volume.
    pub fn volume(&self) -> f32 { self.run.as_ref().map_or(0.0, |r| r.talk().now(r.rate).1) }

    /// Goes ahead by this many seconds, or back. At once while it is silent, else by playing a bit faster or slower.
    pub fn shift(&self, secs: f64) {
        if let Some(run) = &self.run { run.talk().shift = secs * f64::from(run.rate) }
    }

    /// True once after the music went to the start of the loop.
    pub fn turned(&self) -> bool { self.run.as_ref().is_some_and(|r| std::mem::take(&mut r.talk().turned)) }

    /// Sound is coming out, and the latest shift is done.
    pub fn is_steady(&self) -> bool {
        self.run.as_ref().is_some_and(|r| { let t = r.talk(); t.shift == 0.0 && t.heard > t.shifted })
    }
}

impl Player for Tuned {
    fn play(&mut self) {
        if self.run.is_some() { return }
        let Some(run) = self.run().map(Arc::new) else { return };
        self.run = Some(run.clone());
        self.system.speak(run);
    }

    /// The sound fades out by itself, so what comes next can already begin.
    fn pause(&mut self) {
        self.at = self.time();
        if let Some(run) = self.run.take() { run.talk().stop = true }
    }

    fn seek(&mut self, secs: f64) {
        let on = self.run.is_some();
        self.pause();
        self.at = secs;
        if on { self.play() }
    }

    /// Fades to 0 or 1.
    fn set_volume(&mut self, volume: f32) {
        self.volume = volume;
        if let Some(run) = &self.run { run.talk().volume = volume }
    }

    /// What is heard right now.
    fn time(&self) -> f64 { self.run.as_ref().map_or(self.at, |r| r.talk().now(r.rate).0 / f64::from(r.rate)) }
    fn duration(&self) -> Option<f64> { Some(self.file.len() as f64 / f64::from(self.file.rate())) }
    fn is_playing(&self) -> bool { self.run.as_ref().is_some_and(|r| { let t = r.talk(); !t.over && !t.broke }) }

    fn state(&self) -> PlayerState {
        let Some(run) = &self.run else { return PlayerState::Ready };
        let t = run.talk();
        if t.broke { PlayerState::Failed("no speaker".into()) }
        else if t.over { PlayerState::Ended }
        else if t.waits { PlayerState::Loading }
        else { PlayerState::Playing }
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
    gain: f32,
    looped: Option<Loop>,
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
    /// The loop went around, and nobody asked yet.
    turned: bool,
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
    gain: f32,
    /// The loop as last seen, and where the music goes back next. From there until all of the end is used up, `at` counts on.
    looped: Option<Loop>,
    seam: Option<Seam>,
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
        let mut gain = work.gain;
        let new = work.ready.drain(..to.len());
        let (goal, step) = (self.talk().gain, 1.0 / (FADE * self.rate as f32));
        for (to, new) in to.iter_mut().zip(new) {
            gain += (goal - gain).clamp(-step, step);
            *to = new.map(|x| x * gain);
        }
        work.gain = gain;
        let mut t = self.talk();
        (t.heard, t.when) = (heard, Instant::now());
        let mut turned = false;
        while t.marks.get(1).is_some_and(|m| m.frame <= heard) {
            let Some(old) = t.marks.pop_front() else { break };
            // Only a loop makes the music go on somewhere else. A place that changes by less than this is a rounding.
            let next = old.at + (t.marks[0].frame - old.frame) as f64 * old.speed;
            turned |= (t.marks[0].at - next).abs() > 0.1 * f64::from(self.rate);
        }
        t.turned |= turned;
        let done = work.last.is_some_and(|last| heard >= last);
        t.over = done && !t.stop;
        let waits = work.volume == 0.0 && work.short();
        let news = t.over || turned || std::mem::replace(&mut t.waits, waits) != waits;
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
    /// What is here of the song is nearly used up, or the music is about to go to a place that isn't here.
    fn short(&mut self) -> bool {
        let margin = MARGIN * f64::from(self.stretch.rate());
        let next = self.at + margin;
        let Some(seam) = self.seam.as_ref().filter(|s| next >= s.to as f64) else { return !self.music.has(next as i64) };
        !self.music.has(seam.to - 1) || !self.music.has(seam.from + margin as i64)
    }

    /// Where the music goes back from now on. A loop that was just changed is entered as soon as possible, but someone who
    /// jumped past its end wants to hear what is there.
    fn aim(&mut self, looped: Loop, changed: bool) -> Seam {
        let rate = f64::from(self.stretch.rate());
        let to = looped.end(self.len / rate) * rate;
        let from = (looped.from * rate).min(self.len - SHORT * rate).max(0.0);
        // The sound has to fade out first when its start isn't here yet.
        let soon = if self.music.has((from + MARGIN * rate) as i64) { self.soon() } else { self.at + MARGIN * rate };
        let inside = self.at < to && (self.at >= from || !changed);
        Seam::new(from, if inside { to.max(soon) } else if changed { soon } else { self.len }, self.stretch.longest())
    }

    /// The first place where the music can still go back.
    fn soon(&self) -> f64 { self.stretch.front() + Seam::mix(self.stretch.longest()) as f64 }

    /// Follows a change of the loop, unless the music is on its way back right now.
    fn follow(&mut self, looped: Option<Loop>) {
        if looped == self.looped || self.seam.as_ref().is_some_and(|s| self.soon() > s.to as f64) { return }
        self.looped = looped;
        self.seam = looped.map(|l| self.aim(l, self.made > 0));
    }

    /// Adds a bit of sound to `ready`.
    fn make(&mut self, talk: &Mutex<Talk>) {
        let rate = self.stretch.rate();
        let looped = talk.lock().unwrap().looped;
        self.follow(looped);
        let mut short = self.short();
        if short && self.volume == 0.0 && let Some(from) = self.seam.as_ref().filter(|s| self.at + MARGIN * f64::from(rate) >= s.to as f64).map(|s| s.from as f64) {
            // What comes next isn't here yet, so the wait is over there.
            self.at = from;
            self.stretch.seek(from);
            self.seam = self.looped.map(|l| self.aim(l, false));
            short = self.short();
        }
        // While the end of a loop runs into its start, the place is counted from the start already.
        let over = self.seam.as_ref().filter(|s| self.at >= s.to as f64).map_or(0.0, Seam::back);
        let mut t = talk.lock().unwrap();
        if self.seam.is_none() && self.at >= self.len || t.stop && self.volume == 0.0 { self.last.get_or_insert(self.made); }
        let mut mark = Mark { frame: self.made, at: self.at - over, speed: 0.0, volume: self.volume };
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
            let (music, seam) = (&mut self.music, &mut self.seam);
            self.at = self.stretch.next(tune, &mut |from, to| match seam { Some(seam) => seam.read(music, from, to), None => music.read(from, to) }, &mut self.fresh);
            if let Some(back) = self.seam.as_ref().filter(|s| self.stretch.back() >= s.to as f64).map(Seam::back) {
                self.stretch.renumber(-back);
                self.at -= back;
                // The first way in may have been another one than the loop's own end.
                let next = self.looped.map(|l| self.aim(l, false));
                if next.as_ref().map(|s| s.to) != self.seam.as_ref().map(|s| s.to) { self.seam = next }
            }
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
pub fn speak(run: &Run) -> Option<()> {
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
    fn player(sound: &Arc<Sound>) -> Tuned { Tuned::new(System::default(), &Reader::new(sound.clone()), Arc::new(|| ())).unwrap() }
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

    fn part(from: f64, to: f64) -> Option<Loop> { Some(Loop { from, to: Some(to) }) }

    /// The place of a loop from `from` to `to` after `heard` seconds of music since it began at `from`.
    fn around(from: f64, to: f64, heard: f64) -> f64 { from + heard % (to - from) }

    #[test]
    fn a_loop_goes_around_without_a_gap_at_any_pitch_and_speed() {
        let (sound, _) = stairs(|all| all);
        for (semitones, speed) in [(0, 1.0), (7, 1.0), (0, 0.5), (-4, 2.0), (3, 1.5)] {
            let mut p = player(&sound);
            p.set_tune(tune(semitones, speed));
            // From the middle of one tone to the middle of the next but one: 420 Hz, 480 Hz, 540 Hz.
            p.set_loop(part(2.5, 4.5));
            p.seek(2.5);
            let mut out = Speaker::new(&mut p);
            let mut clicks = 0.0f32;
            for around_now in 0..6 {
                for (at, hz) in [(0.25, 420.0), (1.0, 480.0), (1.75, 540.0)] {
                    let at = (f64::from(around_now) * 2.0 + at) / speed;
                    out.listen(at + 0.2 / speed + 0.1 - out.sound.len() as f64 / 44100.0);
                    close(out.tone(at - 0.12 / speed, at + 0.12 / speed), hz * tune(semitones, 1.0).pitch, 1.5);
                    close(p.time(), around(2.5, 4.5, out.heard() as f64 / 44100.0 * speed), 0.08 * speed);
                    // Told once each time around, for the time line of the system.
                    assert_eq!((p.turned(), p.turned()), (around_now > 0 && hz == 420.0, false), "time {around_now} around at {hz} Hz, {semitones} {speed}");
                }
                assert_eq!(p.state(), PlayerState::Playing);
                if around_now == 0 { continue }
                // No hole and no click where the end meets the start.
                let turn = (f64::from(around_now) * 2.0 / speed * 44100.0) as usize;
                let seam = &out.sound[turn - 2000..turn + 2000];
                assert!(seam.chunks(400).all(|w| w.iter().any(|f| f[0].abs() > 0.1)), "a hole at {semitones} {speed}");
                clicks = clicks.max(step(seam));
            }
            assert!(clicks < steepest(tune(semitones, 1.0)) * 1.3, "a click of {clicks} at {semitones} {speed}");
        }
    }

    /// Tones of a second each, as in the fixtures, at a rate only studios use.
    fn studio() -> std::fs::File {
        use std::io::{Seek, Write};
        let rate = 192_000u32;
        let sound: Vec<u8> = (0..rate * 4).flat_map(|i| {
            let hz = f64::from(300 + 60 * (i / rate));
            (((f64::from(i) / f64::from(rate) * hz * std::f64::consts::TAU).sin() * 16000.0) as i16).to_le_bytes()
        }).collect();
        let path = std::env::temp_dir().join(format!("acomusic-studio-{}.wav", std::process::id()));
        let mut file = std::fs::File::options().read(true).write(true).create(true).truncate(true).open(&path).unwrap();
        // It lives on until it is closed.
        std::fs::remove_file(path).ok();
        file.write_all(&[b"RIFF", &(sound.len() as u32 + 36).to_le_bytes()[..], b"WAVEfmt ", &16u32.to_le_bytes(), &[1, 0, 1, 0], &rate.to_le_bytes(), &(rate * 2).to_le_bytes(), &[2, 0, 16, 0], b"data", &(sound.len() as u32).to_le_bytes(), &sound].concat()).unwrap();
        file.rewind().unwrap();
        file
    }

    #[test]
    fn a_loop_and_the_volume_work_in_every_kind_of_file() {
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/folder");
        let mut files: Vec<_> = ["1 cbr.mp3", "2 vbr.mp3", "10 bare.mp3", "Disc/aac.m4a", "Disc/adts.aac", "Disc/flac.flac", "Disc/vorbis.ogg", "Disc/opus.opus", "Disc/deep/16.wav", "Disc/deep/float.wav", "Disc/deep/24.aiff"]
            .into_iter().map(|name| (name, std::fs::File::open(format!("{folder}/{name}")).unwrap())).collect();
        files.push(("192 kHz.wav", studio()));
        for (name, file) in files {
            let mut p = player(&Sound::local(file, name, None).unwrap());
            let rate = f64::from(p.file.rate());
            p.set_gain(0.25);
            p.set_loop(part(1.5, 2.5));
            p.seek(1.5);
            let run = p.run().unwrap();
            let mut sound: Vec<Frame> = vec![];
            while sound.len() < (5.0 * rate) as usize {
                let mut new = [[0.0; 2]; 512];
                assert!(run.fill(&mut new, sound.len() as u64), "{name} ended");
                sound.extend(new);
            }
            for round in 0..4 {
                for (at, hz) in [(0.25, 360.0), (0.75, 420.0)] {
                    let at = f64::from(round) + at;
                    let sound = &sound[((at - 0.1) * rate) as usize..((at + 0.1) * rate) as usize];
                    close(tone(sound, rate), hz, 2.0);
                    let loud = sound.iter().fold(0.0f32, |a, f| a.max(f[0].abs()));
                    assert!((0.1..0.2).contains(&loud), "{name} is {loud} loud");
                }
                // No hole where it goes back.
                let turn = (f64::from(round + 1) * rate) as usize;
                let near = (0.05 * rate) as usize;
                assert!(sound[turn - near..turn + near].chunks(near / 5).all(|w| w.iter().any(|f| f[0].abs() > 0.04)), "a hole in {name}");
            }
        }
    }

    #[test]
    fn a_loop_to_the_end_of_the_song_never_ends_until_it_is_off() {
        let (sound, _) = stairs(|all| all);
        let mut p = player(&sound);
        p.set_loop(Some(Loop { from: 8.0, to: None }));
        p.seek(8.5);
        let mut out = Speaker::new(&mut p);
        out.listen(4.7);
        assert!(!out.over && p.state() == PlayerState::Playing);
        close(p.time(), 8.1, 0.06);
        p.set_loop(None);
        out.listen(20.0);
        assert!(out.over && p.state() == PlayerState::Ended);
        close(out.heard() as f64 / 44100.0, 5.5, 0.05);
    }

    #[test]
    fn a_changed_loop_is_entered_at_once_but_a_jump_past_it_is_respected() {
        let (sound, _) = stairs(|all| all);
        // Set while the music is behind it, before it, right at its end, and in it.
        for (at, from, to, soon) in [(6.0, 1.0, 3.0, true), (0.2, 4.0, 6.0, true), (3.0, 1.0, 3.45, true), (3.0, 4.0, 6.0, true), (2.0, 1.0, 4.0, false)] {
            let mut p = player(&sound);
            p.seek(at);
            let mut out = Speaker::new(&mut p);
            out.listen(0.5);
            p.set_loop(part(from, to));
            out.listen(0.5);
            let there = p.time();
            assert_eq!((from..from + 0.6).contains(&there), soon, "set at {at}: {there}");
            // The system's time line would be wrong from there on.
            assert_eq!(p.turned(), soon, "set at {at}");
            assert!((from..to).contains(&there) && out.step() < steepest(NORMAL) * 1.3, "{there}, a step of {}", out.step());
            out.listen(3.0);
            assert!((from..to).contains(&p.time()), "{}", p.time());
        }
        // Behind it because someone went there: that is heard, and then the loop.
        let mut p = player(&sound);
        p.set_loop(part(1.0, 3.0));
        p.seek(7.0);
        let mut out = Speaker::new(&mut p);
        out.listen(1.5);
        close(p.time(), 8.4, 0.06);
        out.listen(1.6);
        assert!((1.0..3.0).contains(&p.time()), "{}", p.time());
        // Before it: the music runs into it.
        p.seek(0.0);
        let mut out = Speaker::new(&mut p);
        out.listen(3.5);
        close(p.time(), 1.4, 0.06);
    }

    #[test]
    fn pitch_and_speed_change_in_the_middle_of_a_loop() {
        let (sound, _) = stairs(|all| all);
        let mut p = player(&sound);
        p.set_loop(part(2.0, 2.5));
        p.seek(2.0);
        let mut out = Speaker::new(&mut p);
        for i in 0..80 {
            p.set_tune(tune(i % 15 - 7, 1.0 + f64::from(i % 15 - 7) / 14.0));
            out.listen(0.07);
            let at = p.time();
            assert!((1.95..2.65).contains(&at), "{at}");
        }
        assert!(out.sound[4410..].chunks(882).all(|w| w.iter().any(|f| f[0].abs() > 0.05)), "a hole");
        assert!(out.step() < steepest(tune(7, 1.0)) * 1.3, "a click of {}", out.step());
    }

    #[test]
    fn a_loop_that_isnt_here_yet_waits_at_its_start() {
        let (sound, piece) = stairs(|all| all / 2);
        let mut p = player(&sound);
        let mut out = Speaker::new(&mut p);
        out.listen(0.5);
        p.set_loop(part(7.0, 8.0));
        out.listen(1.0);
        assert_eq!((p.state(), p.time()), (PlayerState::Loading, 7.0));
        assert!(sound.grow(&Piece { have: piece.bytes, ..piece }));
        out.listen(2.6);
        assert_eq!(p.state(), PlayerState::Playing);
        close(p.time(), 7.5, 0.06);
        // A loop in what is here needs nothing of what isn't.
        let (sound, _) = stairs(|all| all / 2);
        let mut p = player(&sound);
        p.set_loop(part(1.0, 2.0));
        let mut out = Speaker::new(&mut p);
        out.listen(5.1);
        assert_eq!(p.state(), PlayerState::Playing);
        close(p.time(), 2.0, 1.0);
    }

    #[test]
    fn the_volume_lies_on_top_of_the_fades() {
        let (sound, _) = stairs(|all| all);
        let mut p = player(&sound);
        p.set_gain(0.25);
        let mut out = Speaker::new(&mut p);
        out.listen(0.5);
        let loud = |out: &Speaker| out.sound[out.sound.len() - 4410..].iter().fold(0.0f32, |a, f| a.max(f[0].abs()));
        let quiet = loud(&out);
        // A fade between players ends where the volume is, and tells of itself alone.
        p.set_volume(0.0);
        out.listen(0.4);
        assert_eq!((loud(&out), p.volume()), (0.0, 0.0));
        p.set_volume(1.0);
        out.listen(0.4);
        assert!((loud(&out) - quiet).abs() < 0.02 && p.volume() == 1.0);
        p.set_gain(1.0);
        out.listen(0.4);
        assert!((loud(&out) - quiet * 4.0).abs() < 0.06, "{} and {quiet}", loud(&out));
        assert!(out.step() < steepest(NORMAL), "a click of {}", out.step());
        // It holds after a jump too, from the first sample on.
        p.set_gain(0.0);
        p.seek(3.0);
        let mut out = Speaker::new(&mut p);
        out.listen(0.5);
        assert_eq!(loud(&out), 0.0);
    }

    #[test]
    fn other_files_are_refused() {
        let file = concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/songs.json");
        let sound = Sound::open(&Piece { file: file.into(), have: 1000, bytes: 1000 }).unwrap();
        assert!(Tuned::new(System::default(), &Reader::new(sound), Arc::new(|| ())).is_none());
    }
}
