use super::{tests::app, *};
use crate::{core::read_songs, music::tests::stairs};

fn song() -> Song { read_songs(include_str!("../fixtures/songs.json")).remove(0) }

/// The song's sound arrived and `secs` of it were heard. Paused, because tests make no sound.
fn heard(s: &mut App, secs: f64) {
    if s.playback.is_loading() {
        s.playback.on = false;
        s.play_sound(stairs(|all| all).0);
    }
    s.seek(secs);
    s.follow_sound();
}

/// When each play in the history was, the last one first.
fn plays() -> Vec<u64> { core::history("").unwrap().iter().map(|p| p.at_ms).collect() }

/// Lets the next play have another time than the one before.
fn later() { std::thread::sleep(Duration::from_millis(20)) }

#[test]
fn a_song_resumed_after_a_restart_counts() {
    let (mut s, _one) = app((1080.0, 760.0));
    s.change(Change::Play { songs: vec![song()], at: 0 });
    heard(&mut s, 3.0);
    // Closed before it counted, and opened again on the same folder.
    let mut s = App::new(s.handle.clone(), s.system);
    s.follow_sound();
    s.seek(60.0);
    s.follow_sound();
    assert!(plays().is_empty(), "counted without a press of play");
    s.toggle();
    s.follow_sound();
    assert!(plays().is_empty(), "counted before the sound was here");
    s.seek(0.0);
    heard(&mut s, 3.0);
    assert!(plays().is_empty(), "counted after 3 seconds");
    heard(&mut s, 6.0);
    assert_eq!(plays().len(), 1);
}

#[test]
fn a_song_played_again_after_the_end_counts_again() {
    for back in [None, Some(2.0)] { play_again(back) }
}

/// Someone may move the line to `back` before pressing play.
fn play_again(back: Option<f64>) {
    let (mut s, _one) = app((1080.0, 760.0));
    s.change(Change::Play { songs: vec![song()], at: 0 });
    heard(&mut s, 6.0);
    let first = plays();
    later();
    s.playback.finish();
    s.change(Change::Ended);
    s.follow_sound();
    if let Some(back) = back { s.seek(back) }
    s.follow_sound();
    s.toggle();
    s.follow_sound();
    assert_eq!(plays(), first, "counted before it was heard again");
    heard(&mut s, 6.0);
    assert_eq!(plays().len(), 1, "the same song twice in a row is one row");
    assert!(plays() > first);
}

#[test]
fn jumping_back_and_pausing_dont_count_again() {
    let (mut s, _one) = app((1080.0, 760.0));
    s.change(Change::Play { songs: vec![song()], at: 0 });
    heard(&mut s, 6.0);
    let first = plays();
    assert_eq!(first.len(), 1);
    later();
    for back in [0.0, 2.0] {
        s.seek(back);
        s.follow_sound();
        s.toggle();
        s.follow_sound();
        heard(&mut s, 8.0);
    }
    assert_eq!(plays(), first);
}
