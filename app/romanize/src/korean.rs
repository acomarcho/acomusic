//! Korean by the rules of the Revised Romanization, which write what is heard: 같이 is "gachi", 한국말 is "hangungmal".

const FIRST: [&str; 19] = ["g", "kk", "n", "d", "tt", "r", "m", "b", "pp", "s", "ss", "", "j", "jj", "ch", "k", "t", "p", "h"];
const VOWEL: [&str; 21] = ["a", "ae", "ya", "yae", "eo", "e", "yeo", "ye", "o", "wa", "wae", "oe", "yo", "u", "wo", "we", "wi", "yu", "eu", "ui", "i"];
/// The consonants a syllable can end in, as one or two of those it can begin with. The second moves on to a vowel.
const LAST: [(usize, usize); 28] = [
    (N, N), (G, N), (GG, N), (G, S), (NN, N), (NN, J), (NN, H), (D, N), (R, N), (R, G), (R, M), (R, B), (R, S), (R, T),
    (R, P), (R, H), (M, N), (B, N), (B, S), (S, N), (SS, N), (NG, N), (J, N), (CH, N), (K, N), (T, N), (P, N), (H, N),
];
const G: usize = 0;
const GG: usize = 1;
const NN: usize = 2;
const D: usize = 3;
const R: usize = 5;
const M: usize = 6;
const B: usize = 7;
const S: usize = 9;
const SS: usize = 10;
/// No sound. At the end of a syllable the same letter is "ng".
const N: usize = 11;
const J: usize = 12;
const CH: usize = 14;
const K: usize = 15;
const T: usize = 16;
const P: usize = 17;
const H: usize = 18;
const NG: usize = 19;

/// One word of hangul.
pub fn read(word: &str) -> String {
    let mut all: Vec<[usize; 4]> = word.chars().map(|c| {
        let i = c as usize - 0xac00;
        let (a, b) = LAST[i % 28];
        [i / 588, i / 28 % 21, a, b]
    }).collect();
    let mut out = String::new();
    for i in 0..all.len() {
        let [first, vowel, a, b] = all[i];
        let mut last = a;
        if let Some(next) = all.get_mut(i + 1) { last = meet((a, b), next) }
        out += FIRST[first];
        out += VOWEL[vowel];
        out += match last {
            N => "", G | GG | K => "k", NN => "n", R => "l", M => "m", B | P => "p", NG => "ng",
            // Every other one stops at the teeth.
            _ => "t",
        };
        // "ll", never "lr".
        if last == R && let Some(next) = all.get_mut(i + 1) && next[0] == R { out += "l"; next[0] = N }
    }
    out
}

/// What is heard where a syllable meets the next one. Changes how that one begins, and gives how this one ends.
fn meet((a, b): (usize, usize), next: &mut [usize; 4]) -> usize {
    let (first, i) = (next[0], next[1] == 20);
    if first == N {
        // Its last consonant moves over. 같이 and 굳이 soften.
        let (stays, moves) = if b == N { (N, a) } else { (a, b) };
        if moves == NG { return NG }
        if moves == N { return N }
        if moves == H {
            if stays != N { next[0] = stays }
            return N;
        }
        next[0] = match moves { D if i => J, T if i => CH, _ => moves };
        return stays;
    }
    let breath = |c| match c { G => K, D => T, J => CH, B => P, c => c };
    if a == H || b == H {
        let stays = if b == H { a } else { N };
        next[0] = breath(first);
        return if stays == N && first == NN { NN } else { stays };
    }
    let stop = match (a, b) { (R, G) if first != G => G, (R, M) => M, (R, P) => B, _ => a };
    let stop = match stop { G | GG | K => G, B | P => B, NN | R | M | NG | N => stop, _ => D };
    if first == H && matches!(stop, G | B | D) {
        next[0] = if a == J || b == J { CH } else { breath(stop) };
        return N;
    }
    if first == R {
        if stop == NN { return R }
        if matches!(stop, G | B | D | M | NG) { next[0] = NN }
    }
    if first == NN && stop == R { next[0] = R }
    match (stop, next[0]) { (G, NN | M) => NG, (D, NN | M) => NN, (B, NN | M) => M, _ => stop }
}
