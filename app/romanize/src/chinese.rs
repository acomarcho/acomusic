//! Mandarin in pinyin. A character is read its usual way, unless it is in a word that is known to read it another way.

use std::collections::HashMap;

/// From `scripts/make-dictionaries.py`: characters with their reading, traditional ones with their simplified form, and words.
static PINYIN: &[u8] = include_bytes!("../data/pinyin.bin");

/// Written as it is spoken in Hong Kong. Those readings are others, so it gets none.
pub fn cantonese<'a>(lines: impl Iterator<Item = &'a str>) -> bool {
    let mut seen = Vec::new();
    for c in lines.flat_map(str::chars) { if "嘅咗唔喺哋冇嘢佢啲咁嚟睇攞諗瞓乜".contains(c) && !seen.contains(&c) { seen.push(c) } }
    seen.len() > 2
}

pub struct Pinyin { usual: HashMap<char, String>, simple: HashMap<char, char>, words: HashMap<String, String>, longest: usize }

impl Pinyin {
    pub fn new() -> Pinyin {
        let text = rune_deflate::decompress_gzip(PINYIN).ok().and_then(|b| String::from_utf8(b).ok()).unwrap_or_default();
        let mut parts = text.split("\n\n").map(str::lines);
        let mut part = || parts.next().into_iter().flatten();
        let split = |l: &str| l.chars().next().map(|c| (c, l[c.len_utf8()..].to_owned()));
        let usual = part().filter_map(split).collect();
        let simple = part().filter_map(split).filter_map(|(c, s)| Some((c, s.chars().next()?))).collect();
        let words: HashMap<String, String> = part().filter_map(|l| l.split_once('\t')).map(|(w, s)| (w.to_owned(), s.to_owned())).collect();
        let longest = words.keys().map(|w| w.chars().count()).max().unwrap_or(0);
        Pinyin { usual, simple, words, longest }
    }

    /// One reading for each character.
    pub fn read<'a>(&'a self, run: &str) -> impl Iterator<Item = &'a str> + use<'a> {
        let all: Vec<char> = run.chars().collect();
        // Words are listed in simplified characters only.
        let simple: Vec<char> = all.iter().map(|c| *self.simple.get(c).unwrap_or(c)).collect();
        let (mut out, mut i) = (Vec::new(), 0);
        while i < all.len() {
            let word = (2..=self.longest.min(all.len() - i)).rev().find_map(|n| Some((n, self.words.get(&simple[i..i + n].iter().collect::<String>())?)));
            match word {
                Some((n, said)) => { out.extend(said.split(' ')); i += n }
                None => { out.extend(self.usual.get(&all[i]).map(String::as_str)); i += 1 }
            }
        }
        out.into_iter()
    }
}
