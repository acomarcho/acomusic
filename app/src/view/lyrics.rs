//! The lyrics beside the player: a line to press for each that is sung, in Latin letters too when someone wants that, and
//! who they are from.

use super::*;
use crate::roman;

pub fn lyrics(s: &App, f: &Frame) -> El {
    let (song, lines) = match (s.song(), s.lyrics()) {
        (Some(song), Some(Ok(l))) if !l.lines.is_empty() => (song, l),
        (_, None) => return col().w_full().grow(1.0).min_h(0.0).clip_y().pt(S).gap(L + S)
            .children((0..8).map(|i| bar(f, 160.0 + (i * 53 % 120) as f32))),
        (_, Some(Err(t))) => return retry(f, &icons::LYRICS, &t.why, |s| s.words.retry()),
        _ => return blank(f.t, &icons::LYRICS, "No lyrics for this song", "", None),
    };
    let now = s.line();
    let latin = if s.library.roman { s.roman.lines(song) } else { &[] };
    // Its own key per song, or the next one's open where this one's were scrolled to.
    let list = scroll(&format!("lyrics-{}", song.id)).gap(M).children(lines.lines.iter().enumerate().map(|(i, (ms, words))| {
        let at = *ms as f64 / 1000.0;
        let lit = !lines.synced || now == Some(i);
        let line = text(words.clone()).font(TITLE).wrap().w_full().color(if lit { f.t.text } else { f.t.faint });
        let line = match latin.get(i).filter(|l| !l.is_empty()) {
            Some(latin) => col().w_full().gap(S / 2.0).child(line)
                .child(text(latin.clone()).font(BODY).wrap().w_full().color(if lit { f.t.dim } else { f.t.faint })),
            None => line,
        }.key(format!("line-{i}"));
        if lines.synced { line.on_press(move |s: &mut App| s.seek(at)) } else { line }
    }));
    let readings = (s.library.roman && s.roman.heard(song)).then(|| "Readings from VocaDB".to_owned());
    let credits: Vec<String> = (!lines.source.is_empty()).then(|| format!("Lyrics from {}", lines.source)).into_iter().chain(readings).collect();
    let list = if credits.is_empty() { list } else {
        list.child(text(credits.join(". ")).key("credit").font(SMALL).color(f.t.dim).wrap().w_full().pt(S))
    };
    let page = col().w_full().grow(1.0).min_h(0.0);
    if roman::scripts(lines).any() { page.child(switch(s, f, song)).child(list) } else { page.child(list) }
}

/// Turns the Latin letters on and off, for every song. Beside it is why some are not there.
fn switch(s: &App, f: &Frame, song: &Song) -> El {
    let on = s.library.roman;
    let trouble = s.roman.trouble(song).filter(|_| on);
    let why = match trouble {
        Some(t) if t.full => "No space left for the Japanese dictionary",
        Some(_) => "Couldn't get the Japanese dictionary",
        None if s.roman.slow => "Getting a Japanese dictionary, just once",
        None => "",
    };
    row().w_full().justify_end().center_y()
        .children((!why.is_empty()).then(|| text(why).key("roman-why").font(SMALL).color(f.t.dim).wrap().shrink().min_w(0.0).pr(S)))
        .children(trouble.map(|_| button(f.t, "roman-retry", "Try again", &icons::RETRY, false).on_press(|s: &mut App| s.roman.retry())))
        .child(toggle(f.t, "roman", "Latin letters", &icons::ROMAN, on).mr(-EDGE).on_press(move |s: &mut App| {
            s.change(Change::Roman(!on));
            s.roman.retry();
            // The lines move, so go to the one being sung again.
            s.tick.1 = None;
        }))
}
