//! The app on made-up systems, so what differs on a phone or on Windows is tested on any computer, without a sound.

use super::{tests::{arrives, stocked_on}, *};
use crate::{discord::tests::{both, until}, platform::{Habits, News, Platform, Player}, remote::Ask};
use rune::PlayerState;
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct Seen { at: f64, plays: bool, told: Vec<(String, bool, f64)>, loaded: bool, next: bool, repeat: Repeat, pace: f64 }

/// A system with these habits. Its player only does what it is told, and its time stands still.
struct MadeUp { habits: Habits, seen: Arc<Mutex<Seen>> }

impl Platform for MadeUp {
    fn player(&self, _: &Arc<sound::Reader>, _: News) -> Option<Box<dyn Player>> { Some(Box::new(Fake(self.seen.clone()))) }
    fn habits(&self) -> Habits { self.habits }
    fn speak(&self, _: Arc<tuned::Run>) {}
    fn show_playing(&self, now: &Playing) {
        let mut seen = self.seen.lock().unwrap();
        (seen.loaded, seen.next, seen.repeat, seen.pace) = (now.loaded, now.next, now.repeat, now.pace());
        seen.told.push((now.song.id.clone(), now.on, now.at));
    }
}

struct Fake(Arc<Mutex<Seen>>);

impl Player for Fake {
    fn play(&mut self) { self.0.lock().unwrap().plays = true }
    fn pause(&mut self) { self.0.lock().unwrap().plays = false }
    fn seek(&mut self, secs: f64) { self.0.lock().unwrap().at = secs }
    fn set_volume(&mut self, _: f32) {}
    fn time(&self) -> f64 { self.0.lock().unwrap().at }
    fn duration(&self) -> Option<f64> { Some(9.0) }
    fn state(&self) -> PlayerState { if self.is_playing() { PlayerState::Playing } else { PlayerState::Ready } }
    fn is_playing(&self) -> bool { self.0.lock().unwrap().plays }
}

/// An app on such a system, with a song that is all here and on.
fn on(habits: Habits) -> (App, tests::Alone, Arc<Mutex<Seen>>) {
    let seen = Arc::new(Mutex::new(Seen::default()));
    let (mut s, one) = stocked_on(System(Box::leak(Box::new(MadeUp { habits, seen: seen.clone() }))));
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
fn music_goes_on_where_leaving_the_screen_pauses_it() {
    for stops_when_hidden in [true, false] {
        let (mut s, _one, seen) = on(Habits { stops_when_hidden, ..Habits::default() });
        s.follow_sound();
        seen.lock().unwrap().plays = false;
        s.follow_sound();
        assert_eq!(s.playback.is_playing(), stops_when_hidden);
        // A pause that someone asked for stays.
        if stops_when_hidden { s.toggle() }
        s.follow_sound();
        assert!(!s.playback.is_playing());
    }
}

#[test]
fn a_song_that_hangs_before_its_end_makes_room_for_the_next() {
    for hangs in [true, false] {
        let (mut s, _one, _) = on(Habits { hangs, ..Habits::default() });
        let first = s.song().unwrap().id.clone();
        s.seek(8.5);
        s.follow_sound();
        std::thread::sleep(Duration::from_millis(2100));
        s.follow_sound();
        assert_eq!(s.song().unwrap().id != first, hangs);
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
    assert_eq!(told(&mut s), [(song, false, 4.0)]);
    assert_eq!(told(&mut s), []);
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
    let (mut s, _one, _) = on(Habits::default());
    let (there, discord) = both();
    s.discord = discord;
    let title = s.song().unwrap().title.clone();
    s.follow_sound();
    std::thread::sleep(std::time::Duration::from_millis(1500));
    assert_eq!(there.seen().calls, 0);
    let shows = |what: &str| until(&there, 6, what, |seen| seen.profile.as_ref().is_some_and(|p| p.contains(&title)));
    let nothing = |what: &str| until(&there, 2, what, |seen| seen.profile.is_none());
    s.set_discord(true);
    shows("switched on");
    s.toggle();
    s.follow_sound();
    nothing("paused");
    s.toggle();
    s.follow_sound();
    shows("on again");
    s.set_discord(false);
    assert_eq!(nothing("switched off").clears.len(), 2);
}
