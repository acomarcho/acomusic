//! The folders in the library, as the app sees them. How to read one is in `local.rs`.

use crate::{App, Page, core::{self, Change, Folder, Song}, local::{self, Local}};
use rune::Tx;
use std::{collections::HashSet, fs, sync::{Arc, atomic::{AtomicBool, Ordering::Relaxed}}};

/// What is known of a folder.
#[derive(Default)]
pub struct Inside {
    pub songs: Vec<Song>,
    /// The list is from this look or an earlier one, so a difference is news.
    pub known: bool,
    /// Someone is looking into it, and pressed the button for that.
    pub busy: bool,
    pub asked: bool,
    /// Songs that came and went during this look.
    pub came: usize,
    pub gone: usize,
    /// It can't be opened, like one on a disk that isn't there.
    pub lost: bool,
}

/// For pictures.
#[cfg(any(feature = "dev", feature = "drive"))]
impl Inside {
    pub fn with(songs: Vec<Song>) -> Inside { Inside { known: true, songs, ..Inside::default() } }
}

impl App {
    /// Asks for a folder to put in the library.
    pub fn pick_folder(&mut self, tx: &mut Tx) { self.system.disk().pick(self, tx) }

    /// Puts a folder in the library and opens it. One that is there already only opens.
    pub fn add_folder(&mut self, place: &str, title: &str) {
        let folder = Folder { id: local::id_of(place), title: title.into(), place: place.into() };
        let id = folder.id;
        if !self.library.folders.contains(&folder) { self.change(Change::AddFolder(folder)) }
        if self.folder(id).is_some() { self.go(Page::Folder(id)) }
    }

    /// The first press on the button that takes a folder out of the library.
    pub fn remove_pressed(&mut self) {
        self.sure = true;
        self.say("Press again to remove. Your files stay.".into());
    }

    /// Takes a folder out of the library. Its files stay.
    pub fn forget_folder(&mut self, id: u64) {
        let Some(folder) = self.folder(id).cloned() else { return };
        self.change(Change::ForgetFolder(id));
        if self.folder(id).is_some() { return }
        self.folders.remove(&id);
        fs::remove_file(core::folder_file(id)).ok();
        self.system.disk().forget(&folder.place);
        self.go(Page::Library);
    }

    pub fn folder(&self, id: u64) -> Option<&Folder> { self.library.folders.iter().find(|f| f.id == id) }

    /// The file behind a song, if it is one of the user's own.
    pub fn file(&self, song: &str) -> Option<Local> { Local::find(self.system, &self.library.folders, song) }

    /// Looks which files are in a folder now. `asked` is whether someone wants to hear how that went.
    pub fn look_into(&mut self, id: u64, asked: bool) {
        let Some(folder) = self.folder(id).cloned() else { return };
        let inside = self.folders.entry(id).or_default();
        inside.asked |= asked;
        if std::mem::replace(&mut inside.busy, true) { return }
        let (system, handle) = (self.system, self.handle.clone());
        std::thread::spawn(move || {
            let wanted = Arc::new(AtomicBool::new(true));
            let done = local::look(system, &folder, |songs| {
                let still = wanted.clone();
                handle.update(move |s, _| still.store(s.show_folder(id, songs), Relaxed));
                wanted.load(Relaxed)
            });
            handle.update(move |s, _| s.looked(id, done.is_ok()));
        });
    }

    /// These songs are in it. False when the folder left the library meanwhile.
    pub fn show_folder(&mut self, id: u64, songs: Vec<Song>) -> bool {
        let Some(inside) = self.folders.get_mut(&id) else { return false };
        let old = std::mem::replace(&mut inside.songs, songs);
        if !std::mem::replace(&mut inside.known, true) { return true }
        let ids = |songs: &[Song]| songs.iter().map(|x| x.id.clone()).collect::<HashSet<_>>();
        let (was, is) = (ids(&old), ids(&inside.songs));
        let came: Vec<Song> = inside.songs.iter().filter(|x| !was.contains(&x.id)).cloned().collect();
        let gone: Vec<String> = old.into_iter().map(|x| x.id).filter(|id| !is.contains(id)).collect();
        inside.came += came.len();
        inside.gone += gone.len();
        // A queue from this folder follows it.
        if self.library.from_folder == Some(id) && !(came.is_empty() && gone.is_empty()) { self.change(Change::FolderChanged { id, came, gone }) }
        true
    }

    pub fn looked(&mut self, id: u64, found: bool) {
        let Some(inside) = self.folders.get_mut(&id) else { return };
        (inside.busy, inside.lost) = (false, !found);
        let news = (std::mem::take(&mut inside.came), std::mem::take(&mut inside.gone));
        if !std::mem::take(&mut inside.asked) || self.page != Page::Folder(id) { return }
        let songs = |n: usize| if n == 1 { "1 song".into() } else { format!("{n} songs") };
        let news = match news {
            _ if !found => return,
            (0, 0) => "Nothing new".into(),
            (0, gone) => format!("{} gone", songs(gone)),
            (came, 0) => format!("{} added", songs(came)),
            (came, gone) => format!("{} added, {gone} gone", songs(came)),
        };
        self.say(news);
    }

    /// Plays a folder from this song on, or mixed.
    pub fn play_folder(&mut self, id: u64, at: usize, mix: bool) {
        let Some(inside) = self.folders.get(&id) else { return };
        self.change(Change::PlayFolder { id, songs: inside.songs.clone(), at, mix });
    }

    /// Puts a song at the end of the queue. It plays at once when everything before it has.
    pub fn enqueue(&mut self, song: Song) {
        let over = self.playback.at_end();
        self.change(Change::Enqueue(song));
        if over { self.change(Change::Next) }
    }

    /// A link to the cover of the current song for the system's controls, which can't look into a file by themselves.
    pub fn cover_link(&mut self) -> String {
        let Some(song) = self.song().cloned() else { return String::new() };
        if self.library.saved.contains(&song.id) { return format!("file://{}", core::cover_file(&song.id).display()) }
        if !local::is_local(&song.id) { return song.art }
        let art = song.art;
        if self.taken_out.0 == art { return self.taken_out.1.clone() }
        self.taken_out = (art.clone(), String::new());
        let (Some(file), handle) = (self.file(&song.id), self.handle.clone()) else { return String::new() };
        std::thread::spawn(move || {
            let Some(cover) = file.cover() else { return };
            // Its own name for each cover, because Android asks for one only once.
            let to = core::folder_file(local::id_of(&art)).with_extension("cover");
            let Some(dir) = to.parent() else { return };
            for old in fs::read_dir(dir).into_iter().flatten().flatten().filter(|f| f.path().extension().is_some_and(|e| e == "cover")) { fs::remove_file(old.path()).ok(); }
            if fs::write(&to, cover).is_err() { return }
            handle.update(move |s, _| if s.taken_out.0 == art {
                s.taken_out.1 = format!("file://{}", to.display());
                s.tell_system();
            });
        });
        String::new()
    }
}
