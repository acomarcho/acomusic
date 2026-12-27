use super::{standin::{Seen, Standin}, *};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

/// A place no other test uses. Short, as a socket's path must be.
fn place() -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let name = format!("acomusic-{}-{}", std::process::id(), NEXT.fetch_add(1, Relaxed));
    if cfg!(windows) { format!(r"\\.\pipe\{name}").into() } else { std::env::temp_dir().join(name) }
}

/// Discord, and an app that knows where it is.
pub fn both() -> (Standin, Discord) {
    let place = place();
    (Standin::start(place.clone(), false), at(place))
}

fn at(place: PathBuf) -> Discord { Discord::at(move || vec![place.clone()]) }

fn song(title: &str) -> Song {
    Song {
        id: "0_M2JX-Olv8".into(), title: title.into(), artist: "Nujabes".into(), album: "Modal Soul".into(), secs: 175,
        art: "https://lh3.googleusercontent.com/a=w544-h544-l90-rj".into(),
    }
}

/// The song `at` seconds in, at normal speed and out loud.
pub fn playing(song: &Song, at: f64) -> Playing<'_> {
    Playing { song, cover: String::new(), loaded: true, on: true, loading: false, at, length: 175.0, speed: 1.0, next: false, repeat: Default::default(), loops: false }
}

/// Waits until `right` is true about what Discord saw.
pub fn until(discord: &Standin, secs: u64, what: &str, right: impl Fn(&Seen) -> bool) -> Seen {
    let end = Instant::now() + Duration::from_secs(secs);
    loop {
        let seen = discord.seen();
        if right(&seen) { return seen }
        assert!(Instant::now() < end, "{what}: {:?}, refused {:?}, {} calls", seen.profile, seen.refused, seen.calls);
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn shows(seen: &Seen, title: &str) -> bool { seen.profile.as_ref().is_some_and(|p| p.contains(title)) }

/// When the bar begins and ends.
fn times(seen: &Seen) -> (i64, i64) {
    // The rest of the message follows the activity.
    let text = seen.profile.as_ref().unwrap();
    let number = |key: &str| text.split(key).nth(1).unwrap().chars().take_while(char::is_ascii_digit).collect::<String>().parse().unwrap();
    (number("\"start\":"), number("\"end\":"))
}

fn clock() -> i64 { SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as i64 }

/// The message in Discord's own description of the protocol.
#[test]
fn messages_look_as_discord_describes_them() {
    let hello = br#"{"v":1,"client_id":"192741864418312192"}"#;
    let bytes = frame(HELLO, hello);
    assert_eq!(bytes[..8], [0, 0, 0, 0, 40, 0, 0, 0]);
    // They may come in parts, or several at once.
    let mut got = vec![];
    for part in bytes.chunks(7) {
        assert_eq!(message(&mut got).unwrap(), None);
        got.extend(part);
    }
    got.extend(frame(PING, b""));
    assert_eq!(message(&mut got).unwrap(), Some((HELLO, hello.to_vec())));
    assert_eq!(message(&mut got).unwrap(), Some((PING, vec![])));
    assert!(got.is_empty());
    assert!(message(&mut vec![255; 8]).is_err(), "too long to be one");
}

#[test]
fn friends_see_what_is_known_and_nothing_else() {
    let full = song("Feather");
    let json = |song: &Song| rune_json::to_string(&Activity { song: song.clone(), times: Some((1000, 176_000)) }.json()).unwrap();
    for part in [
        r#""type":2"#, r#""details":"Feather""#, r#""state":"Nujabes""#, r#""start":1000"#, r#""end":176000"#, r#""large_text":"Modal Soul""#,
        r#""large_image":"https://lh3.googleusercontent.com/a=w544-h544-l90-rj""#, r#""details_url":"https://music.youtube.com/watch?v=0_M2JX-Olv8""#,
    ] { assert!(json(&full).contains(part), "{part} in {}", json(&full)) }
    // A file of someone's own.
    let own = json(&Song { id: "file:81/a/b.mp3".into(), art: "file:81/a/b.mp3".into(), artist: String::new(), ..full });
    for part in ["file", "http", "assets", "state\":"] { assert!(!own.contains(part), "{part} in {own}") }
}

#[test]
fn texts_have_a_length_that_discord_takes() {
    for (words, length) in [("", 2), ("4", 2), ("愛", 2), ("ok", 2), (&"a".repeat(128), 128), (&"a".repeat(129), 128), (&"🎵".repeat(70), 127)] {
        assert_eq!(fit(words).encode_utf16().count(), length, "{words}");
    }
    assert_eq!(fit("Feather"), "Feather");
}

#[test]
fn the_bar_runs_as_fast_as_the_song() {
    let song = song("Feather");
    let of = |now: Playing| Activity::of(&now).unwrap().times;
    let (start, end) = of(Playing { speed: 2.0, ..playing(&song, 50.0) }).unwrap();
    assert!((clock() - 25_000 - start).abs() < 500 && end - start == 87_500, "{start} {end}");
    assert_eq!(of(Playing { loading: true, ..playing(&song, 50.0) }), None, "it stands still");
    assert_eq!(of(Playing { length: 0.0, ..playing(&song, 0.0) }), None);
    assert!(Activity::of(&Playing { on: false, ..playing(&song, 50.0) }).is_none());
}

#[test]
fn it_follows_the_music_and_leaves_nothing_behind() {
    let (discord, app) = both();
    let (one, two) = (song("Feather"), song("Reflection Eternal"));
    app.show(Some(&playing(&one, 10.0)));
    let seen = until(&discord, 3, "a song starts", |s| shows(s, "Feather"));
    assert!((clock() - 10_000 - times(&seen).0).abs() < 3500);

    // Told again without news, as happens all the time.
    let began = times(&seen).0;
    for _ in 0..3 { app.show(Some(&playing(&one, (clock() - began) as f64 / 1000.0))) }
    app.show(Some(&playing(&one, 100.0)));
    let seen = until(&discord, 6, "a jump", |s| times(s).0 < began - 50_000);
    assert_eq!(seen.updates.len(), 2);

    app.show(Some(&playing(&two, 0.0)));
    until(&discord, 6, "another song", |s| shows(s, "Reflection"));

    // A pause doesn't wait for its turn.
    app.show(Some(&Playing { on: false, ..playing(&two, 5.0) }));
    until(&discord, 1, "a pause", |s| s.profile.is_none());
    app.show(Some(&playing(&two, 5.0)));
    let seen = until(&discord, 14, "it goes on", |s| shows(s, "Reflection"));
    assert_eq!((seen.calls, seen.refused.len()), (2, 0));
    app.show(None);
    let seen = until(&discord, 1, "the end", |s| s.profile.is_none());
    assert_eq!((seen.updates.len(), seen.clears.len()), (4, 2));
}

#[test]
fn skipping_shows_only_the_last_song_and_keeps_to_the_limit() {
    let (discord, app) = both();
    let songs: Vec<Song> = (0..40).map(|n| song(&format!("Song {n}."))).collect();
    for song in &songs[..10] {
        app.show(Some(&playing(song, 0.0)));
        std::thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(until(&discord, 3, "ten skips", |s| shows(s, "Song 9.")).updates.len(), 1);
    // Someone who listens to each for a moment.
    for song in &songs[10..] {
        app.show(Some(&playing(song, 0.0)));
        std::thread::sleep(Duration::from_millis(1300));
        if discord.seen().updates.len() >= 3 { break }
    }
    app.show(Some(&playing(&songs[0], 0.0)));
    let seen = until(&discord, 6, "the last one wins", |s| shows(s, "Song 0."));
    assert!(seen.updates.len() >= 4);
    for two in seen.updates.windows(2) { assert!(two[1] - two[0] >= Duration::from_millis(4950), "{:?}", two[1] - two[0]) }
}

/// Twelve seconds of a loop this long, the next song, and there a loop that goes off again. The app tells of every turn,
/// for the controls of the system.
fn loops_in(secs: u64) {
    let (discord, app) = both();
    let (one, two) = (song("Feather"), song("Luv(sic)"));
    let has_times = |s: &Seen| s.profile.as_ref().is_some_and(|p| p.contains("timestamps"));
    app.show(Some(&playing(&one, 60.0)));
    until(&discord, 3, "a song", has_times);
    for _ in 0..12 / secs {
        app.show(Some(&Playing { loops: true, ..playing(&one, 60.0) }));
        std::thread::sleep(Duration::from_secs(secs));
    }
    let seen = discord.seen();
    assert!(seen.updates.len() == 2 && shows(&seen, "Feather") && !has_times(&seen), "{} updates", seen.updates.len());
    app.show(Some(&playing(&two, 0.0)));
    until(&discord, 3, "the next song without a wait", |s| shows(s, "Luv(sic)") && has_times(s));
    app.show(Some(&Playing { loops: true, ..playing(&two, 60.0) }));
    until(&discord, 6, "a loop goes on", |s| !has_times(s));
    app.show(Some(&playing(&two, 60.0)));
    let seen = until(&discord, 6, "a loop goes off", has_times);
    assert!(seen.updates.len() == 5 && !seen.too_fast());
}

#[test]
fn a_loop_of_one_second_is_one_message() { loops_in(1) }

#[test]
fn a_loop_of_three_seconds_is_one_message() { loops_in(3) }

#[test]
fn many_pauses_keep_to_the_limit_and_each_one_counts() {
    let (discord, app) = both();
    let one = song("Feather");
    let began = Instant::now();
    while began.elapsed() < Duration::from_secs(24) {
        app.show(Some(&playing(&one, 0.0)));
        std::thread::sleep(Duration::from_millis(1300));
        app.show(None);
        until(&discord, 1, "a pause", |s| s.profile.is_none());
    }
    let seen = discord.seen();
    assert!(seen.updates.len() >= 3 && seen.clears.len() == seen.updates.len(), "{} and {}", seen.updates.len(), seen.clears.len());
    assert!(!seen.too_fast() && seen.refused.is_empty());
}

#[test]
fn discord_may_come_late_and_start_again() {
    let place = place();
    let (app, one) = (at(place.clone()), song("Feather"));
    let began = Instant::now();
    for _ in 0..1000 { app.show(Some(&playing(&one, 0.0))) }
    assert!(began.elapsed() < Duration::from_millis(100), "the app waited");
    std::thread::sleep(Duration::from_secs(2));
    let discord = Standin::start(place.clone(), false);
    until(&discord, 4, "started later", |s| shows(s, "Feather"));
    drop(discord);
    let discord = Standin::start(place, false);
    let seen = until(&discord, 12, "started again", |s| shows(s, "Feather"));
    assert_eq!(seen.updates.len(), 1);
}

#[test]
fn one_that_never_answers_is_left_alone() {
    let place = place();
    let (discord, app) = (Standin::start(place.clone(), true), at(place));
    app.show(Some(&playing(&song("Feather"), 0.0)));
    until(&discord, 3, "a call", |s| s.calls == 1);
    std::thread::sleep(Duration::from_secs(8));
    let seen = discord.seen();
    // It hangs up after 5 s, and doesn't call again and again.
    assert!((1..=2).contains(&seen.calls) && seen.updates.is_empty(), "{} calls", seen.calls);
}

/// Discord goes on showing the song before one that it refuses.
#[test]
fn a_song_that_discord_refuses_takes_the_last_one_away() {
    let (discord, app) = both();
    app.show(Some(&playing(&song("Feather"), 0.0)));
    assert_eq!(until(&discord, 3, "a song", |s| shows(s, "Feather") && s.pongs > 0).pongs, 1);
    app.show(Some(&playing(&Song { art: format!("https://{}", "a".repeat(300)), ..song("Aruarian Dance") }, 0.0)));
    let seen = until(&discord, 12, "nothing in view", |s| !s.refused.is_empty() && s.profile.is_none());
    assert!(seen.updates.len() <= 3);
    app.show(Some(&playing(&song("Luv(sic)"), 0.0)));
    until(&discord, 12, "the next one", |s| shows(s, "Luv(sic)"));
}

#[test]
fn nothing_is_said_while_nothing_plays() {
    let (discord, app) = both();
    let one = song("Feather");
    app.show(None);
    app.show(Some(&Playing { on: false, ..playing(&one, 0.0) }));
    // On for a moment, too short to tell anyone.
    app.show(Some(&playing(&one, 0.0)));
    app.show(None);
    std::thread::sleep(Duration::from_secs(2));
    assert_eq!(discord.seen().calls, 0);
}

#[cfg(unix)]
#[test]
fn discord_is_found_where_each_kind_of_it_listens() {
    let own = place();
    for app in ["app/com.discordapp.Discord", ".flatpak/dev.vencord.Vesktop/xdg-run", "snap.discord", "other"] { std::fs::create_dir_all(own.join(app)).unwrap() }
    let all = usual_places(|name| match name { "XDG_RUNTIME_DIR" => Some(own.clone().into()), "TMPDIR" => Some("/var/tmp".into()), _ => None });
    std::fs::remove_dir_all(&own).unwrap();
    assert_eq!(all[..2], [own.join("discord-ipc-0"), own.join("discord-ipc-1")]);
    for file in ["app/com.discordapp.Discord/discord-ipc-0", ".flatpak/dev.vencord.Vesktop/xdg-run/discord-ipc-9", "snap.discord/discord-ipc-0"] {
        assert!(all.contains(&own.join(file)), "{file}");
    }
    for file in ["/var/tmp/discord-ipc-0", "/tmp/discord-ipc-0"] { assert!(all.contains(&file.into()), "{file}") }
    assert!(!all.contains(&own.join("other/discord-ipc-0")));
}
