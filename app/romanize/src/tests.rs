//! Lines are made up, or a few words, in place of whole lyrics.

use super::*;

fn dictionary() -> Readings { Readings::new(include_bytes!("../data/japanese-1.bin")).expect("the dictionary opens") }

fn all(lines: &[&str], readings: Option<&Readings>) -> Vec<String> { Scripts::of(lines.iter().copied()).romanize(lines.iter().copied(), readings, None) }

/// Checks each line in a song of all of them.
fn check(pairs: &[(&str, &str)], readings: Option<&Readings>) {
    let lines: Vec<&str> = pairs.iter().map(|p| p.0).collect();
    for (got, (line, want)) in all(&lines, readings).iter().zip(pairs) { assert_eq!(got, want, "{line}") }
}

#[test]
fn japanese_reads_kanji_by_the_sentence() {
    check(&[
        ("今日は人が多い", "kyō wa hito ga ōi"),
        ("日本人の一日", "nipponjin no ichinichi"),
        ("雨が降る日", "ame ga furu hi"),
        ("365日", "365 nichi"),
        ("明日へ行こう", "ashita/asu e ikō"),
        ("君を見ていた", "kimi o mite ita"),
    ], Some(&dictionary()));
}

#[test]
fn japanese_words_stand_apart_and_their_endings_do_not() {
    check(&[
        ("食べました", "tabemashita"),
        ("思ってた", "omotteta"),
        ("変わってない", "kawattenai"),
        ("泳いだ", "oyoida"),
        ("夢だった", "yume datta"),
        ("いいでしょう", "ii deshō"),
        ("好きという気持ち", "suki toiu kimochi"),
        ("パッと光る", "patto hikaru"),
        ("帰ろう", "kaerō"),
    ], Some(&dictionary()));
}

#[test]
fn japanese_as_it_is_sung() {
    check(&[
        ("2人と1人", "futari to hitori"),
        ("12人", "12 nin"),
        ("二人の側に", "futari no soba ni"),
        ("本当は奴が", "hontō wa yatsu ga"),
        ("せーの", "sēno"),
        ("ねぇ、チャンス！", "nē, chansu!"),
        ("恋愛の合図", "ren'ai no aizu"),
        ("マッチを待って", "matchi o matte"),
    ], Some(&dictionary()));
}

#[test]
fn japanese_marks_and_latin_words_stay() {
    check(&[
        ("「好き」って", "“suki” tte"),
        ("この\"夢\"に", "kono \"yume\" ni"),
        ("あの love song が", "ano love song ga"),
        ("Oh my darlin'", ""),
        ("♪", ""),
        ("", ""),
    ], Some(&dictionary()));
}

#[test]
fn japanese_waits_for_its_dictionary() {
    let lines = ["今日は", "사랑해"];
    assert!(Scripts::of(lines.into_iter()).japanese);
    assert_eq!(all(&lines, None), ["", "saranghae"]);
}

#[test]
fn a_damaged_dictionary_is_refused() {
    let whole = include_bytes!("../data/japanese-1.bin");
    assert!(Readings::new(&[]).is_none());
    assert!(Readings::new(b"<html>not found</html>").is_none());
    assert!(Readings::new(&whole[..whole.len() / 2]).is_none());
}

#[test]
fn korean_follows_how_it_sounds() {
    check(&[
        ("사랑해", "saranghae"),
        ("없는", "eomneun"),
        ("좋아", "joa"),
        ("같이", "gachi"),
        ("독립문", "dongnimmun"),
        ("신라", "silla"),
        ("괜찮아요", "gwaenchanayo"),
        ("Baby 미안", "Baby mian"),
        ("사랑(愛)", "sarang (愛)"),
    ], None);
}

#[test]
fn chinese_in_both_sets_of_characters() {
    check(&[
        ("你爱我", "nǐ ài wǒ"),
        ("妳愛我嗎？", "nǐ ài wǒ ma?"),
        ("銀行", "yín háng"),
        ("行走", "xíng zǒu"),
        ("快樂", "kuài lè"),
        ("音樂", "yīn yuè"),
        ("那些", "nà xiē"),
    ], None);
}

#[test]
fn cantonese_gets_nothing_instead_of_mandarin() {
    let lines = ["你喺邊度", "我唔知", "佢哋嘅歌"];
    assert!(!Scripts::of(lines.into_iter()).any());
    assert_eq!(all(&lines, None), ["", "", ""]);
}

#[test]
fn russian_and_ukrainian_are_told_apart() {
    check(&[("Моя любовь", "Moya lyubov"), ("ты и я", "ty i ya")], None);
    check(&[("Її любов", "Yii liubov"), ("і ніч", "i nich")], None);
}

#[test]
fn nothing_to_do_for_latin_letters_and_scripts_we_do_not_know() {
    for line in ["Déjà vu, señor", "♪", "", "ฉันรักเธอ", "मैं तुमसे", "Σ'αγαπώ"] {
        assert!(!Scripts::of([line].into_iter()).any(), "{line}");
        assert_eq!(all(&[line], None), [""]);
    }
}

/// Checks lines beside what someone typed by ear.
fn hear(typed: &str, pairs: &[(&str, &str)]) {
    let lines = || pairs.iter().map(|p| p.0);
    let got = Scripts::of(lines()).romanize(lines(), Some(&dictionary()), Some(Sung::new(typed)));
    for (got, (line, want)) in got.iter().zip(pairs) { assert_eq!(got, want, "{line}") }
}

#[test]
fn kanji_are_read_the_way_someone_heard_them() {
    // Cut into other lines, and spelled another way.
    hear("sono kuse asu wo kiratte\nmou doushiyou mo nai\nasu yo asu yo mou konaide yo tte\nkono sora wo miageta\nashita no yoru ni\ndokomademo akanai tobira", &[
        ("明日を嫌って もう如何しようもない", "asu o kiratte mō dō shiyō mo nai"),
        ("「明日よ 明日よ もう来ないでよ！」って", "“asu yo asu yo mō konaide yo!” tte"),
        ("この宇宙を見上げた", "kono sora o miageta"),
        ("明日の夜に", "ashita no yoru ni"),
        ("3 明日の夜に", "3 ashita no yoru ni"),
        ("2 明日よ もう来ないで", "2 asu yo mō konaide"),
        ("どこまでも開かない扉", "doko made mo akanai tobira"),
    ]);
}

#[test]
fn what_nobody_heard_is_read_by_the_dictionary() {
    let ours = [("明日へ行こう", "ashita/asu e ikō"), ("君を見ていた", "kimi o mite ita")];
    hear("", &ours);
    hear("♪ 123", &ours);
    hear("kaze ga fuku machi de\nutatte ita no wa dare", &ours);
    // The end of the line before is no reading of 嗚呼, and numbers stay numbers.
    hear("aruiteku kedo\nnankai demo utau\nhyakko dekita yo", &[("嗚呼 何回でも歌う", "ā nankai demo utau"), ("100個できたよ", "100 ko dekita yo")]);
}

#[test]
fn ikaga_and_do() {
    check(&[("如何しようもない", "dō shiyō mo nai"), ("如何ですか", "ikaga desu ka")], Some(&dictionary()));
}
