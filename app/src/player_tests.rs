//! The app on made-up systems, so what differs on a phone or on Windows is tested on any computer, without a sound.

use super::{tests::{arrives, stocked_on}, *};
use crate::platform::{Habits, News, Platform, Player};
use rune::PlayerState;
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct Seen { at: f64, plays: bool, told: Vec<(String, bool, f64)>, loaded: bool }

/// A system with these habits. Its player only does what it is told, and its time stands still.
struct MadeUp { habits: Habits, seen: Arc<Mutex<Seen>> }

impl Platform for MadeUp {
    fn player(&self, _: &Arc<sound::Reader>, _: News) -> Option<Box<dyn Player>> { Some(Box::new(Fake(self.seen.clone()))) }
    fn habits(&self) -> Habits { self.habits }
    fn speak(&self, _: Arc<tuned::Run>) {}
    fn show_playing(&self, now: &Playing) {
        let mut seen = self.seen.lock().unwrap();
        seen.loaded = now.loaded;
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
