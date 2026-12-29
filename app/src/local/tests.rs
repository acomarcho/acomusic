use super::*;
use crate::{App, Page, core::Change, library::Inside, platform::{Friends, Habits, News, Platform, Player, discord::tests::{both, playing, until}}, sound::Reader, tests::{Alone, app_on}, tuned::Run};
use std::{sync::Mutex, time::{Duration, Instant}};

/// A system whose folders are made up: files under other names than their keys, as on Android, and a list that changes.
struct MadeUp { files: Mutex<Option<Vec<Entry>>>, opened: Mutex<Vec<String>>, forgotten: Mutex<Vec<String>> }

impl Platform for MadeUp {
    fn player(&self, _: &Arc<Reader>, _: News) -> Option<Box<dyn Player>> { None }
    fn habits(&self) -> Habits { Habits { more_kinds: &["wma"], ..Habits::default() } }
    fn speak(&self, _: Arc<Run>) {}
}

/// The disk of the made-up system. Only one test has an app at a time.
static NOW: Mutex<Option<&'static MadeUp>> = Mutex::new(None);
struct Shelf;

fn now() -> &'static MadeUp { NOW.lock().unwrap().unwrap() }

impl Disk for Shelf {
    fn pick(&self, app: &mut App, _: &mut Tx) { app.add_folder("tree", "Phone music") }
    fn list(&self, place: &str) -> io::Result<Vec<Entry>> {
        assert_eq!(place, "tree");
        now().files.lock().unwrap().clone().ok_or_else(|| io::ErrorKind::NotFound.into())
    }
    fn open(&self, _: &str, key: &str) -> io::Result<fs::File> {
        now().opened.lock().unwrap().push(key.into());
        fs::File::open(fixtures().join(key.rsplit_once(':').unwrap().1))
    }
    fn forget(&self, place: &str) { now().forgotten.lock().unwrap().push(place.into()) }
}

struct WithShelf(&'static MadeUp);

impl Platform for WithShelf {
    fn player(&self, reader: &Arc<Reader>, news: News) -> Option<Box<dyn Player>> { self.0.player(reader, news) }
    fn habits(&self) -> Habits { self.0.habits() }
    fn speak(&self, run: Arc<Run>) { self.0.speak(run) }
    fn disk(&self) -> &'static dyn Disk { &Shelf }
}

fn fixtures() -> PathBuf { Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/folder") }

/// A file of the fixtures, under this name.
fn entry(file: &str, name: &str) -> Entry { Entry { key: format!("doc:{file}"), name: name.into(), bytes: 1, changed: 5 } }

fn made_up(files: &[(&str, &str)]) -> (System, &'static MadeUp) {
    let it: &'static MadeUp = Box::leak(Box::new(MadeUp { files: Mutex::new(Some(files.iter().map(|(f, n)| entry(f, n)).collect())), opened: Mutex::default(), forgotten: Mutex::default() }));
    (System(Box::leak(Box::new(WithShelf(it)))), it)
}

/// An app with the made-up folder in its library.
fn opened(files: &[(&str, &str)]) -> (App, Alone, u64, &'static MadeUp) {
    let (system, it) = made_up(files);
    let (mut s, one) = app_on(system, (1080.0, 760.0));
    *NOW.lock().unwrap() = Some(it);
    s.folders.insert(id_of("tree"), Inside { busy: true, ..Inside::default() });
    s.add_folder("tree", "Phone music");
    let Page::Folder(id) = s.page else { panic!("the folder didn't open") };
    looked(&mut s, id);
    (s, one, id, it)
}

/// Looks into the folder the way the app's thread does, but here and now. That thread doesn't start while one looks.
fn looked(s: &mut App, id: u64) {
    let folder = s.folder(id).unwrap().clone();
    let mut lists = vec![];
    let done = look(s.system, &folder, |songs| { lists.push(songs); true });
    for songs in lists { s.show_folder(id, songs); }
    s.looked(id, done.is_ok());
}

/// Someone presses the button to refresh, which finds the look above.
fn refreshed(s: &mut App, id: u64) {
    s.folders.get_mut(&id).unwrap().busy = true;
    s.look_into(id, true);
    looked(s, id);
}

fn titles(songs: &[Song]) -> Vec<&str> { songs.iter().map(|x| &*x.title).collect() }

#[test]
fn a_folder_lists_its_music_with_what_the_files_say() {
    let system = System::default();
    let (_s, _one) = app_on(system, (400.0, 800.0));
    let place = fixtures();
    let folder = Folder { id: 9, title: "folder".into(), place: place.to_str().unwrap().into() };
    let mut lists = vec![];
    look(system, &folder, |songs| { lists.push(songs); true }).unwrap();
    let songs = lists.pop().unwrap();
    // In the order people count in, and without what isn't music.
    assert_eq!(titles(&songs), ["CBR", "VBR", "10 bare", "AAC", "adts", "broken", "16", "24", "float", "little", "FLAC", "Opus", "Vorbis"]);
    let song = |title: &str| songs.iter().find(|x| x.title == title).unwrap();
    let cbr = song("CBR");
    assert_eq!((&*cbr.id, &*cbr.artist, &*cbr.album, cbr.secs), ("file:9/1 cbr.mp3", "Someone", "Tones", 4));
    assert!(songs.iter().filter(|x| x.title != "broken").all(|x| x.secs == 4), "{songs:?}");
    let covers: Vec<&str> = songs.iter().filter(|x| !x.art.is_empty()).map(|x| &*x.title).collect();
    assert_eq!(covers, ["CBR", "AAC", "FLAC"]);
    let cover = |id: &str| Local::find(system, std::slice::from_ref(&folder), id).unwrap().cover();
    assert!(cover(&cbr.id).unwrap().starts_with(&[0xff, 0xd8]) && cover(&song("AAC").id).unwrap().starts_with(b"\x89PNG"));
    assert_eq!(cover(&song("Opus").id), None);
}

#[test]
fn only_files_that_are_new_are_read_again() {
    let (mut s, _one, id, it) = opened(&[("1 cbr.mp3", "a.mp3"), ("2 vbr.mp3", "b.mp3")]);
    assert_eq!(titles(&s.folders[&id].songs), ["CBR", "VBR"]);
    it.opened.lock().unwrap().clear();
    looked(&mut s, id);
    assert!(it.opened.lock().unwrap().is_empty());
    it.files.lock().unwrap().as_mut().unwrap()[1].changed = 6;
    it.files.lock().unwrap().as_mut().unwrap().push(entry("Disc/opus.opus", "c.opus"));
    looked(&mut s, id);
    let mut read = std::mem::take(&mut *it.opened.lock().unwrap());
    read.sort();
    assert_eq!(read, ["doc:2 vbr.mp3", "doc:Disc/opus.opus"]);
    assert_eq!(titles(&s.folders[&id].songs), ["CBR", "VBR", "Opus"]);
}

#[test]
fn what_plays_follows_the_folder() {
    let (mut s, _one, id, it) = opened(&[("1 cbr.mp3", "a.mp3"), ("2 vbr.mp3", "b.mp3")]);
    s.play_folder(id, 0, false);
    s.change(Change::Dequeue(1));
    assert_eq!(titles(&s.library.queue), ["CBR"]);
    it.files.lock().unwrap().as_mut().unwrap().push(entry("Disc/opus.opus", "c.opus"));
    refreshed(&mut s, id);
    // The one that was dropped by hand stays away.
    assert_eq!(titles(&s.library.queue), ["CBR", "Opus"]);
    assert_eq!(s.notice.as_ref().unwrap().0, "1 song added");
    it.files.lock().unwrap().as_mut().unwrap().remove(2);
    refreshed(&mut s, id);
    assert_eq!(titles(&s.library.queue), ["CBR"]);
    assert_eq!(s.notice.as_ref().unwrap().0, "1 song gone");
    refreshed(&mut s, id);
    assert_eq!(s.notice.as_ref().unwrap().0, "Nothing new");
}

#[test]
fn a_folder_that_cant_be_opened_keeps_its_songs_playing() {
    let (mut s, _one, id, it) = opened(&[("1 cbr.mp3", "a.mp3")]);
    s.play_folder(id, 0, false);
    let files = it.files.lock().unwrap().take();
    looked(&mut s, id);
    assert!(s.folders[&id].lost && s.library.queue.len() == 1);
    *it.files.lock().unwrap() = files;
    looked(&mut s, id);
    assert!(!s.folders[&id].lost);
}

#[test]
fn a_folder_that_is_removed_leaves_nothing_but_its_files() {
    let (mut s, _one, id, it) = opened(&[("1 cbr.mp3", "a.mp3")]);
    assert!(core::folder_file(id).exists());
    s.forget_folder(id);
    assert!(s.library.folders.is_empty() && s.folders.is_empty() && s.page == Page::Library && !core::folder_file(id).exists());
    assert_eq!(*it.forgotten.lock().unwrap(), ["tree"]);
    // A song from it is still in the history. It has the same id when the folder is back.
    assert!(s.file(&format!("file:{id}/doc:1 cbr.mp3")).is_none());
    s.add_folder("tree", "Phone music");
    assert!(s.file(&format!("file:{id}/doc:1 cbr.mp3")).is_some());
}

#[test]
fn files_of_every_system_play_with_our_player_and_others_are_passed_over() {
    let (mut s, _one, id, _) = opened(&[("1 cbr.mp3", "a.mp3"), ("Disc/broken.mp3", "b.mp3"), ("Disc/opus.opus", "c.opus")]);
    let song = |s: &App, i: usize| s.file(&s.folders[&id].songs[i].id).unwrap();
    s.play_folder(id, 0, false);
    s.playback.on = false;
    let sound = song(&s, 0).sound().unwrap();
    s.play_sound(sound);
    assert_eq!(s.playback.by(), "  ours");
    assert!((s.playback.duration() - 4.0).abs() < 0.01 && !s.playback.is_doubtful());
    s.change(Change::Next);
    let sound = song(&s, 1).sound().unwrap();
    s.play_sound(sound);
    assert!(s.playback.is_doubtful() && s.playback.has_failed());
}

#[test]
fn the_lock_screen_gets_the_cover_out_of_the_file() {
    let (mut s, _one, id, _) = opened(&[("1 cbr.mp3", "a.mp3"), ("2 vbr.mp3", "b.mp3")]);
    s.play_folder(id, 1, false);
    assert_eq!(s.cover_link(), "");
    assert!(!s.has_next());
    s.change(Change::Jump(0));
    assert!(s.has_next());
    s.cover_link();
    let dir = core::folder_file(id).with_file_name("");
    let until = Instant::now() + Duration::from_secs(5);
    let covers = || fs::read_dir(&dir).unwrap().flatten().filter(|f| f.path().extension().is_some_and(|e| e == "cover")).count();
    while covers() == 0 && Instant::now() < until { std::thread::sleep(Duration::from_millis(5)) }
    assert_eq!(covers(), 1);
}

#[test]
fn names_are_sorted_as_people_count() {
    let mut names = vec!["10 b", "2 a", "b/1", "B/02", "a", "02 a", "Ä", "1"];
    names.sort_by(|a, b| by_name(a, b).then_with(|| a.cmp(b)));
    assert_eq!(names, ["1", "02 a", "2 a", "10 b", "a", "b/1", "B/02", "Ä"]);
}

#[test]
fn friends_on_discord_see_the_title_and_artist_and_nothing_of_the_file() {
    let (s, _one, id, _) = opened(&[("1 cbr.mp3", "a.mp3")]);
    let song = &s.folders[&id].songs[0];
    assert!(song.art.starts_with("file:"), "this one has a cover inside");
    let (there, discord) = both();
    discord.show(Some(&playing(song, 0.0)));
    let seen = until(&there, 4, "a song of a folder", |seen| seen.profile.is_some());
    let said = seen.profile.unwrap();
    for part in [r#""details":"CBR""#, r#""state":"Someone""#, "\"start\":"] { assert!(said.contains(part), "{part} in {said}") }
    for part in ["file", "http", "assets", "cbr.mp3", "tree"] { assert!(!said.contains(part), "{part} in {said}") }
}
