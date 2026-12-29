//! Named screens for headless screenshots: `acomusic --snap out.png --scene results`.
//! The songs are a saved YouTube Music reply, so pictures don't depend on (or bother) its search.
//! Everything else goes through the same core calls as the app. The Mac's test builds can show them too,
//! see `scene` in drive.rs. Left out of shipped builds.

use crate::{App, Load, Page, Sheet, Side, core::{self, Change, Found, Kind, Link, Opened, Song, Source}, found::Visit, library::Inside, updates::{Newer, Step}};
#[cfg(feature = "dev")]
use std::io::Write;

fn songs() -> Vec<Song> {
    core::read_songs(include_str!("../fixtures/songs.json"))
}

/// A saved search, and a saved page, by its name in the file.
fn found(name: &str) -> Found { core::read_saved(include_str!("../fixtures/youtube.json"), name).0 }

fn page(name: &str) -> Opened { core::read_saved(include_str!("../fixtures/youtube.json"), name).1 }

/// Puts these on the search page.
fn show(s: &mut App, kind: Kind, found: Load<Found>) {
    if s.query.text.is_empty() { s.query = rune::TextEdit::new("nujabes") }
    s.asked = s.query.text.to_string();
    s.results[kind as usize].found = found;
}

/// The results of one tab.
fn tab(s: &mut App, kind: Kind, name: &str) {
    results(s);
    s.tab = kind;
    show(s, kind, Load::Ready(found(name)));
}

/// A page someone opened from the results.
fn visit(s: &mut App, name: &str, page: Load<Opened>) {
    results(s);
    open(s, name, page);
}

fn open(s: &mut App, name: &str, page: Load<Opened>) {
    let links = found("top").links;
    let link = match name {
        "artist" => Link { title: "Mac Miller".into(), info: "38.5M monthly audience".into(), art: self::page("artist").art, ..links[0].clone() },
        "releases" => Link { id: "MPADUC".into(), title: "Albums".into(), by: "Mac Miller".into(), ..Default::default() },
        "long" => Link { title: "BEST OF JAPANESE CITY POP AND JAZZ HIP HOP FOR LATE NIGHT STUDYING, CODING AND RELAXING (2009 - 2026) NEVER ENDING MIX".into(), by: "Someone whose name doesn't fit on one line of a phone either, sorry".into(), ..links[2].clone() },
        // Longer than one page.
        "list" => Link { id: "VLOLAK-songs".into(), title: "Top songs".into(), by: "Nujabes".into(), info: String::new(), art: self::page("list").art },
        _ => links[1].clone(),
    };
    s.go(Page::Found);
    s.visits.push(Visit { id: 1, link, page, more: Load::Idle });
}

/// An album of six songs, one of them with someone else.
fn small() -> Opened {
    let mut page = page("list");
    page.songs.truncate(6);
    let art = found("top").links[1].art.clone();
    for song in &mut page.songs { song.art = art.clone() }
    page.songs[3].artist = "Nujabes & Cise Starr".into();
    Opened { title: String::new(), by: String::new(), art: String::new(), next: None, total: 6, ..page }
}

/// What a test run gets instead of YouTube: `1.json` in the folder `ACOMUSIC_SEARCHES` for the first
/// search or page, `2.json` for the second. A reply says how long to wait for it in `wait_ms`. What was
/// asked is written next to it as `1.asked`. The best matches of a search are in `top.json`, a page is in a file with its
/// id, and the songs of a list from `next` on are in one with that, as those aren't asked for in a fixed order.
#[cfg(feature = "dev")]
pub fn saved_reply(req: &rune_json::Value) -> Option<String> {
    static ASKED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(1);
    let dir = std::env::var("ACOMUSIC_SEARCHES").ok()?;
    let words = |key: &str| req.get(key).and_then(|v| v.as_str()).map(str::to_owned);
    let name = match words("op")?.as_str() {
        "open" => words("id"),
        "rest" => words("next"),
        _ => words("kind").filter(|kind| kind == "top"),
    };
    let n = name.unwrap_or_else(|| ASKED.fetch_add(1, std::sync::atomic::Ordering::Relaxed).to_string());
    let _ = std::fs::write(format!("{dir}/{n}.asked"), rune_json::to_string(req).unwrap_or_default());
    Some(late(&format!("{dir}/{n}.json")))
}

/// The same for the lyrics of a song: `lyrics/ID.json`. Each time they are asked for adds a line to `lyrics/asked`.
#[cfg(feature = "dev")]
pub fn saved_lyrics(id: &str) -> Option<String> {
    let dir = std::env::var("ACOMUSIC_SEARCHES").ok()? + "/lyrics";
    if let Ok(mut asked) = std::fs::File::options().append(true).create(true).open(format!("{dir}/asked")) { let _ = writeln!(asked, "{id}"); }
    Some(late(&format!("{dir}/{id}.json")))
}

/// A saved reply, once its time is over.
#[cfg(feature = "dev")]
fn late(file: &str) -> String {
    let reply = std::fs::read_to_string(file).unwrap_or(r#"{"err":"nothing saved"}"#.into());
    let wait = rune_json::parse(&reply).ok().and_then(|d| d.root().get("wait_ms")?.as_u64()).unwrap_or(0);
    std::thread::sleep(std::time::Duration::from_millis(wait));
    reply
}

/// Three albums made the way a person would, once per data folder.
fn stocked(s: &mut App) {
    if !s.library.albums.is_empty() { return }
    let songs = songs();
    for (title, albums) in [("Modal Soul", ["Modal Soul", ""]), ("Champloo", ["samurai champloo music record departure", "samurai champloo music record impression"]), ("Late night", ["Spiritual State", "Child's Attraction / Yes"])] {
        s.change(Change::CreateAlbum(title.into()));
        let Some(id) = s.library.albums.last().map(|a| a.id) else { return };
        for song in songs.iter().filter(|x| albums.contains(&x.album.as_str())) {
            s.change(Change::AddSong(id, song.clone()));
        }
    }
    for song in songs.iter().take(7).rev() {
        s.change(Change::Play { songs: vec![song.clone()], at: 0 });
        let _ = core::played();
    }
}

fn results(s: &mut App) {
    stocked(s);
    s.query = rune::TextEdit::new("nujabes feather");
    show(s, Kind::Songs, Load::Ready(Found { songs: songs(), ..Default::default() }));
    show(s, Kind::Top, Load::Ready(found("top")));
}

fn playing(s: &mut App) {
    results(s);
    if let Some(id) = s.library.albums.first().map(|a| a.id) { s.change(Change::PlayList(Source::Album(id), 0)) }
}

/// The first album kept offline: two songs are there, the third is on its way.
fn saved(s: &mut App) {
    playing(s);
    let Some(a) = s.library.albums.first() else { return };
    s.change(Change::Keep(a.songs.clone()));
    s.library.saved.extend(s.library.kept.iter().take(2).map(|x| x.id.clone()));
    s.saver.now = s.library.kept.get(2).map(|x| (x.id.clone(), 0.43));
}

fn now(s: &mut App) {
    playing(s);
    s.open = true;
}

/// One song from the search page, so it is alone in the queue.
fn one_song(s: &mut App) {
    s.change(Change::Play { songs: vec![songs()[0].clone()], at: 0 });
    s.open = true;
}

fn lyrics(s: &mut App, source: fn(&Song) -> Result<core::Lyrics, core::Trouble>) {
    one_song(s);
    s.side = Side::Lyrics;
    s.words.source = source;
}

/// Made up, in the scripts the app writes in Latin letters, and one line that has nothing to add.
fn verses(lines: &[&str]) -> Result<core::Lyrics, core::Trouble> {
    Ok(core::Lyrics { synced: true, source: "LRCLIB".into(), lines: lines.iter().enumerate().map(|(i, l)| (i as u64 * 4000, (*l).into())).collect() })
}

fn japanese(_: &Song) -> Result<core::Lyrics, core::Trouble> {
    verses(&["今日は雨が降っている", "駅の前で君を待ってた", "「もうすぐ着くよ」って", "Oh, take your time", "二人で歩いた帰り道を", "まだ覚えているかな", "窓の向こうに光る街", "小さな声で歌おう", "明日になればきっと", "空も晴れるだろう"])
}

fn roman(s: &mut App, words: fn(&Song) -> Result<core::Lyrics, core::Trouble>, readings: fn() -> Result<acomusic_romanize::Readings, core::Trouble>) {
    // More than one song, all at once: changing it twice would count as skipping, and then lyrics wait.
    s.change(Change::Play { songs: songs(), at: 0 });
    (s.open, s.side, s.words.source) = (true, Side::Lyrics, words);
    s.roman.source = readings;
    s.roman.ear = |_, _| Ok("nihongo no uta\nasu ni nareba kitto\nsora mo hareru darou".into());
    s.roman.patience = std::time::Duration::ZERO;
    s.change(Change::Roman(true));
}

fn readings() -> Result<acomusic_romanize::Readings, core::Trouble> {
    acomusic_romanize::Readings::new(include_bytes!("../romanize/data/japanese-1.bin")).ok_or_else(|| "damaged".into())
}

fn tune(s: &mut App, semitones: i64, percent: i64) {
    now(s);
    s.side = Side::Tune;
    s.change(Change::Tune(core::Tune { semitones, percent }));
}

/// A folder with these songs. Nothing looks into it, so it stays that way.
fn folder(s: &mut App, title: &str, inside: Inside) {
    playing(s);
    let id = crate::local::id_of(title);
    s.change(Change::AddFolder(core::Folder { id, title: title.into(), place: concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/folder").into() }));
    s.folders.insert(id, inside);
    s.page = Page::Folder(id);
}

fn files() -> Vec<Song> {
    let mut songs = songs();
    // One without a cover and without an artist, as many files are.
    songs[2] = Song { title: "2024-05-12 rehearsal, second half (raw)".into(), artist: String::new(), art: String::new(), ..songs[2].clone() };
    // With real files behind them, so they play.
    let files = ["1 cbr.mp3", "2 vbr.mp3", "10 bare.mp3", "Disc/aac.m4a", "Disc/adts.aac", "Disc/flac.flac", "Disc/opus.opus", "Disc/vorbis.ogg", "Disc/deep/16.wav", "Disc/deep/24.aiff", "Disc/deep/float.wav"];
    songs.truncate(files.len());
    for (song, file) in songs.iter_mut().zip(files) { song.id = format!("file:{}/{file}", crate::local::id_of("Music")) }
    songs
}

fn newer() -> core::Update { core::Update { version: "9.9.9".into(), sha256: "aa".into(), news: true } }

fn update(s: &mut App, step: Step) {
    playing(s);
    s.go(Page::Settings);
    s.updates.newer = Some(Newer { update: newer(), step });
}

/// A loop around where the music is.
fn looped(s: &mut App, semitones: i64, percent: i64) {
    tune(s, semitones, percent);
    s.set_loop(Some(crate::ab::Loop { from: 62.0, to: Some(83.4) }));
}

const DOWN: &str = "can't reach YouTube";

pub const ALL: &[(&str, fn(&mut App))] = &[
    ("empty", |_| {}),
    ("recent", |s| for query in ["florin", "samurai champloo", "nujabes feather"] { s.change(Change::Searched(query.into())) }),
    ("recent-clear", |s| {
        for query in ["florin", "samurai champloo", "nujabes feather"] { s.change(Change::Searched(query.into())) }
        s.clearing = Some(std::time::Instant::now());
    }),
    ("busy", |s| for kind in [Kind::Songs, Kind::Top] { show(s, kind, Load::Busy) }),
    ("results", results),
    ("albums", |s| tab(s, Kind::Albums, "albums")),
    ("albums-busy", |s| {
        s.tab = Kind::Albums;
        show(s, Kind::Albums, Load::Busy);
    }),
    ("artists", |s| tab(s, Kind::Artists, "artists")),
    ("playlists", |s| tab(s, Kind::Playlists, "playlists")),
    ("playlists-none", |s| {
        s.tab = Kind::Playlists;
        show(s, Kind::Playlists, Load::Ready(Found::default()));
    }),
    ("videos", |s| tab(s, Kind::Videos, "videos")),
    ("visit", |s| visit(s, "list", Load::Ready(page("list")))),
    ("visit-busy", |s| visit(s, "album", Load::Busy)),
    ("visit-failed", |s| visit(s, "album", Load::Failed(DOWN.into()))),
    ("visit-empty", |s| visit(s, "album", Load::Ready(Opened::default()))),
    ("visit-long", |s| visit(s, "long", Load::Ready(small()))),
    ("visit-playing", |s| {
        visit(s, "album", Load::Ready(small()));
        s.play_visit(2, false);
    }),
    // Half of its songs are there.
    ("visit-saved", |s| {
        visit(s, "album", Load::Ready(small()));
        s.save_visit(true);
        s.library.saved.extend(s.library.kept.iter().take(3).map(|x| x.id.clone()));
        s.saver.now = s.library.kept.get(3).map(|x| (x.id.clone(), 0.43));
    }),
    ("visit-down", |s| {
        visit(s, "list", Load::Ready(page("list")));
        s.scrolled.insert(s.place(), 480.0);
    }),
    ("visit-here", |s| {
        visit(s, "album", Load::Ready(small()));
        s.save_visit(true);
        s.notice = None;
        s.library.saved.extend(s.library.kept.iter().map(|x| x.id.clone()));
    }),
    ("artist", |s| visit(s, "artist", Load::Ready(page("artist")))),
    ("artist-down", |s| {
        visit(s, "artist", Load::Ready(page("artist")));
        s.scrolled.insert(s.place(), 480.0);
    }),
    ("artist-busy", |s| visit(s, "artist", Load::Busy)),
    ("releases", |s| visit(s, "releases", Load::Ready(page("releases")))),
    ("library-saved", |s| {
        visit(s, "album", Load::Ready(small()));
        s.save_visit(true);
        s.change(Change::SaveArtist(found("top").links[0].clone()));
        s.go(Page::Library);
    }),
    ("album-saved", |s| {
        visit(s, "album", Load::Ready(small()));
        s.save_visit(false);
        s.open_saved();
    }),
    // Two lists of one name, and an album that some songs are missing from.
    ("library-alike", |s| {
        for (id, by) in [("VLa", "Nujabes"), ("VLb", "Mac Miller")] {
            let page = small();
            s.change(Change::SaveFound { list: Link { id: id.into(), title: "Top songs".into(), by: by.into(), art: page.songs[0].art.clone(), ..Default::default() }, songs: page.songs, next: None, keep: false });
        }
        results(s);
        s.go(Page::Library);
    }),
    ("album-cut", |s| {
        visit(s, "album", Load::Ready(Opened { next: Some("2".into()), ..small() }));
        s.save_visit(false);
        s.change(Change::CutOff("2".into()));
        s.open_saved();
    }),
    ("playing", playing),
    ("now", now),
    ("lyrics", |s| {
        now(s);
        s.side = Side::Lyrics;
    }),
    ("tune", |s| tune(s, 0, 100)),
    ("tune-on", |s| tune(s, 3, 125)),
    ("tune-type", |s| {
        tune(s, -3, 85);
        crate::tune::type_in(s, crate::tune::Field::Dial(crate::tune::Dial::Speed));
    }),
    ("tune-cover", |s| {
        tune(s, 3, 125);
        s.side = Side::Cover;
    }),
    ("tune-bar", |s| {
        tune(s, 3, 125);
        s.open = false;
    }),
    ("loop", |s| looped(s, 0, 100)),
    ("loop-tune", |s| looped(s, 3, 125)),
    ("loop-type", |s| {
        looped(s, 0, 100);
        crate::tune::type_in(s, crate::tune::Field::Loop(crate::ab::End::To));
    }),
    ("loop-cover", |s| {
        looped(s, 3, 125);
        s.side = Side::Cover;
    }),
    ("loop-bar", |s| {
        looped(s, 0, 100);
        s.open = false;
    }),
    ("queue", |s| {
        now(s);
        s.side = Side::Queue;
    }),
    ("library", |s| {
        playing(s);
        s.go(Page::Library);
    }),
    ("album", |s| {
        playing(s);
        if let Some(id) = s.library.albums.first().map(|a| a.id) { s.go(Page::Album(id)) }
    }),
    ("folder", |s| folder(s, "Music", Inside::with(files()))),
    ("folder-playing", |s| {
        folder(s, "Music", Inside::with(files()));
        s.play_folder(crate::local::id_of("Music"), 1, false);
    }),
    ("folder-now", |s| {
        folder(s, "Music", Inside::with(files()));
        s.play_folder(crate::local::id_of("Music"), 1, false);
        s.open = true;
    }),
    ("folder-remove", |s| {
        folder(s, "Music", Inside::with(files()));
        s.remove_pressed();
    }),
    ("folder-long", |s| folder(s, "Everything I recorded with the old phone between 2009 and 2016, unsorted", Inside::with(files().split_off(3)))),
    ("folder-busy", |s| folder(s, "Music", Inside { busy: true, ..Inside::default() })),
    ("folder-empty", |s| folder(s, "Music", Inside::with(vec![]))),
    ("folder-lost", |s| folder(s, "Music", Inside { lost: true, ..Inside::default() })),
    ("folder-library", |s| {
        folder(s, "Music", Inside::with(files()));
        saved(s);
        s.go(Page::Library);
    }),
    ("offline", |s| {
        saved(s);
        s.go(Page::Offline);
    }),
    ("export", |s| {
        playing(s);
        s.go(Page::Export);
        s.picked = s.library.albums.iter().take(2).map(|a| a.id).collect();
    }),
    ("offline-album", |s| {
        saved(s);
        if let Some(id) = s.library.albums.first().map(|a| a.id) { s.go(Page::Album(id)) }
    }),
    ("offline-library", |s| {
        saved(s);
        s.go(Page::Library);
    }),
    ("offline-now", |s| {
        saved(s);
        s.open = true;
    }),
    ("history", |s| {
        playing(s);
        s.go(Page::History);
    }),
    ("settings", |s| {
        playing(s);
        s.go(Page::Settings);
    }),
    ("settings-on", |s| {
        playing(s);
        s.change(Change::Discord(true));
        s.go(Page::Settings);
    }),
    ("update", |s| update(s, Step::Found)),
    ("update-coming", |s| update(s, Step::Coming(0.43))),
    ("update-placing", |s| update(s, Step::Placing)),
    ("update-ready", |s| update(s, Step::Ready)),
    ("update-failed", |s| update(s, Step::Failed("can't reach GitHub".into()))),
    ("update-page", |s| update(s, Step::Page)),
    ("update-news", |s| {
        playing(s);
        s.found_update(Some(newer()));
    }),
    ("add", |s| {
        playing(s);
        s.sheet = Sheet::AddTo(songs()[4].clone());
    }),
    ("message", |s| {
        playing(s);
        s.say("a message as long as they get, because a song's title comes first: can't reach YouTube".into());
    }),
    // What someone sees before there is anything to show, and when nothing comes back.
    ("first-library", |s| s.go(Page::Library)),
    ("first-album", |s| {
        s.change(Change::CreateAlbum("New album".into()));
        if let Some(id) = s.library.albums.first().map(|a| a.id) { s.go(Page::Album(id)) }
    }),
    ("first-offline", |s| s.go(Page::Offline)),
    ("first-history", |s| s.go(Page::History)),
    ("first-add", |s| {
        show(s, Kind::Songs, Load::Ready(Found { songs: songs(), ..Default::default() }));
        s.sheet = Sheet::AddTo(songs()[4].clone());
    }),
    ("search-none", |s| {
        s.query = rune::TextEdit::new("qwxzk");
        show(s, Kind::Songs, Load::Ready(Found::default()));
    }),
    ("search-failed", |s| {
        s.query = rune::TextEdit::new("nujabes");
        show(s, Kind::Songs, Load::Failed(DOWN.into()));
    }),
    ("history-none", |s| {
        playing(s);
        s.history_query = rune::TextEdit::new("qwxzk");
        s.go(Page::History);
    }),
    ("album-untitled", |s| {
        playing(s);
        if let Some(id) = s.library.albums.first().map(|a| a.id) { s.go(Page::Album(id)) }
        s.album_title = rune::TextEdit::new("");
    }),
    ("queue-one", |s| {
        one_song(s);
        s.side = Side::Queue;
    }),
    // The panel of the icon in the menu bar or the taskbar, taken with `WINDOW=tray`.
    ("tray-empty", |s| crate::tray::toggle(s)),
    ("tray", |s| {
        playing(s);
        s.seek(83.0);
        crate::tray::toggle(s);
    }),
    ("tray-long", |s| {
        s.change(Change::Play { songs: vec![Song {
            title: "A title that goes on for far longer than the small panel has room for".into(), artist: "Someone with a long name & someone else with one".into(),
            art: String::new(), ..songs()[0].clone()
        }], at: 0 });
        crate::tray::toggle(s);
    }),
    ("tray-failed", |s| {
        playing(s);
        s.playback.fail();
        s.say(DOWN.into());
        crate::tray::toggle(s);
    }),
    ("tray-long-message", |s| {
        playing(s);
        s.say("YouTube is turning this network away, try again later".into());
        crate::tray::toggle(s);
    }),
    ("roman-off", |s| lyrics(s, japanese)),
    ("roman", |s| roman(s, japanese, readings)),
    ("roman-korean", |s| roman(s, |_| verses(&["오늘은 비가 와요", "창문을 열고 너를 불러", "Baby, 괜찮아", "같이 걸었던 그 길에서", "내일은 맑을 거야"]), readings)),
    ("roman-chinese", |s| roman(s, |_| verses(&["今天下雨了", "我在車站等你", "你說快到了", "我們一起走回家的路", "明天會是晴天"]), readings)),
    ("roman-busy", |s| roman(s, japanese, || loop { std::thread::park() })),
    ("roman-failed", |s| roman(s, japanese, || Err(DOWN.into()))),
    ("lyrics-busy", |s| lyrics(s, |_| loop { std::thread::park() })),
    ("lyrics-none", |s| lyrics(s, |_| Ok(core::Lyrics::default()))),
    ("lyrics-failed", |s| lyrics(s, |_| Err(DOWN.into()))),
];
