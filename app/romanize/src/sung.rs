//! Readings by ear. 明日 is "ashita" or "asu", and only someone who heard the song knows which. When such a person typed
//! the whole song in Latin letters, this finds each line in it and takes the readings of its kanji from there.
//!
//! The two are rarely cut into the same lines or spelled alike, so a line is laid along the whole song where it costs
//! least. What is written in kana has to be there, and holds the kanji between it in place. A line that isn't found
//! keeps the readings of the dictionary.

use crate::{Piece, japanese::{latin, pair, single}};
use std::collections::HashMap;

/// A song in Latin letters, as someone typed it.
pub struct Sung {
    letters: Vec<u8>,
    /// Whether a word begins here, and whether a line does. One longer than `letters`.
    words: Vec<bool>,
    lines: Vec<bool>,
    kana: HashMap<String, String>,
    /// Where the last line ended. The next one is likely there, when it fits in more places.
    at: usize,
}

/// What one wrong letter costs. Another spelling of the same sound costs 1.
const WRONG: u32 = 4;
/// What it costs that a kanji is read another way than the dictionary says, besides the letters that differ.
const OTHER: u32 = 3;
/// What it costs that kanji aren't in the song at all, and keep the reading of the dictionary.
const MISSING: u32 = 8;
const FAR: u32 = u32::MAX / 2;

/// The best way to get to one letter of the song: its cost, what of that is for kanji, and the last kanji before it.
#[derive(Clone, Copy)]
struct Way { cost: u32, kanji: u32, last: usize }

/// What a line is made of, in the letters of the song. Kanji that follow each other are one, because nothing says where
/// in the song one ends and the next begins.
enum Stretch {
    Written(Vec<u8>),
    /// `parts`: which piece of the line they are in, and which part of that.
    Kanji { known: Vec<u8>, parts: Vec<(usize, usize)> },
    /// How a number is said is in the song, but it stays a number.
    Number,
}

/// A stretch that was laid along the letters `from..to`.
struct Laid { stretch: usize, from: usize, to: usize, other: bool, before: usize }

const NONE: usize = usize::MAX;
const NOWHERE: Way = Way { cost: FAR, kanji: 0, last: NONE };

impl Way { fn plus(self, cost: u32) -> Way { Way { cost: self.cost + cost, ..self } } }

impl Sung {
    pub fn new(typed: &str) -> Sung {
        let (mut letters, mut words, mut lines) = (Vec::new(), Vec::new(), Vec::new());
        let (mut word, mut line) = (true, true);
        for c in typed.chars() {
            match spelled(c) {
                Some(s) => for b in s.bytes() {
                    letters.push(b);
                    words.push(std::mem::take(&mut word));
                    lines.push(std::mem::take(&mut line));
                },
                None if matches!(c, '\'' | '’') => {}
                None => { word = true; line |= c == '\n' }
            }
        }
        words.push(true);
        lines.push(true);
        Sung { letters, words, lines, kana: kana(), at: 0 }
    }

    /// Gives the kanji of one line the readings they have in the song. False when the line isn't there.
    pub(crate) fn correct(&mut self, line: &mut [Piece]) -> bool {
        let line_up = stretches(line);
        let written: usize = line_up.iter().map(|s| if let Stretch::Written(w) = s { w.len() } else { 0 }).sum();
        // Good enough when one in eight written letters is wrong.
        let most = written as u32 * WRONG / 8;
        let mut laid = Vec::new();
        let mut ways: Vec<Way> = self.words.iter().map(|w| Way { cost: if *w { 0 } else { 2 }, kanji: 0, last: NONE }).collect();
        for (i, stretch) in line_up.iter().enumerate() {
            ways = match stretch {
                Stretch::Written(w) => self.spell(ways, w),
                _ => self.read(&ways, i, &line_up, most, &mut laid),
            };
        }
        let ends = ways.iter().enumerate().filter(|(_, w)| w.cost < FAR && w.cost - w.kanji <= most);
        let next = |end: usize| if end >= self.at { end - self.at } else { self.letters.len() + self.at - end };
        let Some((end, way)) = ends.min_by_key(|(end, w)| (w.cost + if self.words[*end] { 0 } else { 2 }, next(*end))) else { return false };
        let (mut last, mut found) = (way.last, Vec::new());
        while let Some(l) = laid.get(last) { found.push(l); last = l.before }
        // Enough has to be the same to believe the rest.
        let long = |other: bool| found.iter().filter(|l| l.other == other && !matches!(line_up[l.stretch], Stretch::Number)).map(|l| l.to - l.from).sum::<usize>();
        let same = written + long(false);
        if same < 4 || same < long(true) { return false }
        // The place of another reading is only sure between things that are the same.
        let sure = |mut around: Box<dyn Iterator<Item = usize> + '_>| around.find_map(|i| match &line_up[i] {
            Stretch::Written(w) if w.is_empty() => None,
            Stretch::Written(_) | Stretch::Number => Some(true),
            Stretch::Kanji { .. } => Some(found.iter().any(|l| l.stretch == i && !l.other)),
        }).unwrap_or(true);
        for l in found.iter().filter(|l| l.other && sure(Box::new((0..l.stretch).rev())) && sure(Box::new(l.stretch + 1..line_up.len()))) {
            let (Stretch::Kanji { parts, .. }, Some(mut said)) = (&line_up[l.stretch], self.said(l.from, l.to)) else { continue };
            let Some((&(piece, part), rest)) = parts.split_last() else { continue };
            // In the last of their words, which may go on in kana. Where the song has a new word, so has the line.
            if part > 0 && self.words[l.from] && !rest.iter().any(|p| *p == (piece, 0)) { said.insert(0, ' ') }
            for (at, said) in rest.iter().map(|p| (*p, String::new())).chain([((piece, part), said)]) {
                if let Piece::Japanese(word) = &mut line[at.0] { word[at.1].said = said }
            }
        }
        self.at = end;
        true
    }

    /// Lays letters that have to be there along the song.
    fn spell(&self, mut ways: Vec<Way>, known: &[u8]) -> Vec<Way> {
        // The song may have more in front, as in "wo" for を.
        for j in 1..ways.len() {
            let more = ways[j - 1].plus(skip(&self.letters, j - 1));
            if !known.is_empty() && more.cost < ways[j].cost { ways[j] = more }
        }
        for i in 0..known.len() {
            let mut next = vec![NOWHERE; ways.len()];
            for j in 0..ways.len() {
                let mut best = ways[j].plus(skip(known, i));
                if j > 0 {
                    let b = ways[j - 1].plus(differ(known[i], self.letters[j - 1]));
                    if b.cost < best.cost { best = b }
                    let c = next[j - 1].plus(skip(&self.letters, j - 1));
                    if c.cost < best.cost { best = c }
                }
                next[j] = best;
            }
            ways = next;
        }
        ways
    }

    /// Lays kanji along the song by the reading they are known for, or by anything else that can be one.
    fn read(&self, ways: &[Way], stretch: usize, line: &[Stretch], most: u32, laid: &mut Vec<Laid>) -> Vec<Way> {
        let (known, number) = match &line[stretch] { Stretch::Kanji { known, .. } => (&known[..], false), _ => (&[][..], true) };
        let mut next: Vec<Way> = ways.iter().map(|w| Way { cost: w.cost.saturating_add(MISSING).min(FAR), kanji: w.kanji + MISSING, last: w.last }).collect();
        for (from, way) in ways.iter().enumerate().filter(|(_, w)| w.cost < FAR && w.cost - w.kanji <= most) {
            let room = (known.len() + if number { 20 } else { 6 }).min(self.letters.len() - from);
            // Words may be cut elsewhere, but no line ends within one.
            let room = (1..room).find(|n| self.lines[from + n]).unwrap_or(room);
            let song = &self.letters[from..from + room];
            let mut row: Vec<u32> = (0..=room).scan(0, |sum, n| { if n > 0 { *sum += skip(song, n - 1) } Some(*sum) }).collect();
            for i in 0..known.len() {
                let mut slant = row[0];
                row[0] += skip(known, i);
                for n in 1..=room {
                    let up = row[n];
                    row[n] = (slant + differ(known[i], song[n - 1])).min(up + skip(known, i)).min(row[n - 1] + skip(song, n - 1));
                    slant = up;
                }
            }
            for n in 1..=room {
                let (to, other) = (from + n, row[n] >= WRONG);
                let cost = if number { 1 } else if other {
                    // At the very edge of a line, the end of the line before it or the start of the next is no reading.
                    if stretch == 0 && self.lines[to] && line.len() > 1 || stretch > 0 && stretch + 1 == line.len() && self.lines[from] { continue }
                    let cuts = self.words[from + 1..to].iter().filter(|w| **w).count() as u32;
                    let inside = u32::from(!self.words[from]) + u32::from(!self.words[to]);
                    // Without any known reading there is nothing to differ from.
                    OTHER + if known.is_empty() { 0 } else { row[n] / WRONG } + cuts * 2 + inside
                } else { row[n] };
                if way.cost + cost >= next[to].cost || other && !number && self.said(from, to).is_none() { continue }
                next[to] = Way { cost: way.cost + cost, kanji: way.kanji + cost, last: laid.len() };
                laid.push(Laid { stretch, from, to, other, before: way.last });
            }
        }
        next
    }

    /// These letters in katakana, if they are whole syllables, with a space where a new word begins.
    fn said(&self, from: usize, to: usize) -> Option<String> {
        let letters = std::str::from_utf8(&self.letters[from..to]).ok()?;
        let (mut out, mut i) = (String::new(), 0);
        while i < letters.len() {
            let rest = &letters[i..];
            let b = rest.as_bytes();
            if i > 0 && self.words[from + i] { out.push(' ') }
            if i > 0 && longer(letters.as_bytes(), i) && !self.words[from + i] { out.push('ー'); i += 1; continue }
            if b.len() > 1 && !b"aiueon".contains(&b[0]) && i > 0 && (b[0] == b[1] || rest.starts_with("tch")) { out.push('ッ'); i += 1; continue }
            if b[0] == b'n' && !b.get(1).is_some_and(|c| b"aiueoy".contains(c)) { out.push('ン'); i += 1; continue }
            let (n, said) = (1..=rest.len().min(3)).rev().find_map(|n| Some((n, self.kana.get(&rest[..n])?)))?;
            out += said;
            i += n;
        }
        Some(out)
    }
}

fn stretches(line: &[Piece]) -> Vec<Stretch> {
    let mut out: Vec<Stretch> = Vec::new();
    let write = |out: &mut Vec<Stretch>, text: &str| {
        let letters = letters(text);
        match out.last_mut() {
            Some(Stretch::Written(w)) => w.extend(letters),
            _ => out.push(Stretch::Written(letters)),
        }
    };
    for (i, piece) in line.iter().enumerate() {
        match piece {
            Piece::Japanese(word) => for (j, part) in word.iter().enumerate() {
                match out.last_mut() {
                    _ if !part.kanji => write(&mut out, &latin(&part.said)),
                    Some(Stretch::Kanji { known, parts }) => { known.extend(letters(&latin(&part.said))); parts.push((i, j)) }
                    _ => out.push(Stretch::Kanji { known: letters(&latin(&part.said)), parts: vec![(i, j)] }),
                }
            },
            Piece::Plain(text) if text.contains(char::is_numeric) => out.push(Stretch::Number),
            Piece::Word(text) => write(&mut out, text),
            Piece::Plain(text) => write(&mut out, text),
        }
    }
    out
}

fn letters(text: &str) -> Vec<u8> { text.chars().filter_map(spelled).collect::<String>().into_bytes() }

/// Every syllable, and the kana for it.
fn kana() -> HashMap<String, String> {
    let small = "ァィゥェォャュョヮヵヶ";
    let mut all: HashMap<String, String> = [("si", "シ"), ("ti", "チ"), ("tu", "ツ"), ("hu", "フ"), ("zi", "ジ")].map(|(a, b)| (a.into(), b.into())).into();
    let big = || ('ア'..='ヴ').filter(|c| !small.contains(*c));
    for c in big() { if let Some(s) = single(c) { all.entry(s.into()).or_insert(c.into()); } }
    for c in big() { for s in small.chars() { if let Some(p) = pair(c, s) { all.entry(p.into()).or_insert(format!("{c}{s}")); } } }
    all
}

/// A letter in plain a to z, with what makes it long after it.
fn spelled(c: char) -> Option<String> {
    Some(match c {
        'ā' | 'â' | 'Ā' => "aa".into(), 'ī' | 'î' | 'Ī' => "ii".into(), 'ū' | 'û' | 'Ū' => "uu".into(),
        'ē' | 'ê' | 'Ē' => "ei".into(), 'ō' | 'ô' | 'Ō' => "ou".into(),
        c if c.is_ascii_alphabetic() => c.to_ascii_lowercase().into(),
        _ => return None,
    })
}

/// Whether the letter at `i` only makes the one before it longer. Not everyone writes that.
fn longer(word: &[u8], i: usize) -> bool {
    i > 0 && matches!((word[i - 1], word[i]), (b'a', b'a') | (b'i', b'i') | (b'u', b'u') | (b'e', b'e' | b'i') | (b'o', b'o' | b'u'))
}

/// What it costs that only one of the two has the letter at `i`.
fn skip(word: &[u8], i: usize) -> u32 {
    let (before, after) = (i.checked_sub(1).map(|i| word[i]), word.get(i + 1));
    match word[i] {
        _ if longer(word, i) => 0,
        // A っ on its own has no letter, so 嫌っ|て is "kira" and "te".
        c if after == Some(&c) && !b"aiueon".contains(&c) => 0,
        // を as "wo", へ as "he", し as "si", つ as "tu", っち as "cchi", づ as "dzu".
        b'w' if after == Some(&b'o') => 1,
        b'h' if after == Some(&b'e') || before == Some(b's') => 1,
        b's' if before == Some(b't') => 1,
        b't' if after == Some(&b'c') => 1,
        b'd' if after == Some(&b'z') => 1,
        _ => WRONG,
    }
}

fn differ(a: u8, b: u8) -> u32 {
    if a == b { return 0 }
    match (a.min(b), a.max(b)) {
        // は as "ha", ふ as "hu", づ as "du", し as "ci", ん as "m", じ as "zi".
        (b'h', b'w') | (b'f', b'h') | (b'd', b'z') | (b'm', b'n') | (b'j', b'z') | (b'c', b't') => 1,
        _ => WRONG,
    }
}
