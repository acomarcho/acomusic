//! The app on made-up systems, so what differs on a phone or on Windows is tested on any computer, without a sound.

use super::{tests::{arrives, stocked_on}, *};
use crate::{platform::{Friends, Habits, News, Platform, Player, discord::tests::{both, until}}, remote::Ask};
use rune::PlayerState;
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct Seen { at: f64, plays: bool, told: Vec<(String, bool, f64)>, loaded: bool, next: bool, repeat: Repeat, pace: f64, loops: bool, volume: f32 }

/// A system with these habits. Its player only does what it is told, and its time stands still.
struct MadeUp { habits: Habits, seen: Arc<Mutex<Seen>>, volume: bool, friends: Option<&'static dyn Friends> }

impl Platform for MadeUp {
    fn player(&self, _: &Arc<sound::Reader>, _: News) -> Option<Box<dyn Player>> { Some(Box::new(Fake(self.seen.clone()))) }
    fn habits(&self) -> Habits { self.habits }
    fn has_volume(&self) -> bool { self.volume }
    fn speak(&self, _: Arc<tuned::Run>) {}
    fn friends(&self) -> Option<&'static dyn Friends> { self.friends }
    fn show_playing(&self, now: &Playing) {
        let mut seen = self.seen.lock().unwrap();
        (seen.loaded, seen.next, seen.repeat, seen.pace, seen.loops) = (now.loaded, now.next, now.repeat, now.pace(), now.loops);
        seen.told.push((now.song.id.clone(), now.on, now.at));
    }
}

struct Fake(Arc<Mutex<Seen>>);

impl Player for Fake {
    fn play(&mut self) { self.0.lock().unwrap().plays = true }
    fn pause(&mut self) { self.0.lock().unwrap().plays = false }
    fn seek(&mut self, secs: f64) { self.0.lock().unwrap().at = secs }
    fn set_volume(&mut self, volume: f32) { self.0.lock().unwrap().volume = volume }
    fn time(&self) -> f64 { self.0.lock().unwrap().at }
    fn duration(&self) -> Option<f64> { Some(9.0) }
    fn state(&self) -> PlayerState { if self.time() >= 9.0 { PlayerState::Ended } else if self.is_playing() { PlayerState::Playing } else { PlayerState::Ready } }
    fn is_playing(&self) -> bool { self.0.lock().unwrap().plays }
}

/// An app on such a system, with a song that is all here and on.
fn on(habits: Habits) -> (App, tests::Alone, Arc<Mutex<Seen>>) { with(habits, None) }

fn with(habits: Habits, friends: Option<&'static dyn Friends>) -> (App, tests::Alone, Arc<Mutex<Seen>>) {
    let seen = Arc::new(Mutex::new(Seen::default()));
    let (mut s, one) = stocked_on(System(Box::leak(Box::new(MadeUp { habits, seen: seen.clone(), volume: true, friends }))));
    arrives(&mut s);
    s.toggle();
    (s, one, seen)
}

#[test]
fn a_system_that_cant_read_the_files_leaves_them_to_our_player() {
    for (reads_youtube, by) in [(true, "  system"), (false, "  ours")] {
        let (s, _one, seen) = on(Habits { reads_youtube, ..Habits::default() });
        assert_eq!(s.playback.by(), by);
        assert!(s.playback.is_playing());
        assert_eq!(seen.lock().unwrap().plays, reads_youtube);
    }
}

#[test]
fn the_system_is_told_once_about_each_change() {
    let (mut s, _one, seen) = on(Habits::default());
    let song = s.song().unwrap().id.clone();
    let told = |s: &mut App| {
        s.follow_sound();
        s.follow_sound();
        std::mem::take(&mut seen.lock().unwrap().told)
    };
    assert_eq!(told(&mut s), [(song.clone(), true, 0.0)]);
    s.seek(4.0);
    assert_eq!(told(&mut s), [(song.clone(), true, 4.0)]);
    s.toggle();
    assert_eq!(told(&mut s), [(song.clone(), false, 4.0)]);
    assert_eq!(told(&mut s), []);
    // A loop around where it is takes the music nowhere, and Discord has to know.
    for looped in [Some(ab::Loop { from: 3.0, to: None }), None] {
        s.set_loop(looped);
        assert_eq!(told(&mut s), [(song.clone(), false, 4.0)]);
        assert_eq!(seen.lock().unwrap().loops, looped.is_some());
    }
}

/// The system's buttons, and what the system is told right after, without a frame in between.
#[test]
fn what_the_system_asks_for_is_done_and_told_back() {
    let (mut s, _one, seen) = on(Habits::default());
    let songs = s.library.queue.clone();
    s.change(Change::Play { songs: songs[..2].to_vec(), at: 0 });
    arrives(&mut s);
    let mut ask = |ask: Ask| {
        s.obey(ask);
        let mut seen = seen.lock().unwrap();
        let told = std::mem::take(&mut seen.told).pop().map(|(id, on, at)| (songs.iter().position(|x| x.id == id).unwrap(), on, at));
        (told, seen.next, seen.repeat, seen.pace)
    };
    assert_eq!(ask(Ask::Play), (Some((0, true, 0.0)), true, Repeat::Off, 1.0));
    assert_eq!(ask(Ask::Play).0, None, "it plays already");
    assert_eq!(ask(Ask::To(5.0)).0, Some((0, true, 5.0)));
    assert_eq!(ask(Ask::By(-9.0)).0, Some((0, true, 0.0)));
    assert_eq!(ask(Ask::By(3.0)).0, Some((0, true, 3.0)));
    assert_eq!(ask(Ask::Pause), (Some((0, false, 3.0)), true, Repeat::Off, 0.0));
    assert_eq!(ask(Ask::PlayPause).0, Some((0, true, 3.0)));
    assert_eq!(ask(Ask::Stop).0, Some((0, false, 0.0)));
    // Past the end is the next song, which is the last one here.
    let (told, next, ..) = ask(Ask::By(60.0));
    assert!(told.is_some_and(|x| x.0 == 1) && !next);
    for (repeat, next) in [(Repeat::All, true), (Repeat::One, false), (Repeat::Off, false)] {
        let (told, is_next, is, _) = ask(Ask::TurnRepeat);
        assert!(told.is_some() && (is_next, is) == (next, repeat), "{repeat:?}");
    }
    assert_eq!(ask(Ask::Repeat(Repeat::All)).2, Repeat::All);
    assert_eq!(ask(Ask::Next).0.map(|x| x.0), Some(0));
    ask(Ask::Speed(1.25));
    assert_eq!(s.library.tune.percent, 125);
}

#[test]
fn waiting_for_the_rest_of_a_list_counts_as_on() {
    let (mut s, _one, seen) = on(Habits::default());
    let songs = s.library.queue.clone();
    let told = |s: &mut App| {
        s.follow_sound();
        std::mem::take(&mut seen.lock().unwrap().told).pop().map(|x| x.1)
    };
    let keys: [fn(&mut App); 2] = [App::toggle, App::pause];
    for key in keys {
        s.change(Change::PlayFound { id: "VLx".into(), songs: songs[..1].to_vec(), next: Some("2".into()), at: 0, mix: false });
        arrives(&mut s);
        told(&mut s);
        s.change(Change::Ended);
        assert!(s.waiting && !s.playback.is_on());
        s.set_loop(None);
        assert!(s.waiting, "the reset button has nothing to do with it");
        assert_eq!(told(&mut s), Some(true));
        assert_eq!(view::play_icon(&s).0, "Pause");
        // The song that is over doesn't start again.
        key(&mut s);
        assert!(!s.waiting && !s.playback.is_on());
        assert_eq!(told(&mut s), Some(false));
    }
}

#[test]
fn waiting_after_a_song_that_was_refused_counts_as_on_too() {
    let (mut s, _one, seen) = on(Habits::default());
    let songs = s.library.queue.clone();
    s.change(Change::PlayFound { id: "VLx".into(), songs: songs[1..2].to_vec(), next: Some("2".into()), at: 0, mix: false });
    s.stuck(core::Trouble { why: "no".into(), refused: true, full: false });
    assert!(s.waiting && s.playback.has_failed() && s.playback.is_empty());
    s.follow_sound();
    let mut seen = seen.lock().unwrap();
    // Windows shows "stopped" for a song that isn't loaded, and its key would ask for play.
    assert!(seen.loaded && seen.told.pop().is_some_and(|x| x.1));
}

#[test]
fn friends_on_discord_see_what_plays_while_that_is_switched_on() {
    let (there, discord) = both();
    let (mut s, _one, _) = with(Habits::default(), Some(Box::leak(Box::new(discord))));
    let title = s.song().unwrap().title.clone();
    s.follow_sound();
    std::thread::sleep(std::time::Duration::from_millis(1500));
    assert_eq!(there.seen().calls, 0);
    let shows = |what: &str| until(&there, 6, what, |seen| seen.profile.as_ref().is_some_and(|p| p.contains(&title)));
    let nothing = |what: &str| until(&there, 2, what, |seen| seen.profile.is_none());
    s.set(Change::Discord(true));
    shows("switched on");
    s.toggle();
    s.follow_sound();
    nothing("paused");
    s.toggle();
    s.follow_sound();
    shows("on again");
    s.set(Change::Discord(false));
    assert_eq!(nothing("switched off").clears.len(), 2);
}

/// Loops, on a system whose player reads the files and on one where ours plays everything.
fn on_each(f: impl Fn(App, Arc<Mutex<Seen>>)) {
    for reads_youtube in [true, false] {
        let (s, _one, seen) = on(Habits { reads_youtube, ..Habits::default() });
        f(s, seen);
    }
}

const PART: ab::Loop = ab::Loop { from: 2.0, to: Some(4.0) };

#[test]
fn a_loop_belongs_to_the_song_that_plays() {
    on_each(|mut s, _| {
        let ways: [(fn() -> Change, bool); 5] = [(|| Change::Next, false), (|| Change::Prev { position_ms: 9000 }, true), (|| Change::Jump(2), false), (|| Change::Prev { position_ms: 0 }, false), (|| Change::Jump(0), false)];
        for (way, stays) in ways {
            s.set_loop(Some(PART));
            s.change(way());
            assert_eq!(s.playback.looped(), stays.then_some(PART));
            arrives(&mut s);
            assert_eq!(s.playback.looped(), stays.then_some(PART));
        }
        // What doesn't begin a song leaves it alone.
        s.set_loop(Some(PART));
        s.change(Change::Repeat(Repeat::All));
        s.change(Change::Tune(crate::core::Tune { semitones: 2, percent: 80 }));
        s.seek(8.0);
        s.toggle();
        assert_eq!(s.playback.looped(), Some(PART));
    });
}

/// A file only the system's player reads, so that one has to do the loop too.
#[test]
fn a_loop_works_where_our_player_cant_help() {
    let (mut s, _one, seen) = on(Habits::default());
    let file = concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/songs.json");
    s.play_sound(sound::Sound::open(&core::Piece { file: file.into(), have: 1000, bytes: 1000 }).unwrap());
    s.change(Change::Repeat(Repeat::One));
    s.set_loop(Some(PART));
    let plays_to = |s: &mut App, at| {
        seen.lock().unwrap().at = at;
        s.follow_sound();
        assert_eq!((s.playback.by(), s.playback.is_playing(), s.playback.at_end()), ("  system".to_owned(), true, false));
        s.playback.time()
    };
    assert_eq!([3.9, 4.01, 4.3].map(|at| plays_to(&mut s, at)), [3.9, 2.0, 2.0]);
    // Someone who jumps past it hears the rest, and then the loop instead of the next song.
    s.seek(6.0);
    assert_eq!([7.0, 9.0].map(|at| plays_to(&mut s, at)), [7.0, 2.0]);
    s.set_loop(Some(ab::Loop { from: 5.0, to: None }));
    assert_eq!([8.9, 9.0].map(|at| plays_to(&mut s, at)), [8.9, 5.0]);
}

#[test]
fn a_new_loop_takes_the_music_along() {
    // Paused, so our player can't get there by itself either.
    on_each(|mut s, _| {
        s.toggle();
        for (at, looped, then) in [(7.0, PART, 2.0), (0.5, PART, 2.0), (3.0, PART, 3.0), (4.0, PART, 2.0), (8.0, ab::Loop { from: 5.0, to: None }, 8.0)] {
            s.set_loop(None);
            s.seek(at);
            s.set_loop(Some(looped));
            assert_eq!(s.playback.time(), then, "from {at}");
        }
        // Off, the music stays where it is.
        s.set_loop(None);
        assert!(s.playback.time() == 8.0 && s.playback.looped().is_none());
    });
}

#[test]
fn a_loop_set_while_the_song_loads_waits_for_it() {
    on_each(|mut s, _| {
        s.change(Change::Next);
        assert!(s.playback.is_loading() && !s.playback.has_sound());
        s.set_loop(Some(PART));
        assert_eq!(s.playback.time(), 2.0);
        assert_eq!(arrives(&mut s), "  ours");
        assert_eq!((s.playback.time(), s.playback.looped()), (2.0, Some(PART)));
    });
}

#[test]
fn ours_loops_and_hands_the_song_back_after() {
    let (mut s, _one, _) = on(Habits::default());
    s.toggle();
    assert_eq!(s.playback.by(), "  system");
    s.set_loop(Some(PART));
    assert_eq!(s.playback.by(), "  ours");
    s.set_loop(None);
    s.toggle();
    assert_eq!(s.playback.by(), "  system");
}

#[test]
fn the_systems_player_turns_back_until_ours_takes_over() {
    let (mut s, _one, seen) = on(Habits::default());
    s.set_loop(Some(PART));
    seen.lock().unwrap().at = 3.9;
    assert!(!s.playback.turn_back(&s.handle.clone()));
    seen.lock().unwrap().at = 4.01;
    s.follow_sound();
    assert_eq!((s.playback.time(), s.playback.by()), (2.0, "  ours".to_owned()));
}

#[test]
fn the_volume_multiplies_with_every_fade_and_stays_for_the_next_song() {
    let (mut s, _one, seen) = on(Habits::default());
    let told = || seen.lock().unwrap().volume;
    assert_eq!(told(), 1.0);
    s.playback.set_gain(0.25, &s.handle);
    // In small steps, or it clicks.
    let mut was = told();
    while !s.playback.glide() {
        assert!((0.0..0.11).contains(&(was - told())), "{was} to {}", told());
        was = told();
    }
    assert_eq!(told(), 0.25);
    s.change(Change::Next);
    arrives(&mut s);
    assert_eq!(told(), 0.25);
    s.playback.set_gain(0.0, &s.handle);
    s.change(Change::Next);
    arrives(&mut s);
    assert_eq!(told(), 0.0);
}

#[test]
fn a_phone_keeps_its_own_volume() {
    let (mut s, _one, seen) = on(Habits::default());
    s.change(Change::Volume(core::Volume { level: 10, muted: true }));
    let system = |has| System(Box::leak(Box::new(MadeUp { habits: Habits::default(), seen: seen.clone(), volume: has, friends: None })));
    for (has, volume) in [(true, 0.0), (false, 1.0)] {
        // Started again with the same data.
        let mut s = App::new(s.handle.clone(), system(has));
        let song = s.library.queue[0].clone();
        s.change(Change::Play { songs: vec![song], at: 0 });
        arrives(&mut s);
        assert_eq!(seen.lock().unwrap().volume, volume);
    }
}

/// A phone has no Discord to talk to, so that isn't in its settings.
#[test]
fn settings_are_only_about_what_the_system_has() {
    let (_there, discord) = both();
    for (friends, there) in [(None, false), (Some(&*Box::leak(Box::new(discord)) as &dyn Friends), true)] {
        let (mut s, _one, _) = with(Habits::default(), friends);
        s.go(Page::Settings);
        let mut rt = rune::Runtime::new(s, view::root, (390.0, 780.0), rune::Env::new(true, 2.0));
        for _ in 0..5 { rt.frame(1.0 / 60.0); }
        let names = rt.accessibility_json().to_string();
        assert!(names.contains("Check for updates"));
        assert_eq!(names.contains("Show on Discord"), there);
    }
}
