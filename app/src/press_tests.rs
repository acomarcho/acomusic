use super::{tests::app, *};
use crate::core::read_songs;

/// Every press of play ends the time in which YouTube isn't asked. What happens by itself doesn't.
#[test]
fn a_press_of_play_asks_youtube_again() {
    let (mut s, _one) = app((1080.0, 760.0));
    let songs = read_songs(include_str!("../fixtures/songs.json"));
    let songs_folder = core::cover_file(&songs[0].id);
    let away = songs_folder.ancestors().nth(2).unwrap().join("away");
    let blocked = || std::fs::write(&away, r#"{"times":5,"until_ms":0}"#).unwrap();
    s.change(Change::Play { songs, at: 0 });

    // After a restart nothing is loaded.
    let mut s = App::new(s.handle.clone(), s.system);
    blocked();
    s.follow_sound();
    assert!(away.exists());
    s.toggle();
    assert!(!away.exists(), "the first press after a restart");

    blocked();
    s.toggle();
    assert!(away.exists(), "a pause");
    s.toggle();
    assert!(!away.exists(), "a press while the song waits");

    s.playback.fail();
    assert!(s.playback.has_failed());
    blocked();
    s.toggle();
    assert!(!away.exists(), "a press after the song failed");

    blocked();
    s.change(Change::Next);
    assert!(away.exists(), "the next song");
}

/// Music that waits for the rest of its list isn't on, but a pause still means that it shouldn't start.
#[test]
fn a_pause_key_ends_the_wait_for_more_songs() {
    let (mut s, _one) = app((1080.0, 760.0));
    s.waiting = true;
    assert_eq!(view::play_light(&s), 0.5);
    assert!(!s.playback.is_on() && s.media_key(MediaKey::Pause));
    assert!(!s.waiting && !s.playback.is_on());
    assert!(!s.media_key(MediaKey::Stop), "nothing here stops");
}
