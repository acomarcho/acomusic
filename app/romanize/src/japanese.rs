//! Japanese in Hepburn, 今日は is "kyō wa".
//!
//! A sentence has no spaces, and a kanji is read by the word it is in. So every way to cut a sentence into words of the
//! dictionary is weighed: each word has a cost, and so has each kind of word after another. The cheapest way wins. This
//! is how MeCab works, and the costs are those of its dictionary, IPADIC.

/// The dictionary, as `scripts/make-dictionaries.py` packs it. Takes 20 MB, so drop it after use.
pub struct Readings {
    /// For each kind of word, how it stands to the one before.
    stands: Vec<u8>,
    kinds: usize,
    /// What it costs that a word of one kind follows one of another.
    follow: Vec<i16>,
    /// All words after each other, sorted, and where each begins.
    text: Vec<u8>,
    starts: Vec<u32>,
    kind: Vec<u16>,
    cost: Vec<i16>,
    /// How each is said, one byte per kana after its length. Nothing for one that is said as it is written.
    said: Vec<u8>,
    said_at: Vec<u32>,
}

// How a word stands to the one before it, as in the script.
const ENDING: u8 = 1;
const TE: u8 = 2;
const AFTER: u8 = 3;
const BEFORE: u8 = 4;
const VERB: u8 = 5;
/// A noun, for words the dictionary doesn't have.
const NOUN: u16 = 1285;
const NUMBER: u16 = 1295;

/// A piece of a word in katakana, as it is said. `kanji`: it was written in those, so how it is said is only likely.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part { pub said: String, pub kanji: bool }

/// How a word of the dictionary is said, with its kana apart from its kanji: 来ない is "ko" and "nai".
fn parts(written: &str, said: &str) -> Vec<Part> {
    let part = |said: &[char], kanji| Part { said: said.iter().collect(), kanji };
    let (written, said): (Vec<char>, Vec<char>) = (written.chars().map(katakana).collect(), said.chars().collect());
    let kanji = |c: char| crate::sort(c) == crate::Sort::Han;
    if !written.iter().any(|c| kanji(*c)) { return vec![part(&said, false)] }
    let first = written.iter().zip(&said).take_while(|(w, s)| w == s && !kanji(**w)).count();
    let last = written.iter().rev().zip(said[first..].iter().rev()).take_while(|(w, s)| w == s && !kanji(**w)).count();
    let (first, last) = (part(&said[..first], false), part(&said[said.len() - last..], false));
    let middle = part(&said[first.said.chars().count()..said.len() - last.said.chars().count()], true);
    [first, middle, last].into_iter().filter(|p| !p.said.is_empty()).collect()
}

struct Node { cost: i64, kind: u16, word: Option<usize>, start: usize, before: usize }

impl Readings {
    /// `None` when the file is damaged.
    pub fn new(packed: &[u8]) -> Option<Readings> {
        let all = rune_deflate::decompress_gzip_limit(packed, 32 << 20).ok()?;
        let mut rest = &all[..];
        let mut take = |n: usize| { let (a, b) = rest.split_at_checked(n)?; rest = b; Some(a) };
        if take(4)? != b"aco1" { return None }
        let mut size = || Some(u32::from_le_bytes(take(4)?.try_into().ok()?) as usize);
        let (kinds, words, packed_text) = (size()?, size()?, size()?);
        let stands = take(kinds)?.to_vec();
        let mut numbers = |n: usize| { let (low, high) = take(n * 2)?.split_at(n); Some(low.iter().zip(high).map(|(l, h)| u16::from_le_bytes([*l, *h])).collect::<Vec<_>>()) };
        let signed = |v: Vec<u16>| v.into_iter().map(|x| x as i16).collect::<Vec<_>>();
        let follow = signed(numbers(kinds * kinds)?);
        let mut front = take(packed_text)?;
        let (mut text, mut starts) = (Vec::<u8>::new(), vec![0u32]);
        for i in 0..words {
            let (&[shared, own], after) = front.split_first_chunk::<2>()?;
            let (own, after) = after.split_at_checked(own as usize)?;
            let last = *starts.get(i.checked_sub(1).unwrap_or(0))? as usize;
            if last + shared as usize > text.len() { return None }
            text.extend_from_within(last..last + shared as usize);
            text.extend_from_slice(own);
            starts.push(text.len() as u32);
            front = after;
        }
        let mut numbers = |n: usize| { let (low, high) = take(n * 2)?.split_at(n); Some(low.iter().zip(high).map(|(l, h)| u16::from_le_bytes([*l, *h])).collect::<Vec<_>>()) };
        let (kind, cost) = (numbers(words)?, signed(numbers(words)?));
        if kind.iter().any(|k| *k as usize >= kinds) || kinds <= NUMBER as usize { return None }
        let said = rest.to_vec();
        let (mut said_at, mut at) = (Vec::with_capacity(words), 0);
        for _ in 0..words {
            said_at.push(at as u32);
            at += 1 + *said.get(at)? as usize;
        }
        (at == said.len()).then_some(Readings { stands, kinds, follow, text, starts, kind, cost, said, said_at })
    }

    fn word(&self, i: usize) -> &[u8] { &self.text[self.starts[i] as usize..self.starts[i + 1] as usize] }

    /// Calls `f` with every word that `text` begins with.
    fn words_at(&self, text: &str, mut f: impl FnMut(usize)) {
        let (mut from, mut to, mut have) = (0, self.kind.len(), 0);
        for c in text.chars() {
            let want = &text.as_bytes()[have..have + c.len_utf8()];
            // All in here share the first `have` bytes.
            let next = |w: usize| { let w = self.word(w); &w[have..w.len().min(have + want.len())] };
            let (mut a, mut b) = (from, to);
            while a < b { let m = (a + b) / 2; if next(m) < want { a = m + 1 } else { b = m } }
            (from, b) = (a, to);
            while a < b { let m = (a + b) / 2; if next(m) <= want { a = m + 1 } else { b = m } }
            to = a;
            if from == to { return }
            have += want.len();
            (from..to).take_while(|w| self.word(*w).len() == have).for_each(&mut f);
        }
    }

    /// The cheapest way to cut `run` into words: where each begins and which it is.
    fn cut(&self, run: &str, before: u16) -> Vec<(usize, Option<usize>)> {
        let mut nodes = vec![Node { cost: 0, kind: before, word: None, start: 0, before: 0 }];
        let mut ends: Vec<Vec<usize>> = vec![Vec::new(); run.len() + 1];
        ends[0].push(0);
        for (at, c) in run.char_indices() {
            if ends[at].is_empty() { continue }
            let text = &run[at..];
            let mut found = Vec::new();
            self.words_at(text, |w| found.push((at + self.word(w).len(), self.kind[w], i64::from(self.cost[w]), Some(w))));
            let kata = |c: char| matches!(c, 'ァ'..='ヺ' | 'ー');
            if kata(c) {
                // Likely a name or a foreign word, up to where these letters end.
                found.push((at + text.find(|c| !kata(c)).unwrap_or(text.len()), NOUN, 9461, None));
            }
            if found.is_empty() { found.push((at + c.len_utf8(), NOUN, 13069, None)) }
            for (end, kind, cost, word) in found {
                let Some((before, cost)) = ends[at].iter().map(|n| (*n, self.after(nodes[*n].kind, kind) + nodes[*n].cost + cost)).min_by_key(|x| x.1) else { continue };
                ends[end].push(nodes.len());
                nodes.push(Node { cost, kind, word, start: at, before });
            }
        }
        let mut words = Vec::new();
        let mut at = ends[run.len()].iter().copied().min_by_key(|n| nodes[*n].cost + self.after(nodes[*n].kind, 0)).unwrap_or(0);
        while at > 0 {
            words.push((nodes[at].start, nodes[at].word));
            at = nodes[at].before;
        }
        words.reverse();
        words
    }

    fn after(&self, before: u16, kind: u16) -> i64 { i64::from(self.follow[before as usize * self.kinds + kind as usize]) }

    /// How a stretch of kana and kanji is said, word by word. After a number 日 is "nichi" and not "hi".
    pub fn read(&self, run: &str, after_number: bool) -> Vec<Vec<Part>> {
        let words = self.cut(run, if after_number { NUMBER } else { 0 });
        let mut out: Vec<Vec<Part>> = Vec::new();
        let (mut last, mut joins) = (0, false);
        for (i, (start, word)) in words.iter().enumerate() {
            let written = &run[*start..words.get(i + 1).map_or(run.len(), |w| w.0)];
            let stands = word.map_or(0, |w| self.stands[self.kind[w] as usize]);
            let said = word.map(|w| self.said_at[w] as usize).map(|at| &self.said[at + 1..at + 1 + self.said[at] as usize]).unwrap_or_default();
            let said: String = if said.is_empty() { written.chars().map(katakana).collect() } else { said.iter().filter_map(|b| char::from_u32(0x30a0 + u32::from(*b))).collect() };
            let verb = matches!(last, VERB | ENDING | AFTER | TE);
            let before = out.last().and_then(|w| w.last()).map_or("", |p| &*p.said);
            let ending = verb && match stands {
                // 飲ん|だ and 泳い|だ are one word, 夢|だ and 見た|なら are two.
                ENDING if ["ナ", "デ"].contains(&&*said) || ["ダ", "デス", "デショ", "ナラ", "ラシ"].iter().any(|x| said.starts_with(x)) => last == VERB && (before.ends_with('ン') || before.ends_with('イ') && said == "ダ"),
                ENDING => true,
                TE => ["テ", "デ", "バ", "チャ", "ジャ", "タリ", "ダリ"].contains(&&*said),
                // 見|てる, 見|ちゃう and 忘れ|て|く, short for 見て いる, 見て しまう and 忘れて いく.
                VERB => (last != TE && ["て", "で", "ちゃ", "じゃ", "ちま", "とく", "とき", "とい"].iter().any(|x| written.starts_with(x)) && !written.starts_with("でき"))
                    || last == TE && ["く", "き", "っ", "こ"].contains(&written),
                _ => false,
            } || stands == AFTER || joins || before.ends_with('ッ');
            // 行こ|う is "ikō".
            let parts = parts(written, if ending && stands == ENDING && said == "ウ" { "ー" } else { &said });
            match out.last_mut() {
                Some(before) if ending => before.extend(parts),
                _ => out.push(parts),
            }
            joins = stands == BEFORE;
            last = stands;
        }
        out
    }
}

fn katakana(c: char) -> char { if matches!(c, 'ぁ'..='ゖ') { char::from_u32(c as u32 + 0x60).unwrap_or(c) } else { c } }

/// One word of katakana. Anything else stays as it is, such as a kanji nobody knows how to read.
pub fn latin(word: &str) -> String {
    let all: Vec<char> = word.chars().collect();
    let mut out = String::new();
    let (mut i, mut double) = (0, false);
    while i < all.len() {
        let two = all.get(i + 1).and_then(|small| pair(all[i], *small));
        let one = match all[i] {
            'ッ' => { double = true; i += 1; continue }
            'ー' => { lengthen(&mut out); i += 1; continue }
            'ン' => {
                out.push('n');
                if all.get(i + 1).is_some_and(|c| "アイウエオヤユヨ".contains(*c)) { out.push('\'') }
                i += 1;
                continue;
            }
            // ねぇ, あぁ: only longer.
            'ァ' | 'ィ' | 'ゥ' | 'ェ' | 'ォ' if two.is_none() && out.ends_with(small(all[i])) => { lengthen(&mut out); i += 1; continue }
            c => single(c),
        };
        let said = two.map(str::to_owned).or(one.map(str::to_owned)).unwrap_or_else(|| all[i].to_string());
        if std::mem::take(&mut double) && let Some(c) = said.chars().next().filter(|c| c.is_ascii_alphabetic() && !"aiueon".contains(*c)) {
            out.push(if c == 'c' { 't' } else { c });
        }
        out += &said;
        i += if two.is_some() { 2 } else { 1 };
    }
    out
}

fn small(c: char) -> char { match c { 'ァ' => 'a', 'ィ' => 'i', 'ゥ' => 'u', 'ェ' => 'e', _ => 'o' } }

fn lengthen(out: &mut String) {
    if let Some(long) = out.chars().last().and_then(|c| Some(match c { 'a' => 'ā', 'i' => 'ī', 'u' => 'ū', 'e' => 'ē', 'o' => 'ō', _ => return None })) {
        out.pop();
        out.push(long);
    }
}

pub fn single(c: char) -> Option<&'static str> {
    Some(match c {
        'ア' | 'ァ' => "a", 'イ' | 'ィ' | 'ヰ' => "i", 'ウ' | 'ゥ' => "u", 'エ' | 'ェ' | 'ヱ' => "e", 'オ' | 'ォ' | 'ヲ' => "o",
        'カ' | 'ヵ' => "ka", 'キ' => "ki", 'ク' => "ku", 'ケ' | 'ヶ' => "ke", 'コ' => "ko",
        'ガ' => "ga", 'ギ' => "gi", 'グ' => "gu", 'ゲ' => "ge", 'ゴ' => "go",
        'サ' => "sa", 'シ' => "shi", 'ス' => "su", 'セ' => "se", 'ソ' => "so",
        'ザ' => "za", 'ジ' | 'ヂ' => "ji", 'ズ' | 'ヅ' => "zu", 'ゼ' => "ze", 'ゾ' => "zo",
        'タ' => "ta", 'チ' => "chi", 'ツ' => "tsu", 'テ' => "te", 'ト' => "to", 'ダ' => "da", 'デ' => "de", 'ド' => "do",
        'ナ' => "na", 'ニ' => "ni", 'ヌ' => "nu", 'ネ' => "ne", 'ノ' => "no",
        'ハ' => "ha", 'ヒ' => "hi", 'フ' => "fu", 'ヘ' => "he", 'ホ' => "ho",
        'バ' => "ba", 'ビ' => "bi", 'ブ' => "bu", 'ベ' => "be", 'ボ' => "bo",
        'パ' => "pa", 'ピ' => "pi", 'プ' => "pu", 'ペ' => "pe", 'ポ' => "po",
        'マ' => "ma", 'ミ' => "mi", 'ム' => "mu", 'メ' => "me", 'モ' => "mo",
        'ヤ' | 'ャ' => "ya", 'ユ' | 'ュ' => "yu", 'ヨ' | 'ョ' => "yo",
        'ラ' => "ra", 'リ' => "ri", 'ル' => "ru", 'レ' => "re", 'ロ' => "ro", 'ワ' | 'ヮ' => "wa", 'ヴ' => "vu",
        _ => return None,
    })
}

/// A kana with a small one after it.
pub fn pair(c: char, small: char) -> Option<&'static str> {
    let at = "ャュョァィゥェォ".chars().position(|s| s == small)?;
    let row: [&str; 8] = match c {
        'キ' => ["kya", "kyu", "kyo", "", "", "", "kye", ""], 'ギ' => ["gya", "gyu", "gyo", "", "", "", "gye", ""],
        'シ' => ["sha", "shu", "sho", "", "", "", "she", ""], 'ジ' | 'ヂ' => ["ja", "ju", "jo", "", "", "", "je", ""],
        'チ' => ["cha", "chu", "cho", "", "", "", "che", ""], 'ニ' => ["nya", "nyu", "nyo", "", "", "", "nye", ""],
        'ヒ' => ["hya", "hyu", "hyo", "", "", "", "hye", ""], 'ビ' => ["bya", "byu", "byo", "", "", "", "", ""],
        'ピ' => ["pya", "pyu", "pyo", "", "", "", "", ""], 'ミ' => ["mya", "myu", "myo", "", "", "", "", ""],
        'リ' => ["rya", "ryu", "ryo", "", "", "", "", ""],
        'フ' => ["", "fyu", "", "fa", "fi", "", "fe", "fo"], 'ヴ' => ["", "vyu", "", "va", "vi", "", "ve", "vo"],
        'テ' => ["", "tyu", "", "", "ti", "", "", ""], 'デ' => ["", "dyu", "", "", "di", "", "", ""],
        'ト' => ["", "", "", "", "", "tu", "", ""], 'ド' => ["", "", "", "", "", "du", "", ""],
        'ツ' => ["", "", "", "tsa", "tsi", "", "tse", "tso"], 'ウ' => ["", "", "", "", "wi", "", "we", "wo"],
        'ク' => ["", "", "", "kwa", "kwi", "", "kwe", "kwo"], 'グ' => ["", "", "", "gwa", "", "", "", ""],
        'イ' => ["", "", "", "", "", "", "ye", ""],
        _ => return None,
    };
    Some(row[at]).filter(|s| !s.is_empty())
}
