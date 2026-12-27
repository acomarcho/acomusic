use super::{tests::app, *};
use crate::core::read_songs;
use rune::MediaKey;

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

/// Each key that can end the wait, also when the song before it failed. A play key has nothing to do then.
#[test]
fn one_key_ends_the_wait_for_more_songs() {
    let (mut s, _one) = app((1080.0, 760.0));
    for failed in [false, true] {
        if failed { s.playback.fail() }
        for key in [MediaKey::Pause, MediaKey::PlayPause] {
            s.waiting = true;
            assert_eq!((view::play_icon(&s).0, view::play_light(&s)), ("Pause", 0.5));
            assert!(s.media_key(MediaKey::Play) && s.waiting, "it is on already");
            assert!(s.media_key(key));
            assert!(!s.is_on(), "{key:?}, failed: {failed}");
        }
    }
    assert!(!s.media_key(MediaKey::FastForward), "nothing here winds");
}
