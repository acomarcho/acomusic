//! Where a loop goes back: the last moment before its end runs into its start, in the samples themselves. So there is
//! no gap at any pitch or speed, and nobody has to be awake for it but the speaker.

use crate::music::Music;
use acomusic_stretch::Frame;

/// After sample `to` of the music comes sample `from`.
pub struct Seam {
    pub from: i64,
    pub to: i64,
    /// What `Stretch` reads at once at most.
    longest: usize,
    /// The music around it, from `before` samples ahead of `to` on. Made when it is first needed and kept for the next time around.
    sound: Vec<Frame>,
}

impl Seam {
    pub fn new(from: f64, to: f64, longest: usize) -> Seam { Seam { from: from as i64, to: to as i64, longest, sound: vec![] } }

    /// Samples in which the end fades into the start, about 12 ms. Long enough not to click, and too short to hear two notes at once.
    pub fn mix(longest: usize) -> usize { longest / 8 }

    /// How many samples it goes back.
    pub fn back(&self) -> f64 { (self.to - self.from) as f64 }

    fn before(&self) -> usize { self.longest + Seam::mix(self.longest) }

    /// Fills `out` with the music from sample `at` on, as if the start came again after the end.
    pub fn read(&mut self, music: &mut Music, at: i64, out: &mut [Frame]) {
        if at + out.len() as i64 <= self.to - Seam::mix(self.longest) as i64 { return music.read(at, out) }
        if self.sound.is_empty() { self.join(music) }
        for (i, out) in (at - self.to + self.before() as i64..).zip(out) {
            *out = usize::try_from(i).ok().and_then(|i| self.sound.get(i)).copied().unwrap_or_default();
        }
    }

    fn join(&mut self, music: &mut Music) {
        let (before, mix) = (self.before(), Seam::mix(self.longest));
        // `Stretch` is past the seam three of its longest reads later.
        self.sound = vec![[0.0; 2]; before + self.longest * 3];
        let (end, start) = self.sound.split_at_mut(before);
        let mut lead = vec![[0.0; 2]; mix];
        music.read(self.from - mix as i64, &mut lead);
        music.read(self.from, start);
        music.read(self.to - before as i64, end);
        for (i, (end, lead)) in end[before - mix..].iter_mut().zip(lead).enumerate() {
            let part = i as f32 / mix as f32;
            for (end, lead) in end.iter_mut().zip(lead) { *end += (lead - *end) * part }
        }
    }
}
