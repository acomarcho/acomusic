//! Russian and Ukrainian, letter by letter. Ukrainian as its government writes names, Russian as maps do.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language { Russian, Ukrainian }

impl Language {
    /// By the letters only one of them has. The same letters sound different in other languages, so those get nothing.
    pub fn of<'a>(lines: impl Iterator<Item = &'a str>) -> Option<Language> {
        let (mut russian, mut ukrainian) = (0, 0);
        for c in lines.flat_map(str::chars).flat_map(char::to_lowercase) {
            match c {
                'ы' | 'э' | 'ё' => russian += 1,
                'і' | 'ї' | 'є' | 'ґ' => ukrainian += 1,
                'а'..='я' => {}
                '\u{400}'..='\u{52f}' => return None,
                _ => {}
            }
        }
        if ukrainian > russian { Some(Language::Ukrainian) } else if russian > 0 { Some(Language::Russian) } else { None }
    }

    pub fn read(self, word: &str) -> String {
        let mut out = String::new();
        let mut before = None;
        for c in word.chars() {
            let low = c.to_lowercase().next().unwrap_or(c);
            let start = before.is_none();
            // Where a vowel begins its syllable, it begins with a y.
            let opens = before.is_none_or(|b| "аеёиіоуыэюяїєьъ".contains(b));
            let ukrainian = self == Language::Ukrainian;
            let said = match low {
                'а' => "a", 'б' => "b", 'в' => "v", 'д' => "d", 'з' => "z", 'к' => "k", 'л' => "l", 'м' => "m", 'н' => "n",
                'о' => "o", 'п' => "p", 'р' => "r", 'с' => "s", 'т' => "t", 'у' => "u", 'ф' => "f",
                'г' if ukrainian && before == Some('з') => "gh",
                'г' if ukrainian => "h",
                'г' | 'ґ' => "g",
                'е' if ukrainian || !opens => "e",
                'е' => "ye",
                'є' => if start { "ye" } else { "ie" },
                'ё' => "yo", 'э' => "e", 'ы' => "y", 'і' => "i",
                'и' => if ukrainian { "y" } else { "i" },
                'ї' => if start { "yi" } else { "i" },
                'й' => if ukrainian && !start { "i" } else { "y" },
                'ж' => "zh", 'х' => "kh", 'ц' => "ts", 'ч' => "ch", 'ш' => "sh", 'щ' => "shch",
                'ю' => if ukrainian && !start { "iu" } else { "yu" },
                'я' => if ukrainian && !start { "ia" } else { "ya" },
                _ => "",
            };
            if c == low { out += said } else {
                let mut letters = said.chars();
                out.extend(letters.next().into_iter().flat_map(char::to_uppercase));
                out += letters.as_str();
            }
            before = Some(low);
        }
        out
    }
}
