//! Lyrics in Latin letters, for singing along in a script one can't read. All of it happens on the device.
//!
//! Japanese needs [`Readings`], a dictionary too big for the app, because a kanji is read by the words around it. The
//! others are here whole: Korean by its rules, Chinese with a table and the words that break it, Russian and Ukrainian
//! letter by letter. Where a language can't be told or done right, there is nothing rather than something wrong.

mod chinese;
mod cyrillic;
mod japanese;
mod korean;
mod sung;

use japanese::{Part, latin};

pub use japanese::Readings;
pub use sung::Sung;

/// What a song is written in. A song can mix them, such as Korean with a line of Japanese.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Scripts {
    pub japanese: bool,
    pub chinese: bool,
    pub korean: bool,
    cyrillic: Option<cyrillic::Language>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Sort { Han, Kana, Hangul, Cyrillic, Other }

fn sort(c: char) -> Sort {
    match c {
        '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '々' | '〇' => Sort::Han,
        // Not the dot between names, "・".
        'ぁ'..='ゖ' | 'ァ'..='ヺ' | 'ー' | 'ゝ' | 'ゞ' => Sort::Kana,
        '가'..='힣' => Sort::Hangul,
        '\u{400}'..='\u{52f}' => Sort::Cyrillic,
        _ => Sort::Other,
    }
}

impl Scripts {
    /// Looks at the whole song, because a line of only kanji doesn't say whether it is Japanese or Chinese.
    pub fn of<'a>(lines: impl Iterator<Item = &'a str> + Clone) -> Scripts {
        let count = |s: Sort| lines.clone().flat_map(str::chars).filter(|c| sort(*c) == s).count();
        let (han, kana, hangul) = (count(Sort::Han), count(Sort::Kana), count(Sort::Hangul));
        // A Chinese song may borrow a の.
        let japanese = kana * 20 > han;
        Scripts {
            japanese,
            // Koreans put a word in Chinese characters now and then, and read it in Korean.
            chinese: han > hangul && !japanese && !chinese::cantonese(lines.clone()),
            korean: hangul > 0,
            cyrillic: cyrillic::Language::of(lines.clone()),
        }
    }

    /// Whether there is anything to write in Latin letters.
    pub fn any(&self) -> bool { *self != Scripts::default() }

    /// Each line as it is sung, or nothing for one that is in Latin letters already. Japanese stays as it is without
    /// `readings`. With `sung`, its kanji are read the way someone heard them.
    pub fn romanize<'a>(&self, lines: impl Iterator<Item = &'a str>, readings: Option<&Readings>, mut sung: Option<Sung>) -> Vec<String> {
        let pinyin = self.chinese.then(chinese::Pinyin::new);
        lines.map(|line| {
            let line = &if self.japanese { as_said(line) } else { line.to_owned() };
            let mut pieces = Vec::new();
            let mut rest = &line[..];
            while let Some(c) = rest.chars().next() {
                let japanese = |s| matches!(s, Sort::Han | Sort::Kana) && self.japanese;
                let first = sort(c);
                let same = |c: char| { let s = sort(c); s == first || japanese(s) && japanese(first) };
                let (run, after) = rest.split_at(rest.find(|c| !same(c)).unwrap_or(rest.len()));
                match first {
                    s if japanese(s) => match readings { Some(r) => pieces.extend(r.read(run, line[..line.len() - rest.len()].ends_with(char::is_numeric)).into_iter().map(Piece::Japanese)), None => pieces.push(Piece::Plain(run)) },
                    Sort::Han => match &pinyin { Some(p) => pieces.extend(p.read(run).map(|w| Piece::Word(w.to_string()))), None => pieces.push(Piece::Plain(run)) },
                    Sort::Hangul if self.korean => pieces.push(Piece::Word(korean::read(run))),
                    Sort::Cyrillic => pieces.push(match self.cyrillic { Some(l) => Piece::Word(l.read(run)), None => Piece::Plain(run) }),
                    _ => pieces.push(Piece::Plain(run)),
                }
                rest = after;
            }
            let heard = sung.as_mut().is_some_and(|s| s.correct(&mut pieces));
            let mut out = Line::default();
            for piece in &pieces {
                match piece {
                    Piece::Japanese(w) => out.word(&if heard { spell(w) } else { either(w) }),
                    Piece::Word(w) => out.word(w),
                    Piece::Plain(p) => out.plain(p),
                }
            }
            out.done()
        }).collect()
    }
}

/// What a line is made of.
enum Piece<'a> {
    Japanese(Vec<Part>),
    /// Read in some other language.
    Word(String),
    Plain(&'a str),
}

fn spell(word: &[Part]) -> String { latin(&word.iter().map(|p| &*p.said).collect::<String>()) }

/// The same for a word nobody heard. Songs have 明日 as "ashita" and as "asu" equally often, and nothing in the words
/// tells which, so it says both.
fn either(word: &[Part]) -> String {
    let said = spell(word);
    let asu: Vec<Part> = word.iter().map(|p| if p.kanji && p.said == "アシタ" { Part { said: "アス".into(), kanji: true } } else { p.clone() }).collect();
    if asu == word { said } else { format!("{said}/{}", spell(&asu)) }
}

/// Words that the dictionary only gets right in kana or as a word. 1人 and 2人 are "hitori" and "futari", and only from
/// three on is it the number and "nin". 如何 is "dō" before these, as in 如何しよう, and else "ikaga" or "ika".
fn as_said(line: &str) -> String {
    let mut out = String::new();
    for c in line.chars() {
        let mut before = out.chars().rev();
        let number = match before.next() { Some('1' | '１') => '一', Some('2' | '２') => '二', _ => '\0' };
        if c == '人' && number != '\0' && !before.next().is_some_and(char::is_numeric) { out.pop(); out.push(number) }
        if "しすもかや".contains(c) && out.ends_with("如何") { out.truncate(out.len() - "如何".len()); out.push_str("どう") }
        out.push(c);
    }
    out
}

/// A line that is being written.
#[derive(Default)]
struct Line { text: String, changed: bool, quoted: bool }

impl Line {
    /// Something that was read, apart from what is before it.
    fn word(&mut self, w: &str) {
        if w.is_empty() { return }
        self.changed = true;
        if self.text.ends_with(|c: char| c.is_alphanumeric() || ",.!?)]”%&:;".contains(c)) || self.text.ends_with('"') && !self.quoted { self.text.push(' ') }
        self.text.push_str(w);
    }

    /// Something that stays, with the marks of Asian text as they are in Latin text.
    fn plain(&mut self, run: &str) {
        for (i, c) in run.chars().enumerate() {
            if i == 0 && c.is_alphanumeric() && self.changed && self.text.ends_with(char::is_alphanumeric) { self.text.push(' ') }
            match c {
                '、' | '，' => self.text.push(','),
                '。' => self.text.push('.'),
                '「' | '『' | '《' | '【' | '（' | '(' | '[' => {
                    if self.text.ends_with(char::is_alphanumeric) { self.text.push(' ') }
                    self.text.push(match c { '（' | '(' => '(', '[' => '[', _ => '“' });
                }
                '"' => {
                    self.quoted = !self.quoted;
                    if self.quoted && self.text.ends_with(char::is_alphanumeric) { self.text.push(' ') }
                    self.text.push(c);
                }
                '」' | '』' | '》' | '】' => self.text.push('”'),
                '・' | '\u{3000}' => self.text.push(' '),
                '〜' | '～' => self.text.push('~'),
                '！'..='～' => self.text.push(char::from_u32(c as u32 - 0xfee0).unwrap_or(c)),
                c => self.text.push(c),
            }
        }
    }

    fn done(self) -> String {
        if !self.changed { return String::new() }
        self.text.split_whitespace().collect::<Vec<_>>().join(" ")
    }
}

#[cfg(test)]
mod tests;
