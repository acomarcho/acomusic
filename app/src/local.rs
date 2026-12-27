//! Folders of music files in the library. The app looks into one each time it opens, on a thread. What it read from the
//! files is kept, so the next time it only reads those that are new.

use crate::{core::{self, Folder, Song}, platform::System, sound::{self, Sound}};
use lofty::{config::{GlobalOptions, ParseOptions, apply_global_options}, file::{FileType, TaggedFile, TaggedFileExt, AudioFile}, picture::PictureType, probe::Probe, tag::Accessor};
use rune::{FileDialogOptions, Tx};
use rune_json::{Value, json};
use std::{cmp::Ordering, collections::{HashMap, HashSet}, fs, io::{self, BufReader}, path::{Path, PathBuf}, sync::Arc, time::UNIX_EPOCH};

/// The files that count as music, by how their names end, and what the systems call them.
pub const KINDS: &[(&str, &str)] = &[
    ("mp3", "audio/mpeg"), ("m4a", "audio/mp4"), ("m4b", "audio/mp4"), ("aac", "audio/aac"), ("flac", "audio/flac"), ("ogg", "audio/ogg"),
    ("oga", "audio/ogg"), ("opus", "audio/ogg"), ("wav", "audio/wav"), ("aif", "audio/aiff"), ("aiff", "audio/aiff"), ("aifc", "audio/aiff"),
];
/// Files that are read before the list grows by them, and how many at once.
const BATCH: usize = 64;
const AT_ONCE: usize = 4;
/// Folders in folders in folders.
const DEEP: usize = 32;

/// A file as its folder lists it. `key` is what opens it, and `name` the way to it for people, like `Artist/Song.mp3`.
#[derive(Clone, PartialEq, Debug)]
pub struct Entry {
    pub key: String,
    pub name: String,
    pub bytes: u64,
    /// When it was last changed, in milliseconds since 1970.
    pub changed: u64,
}

/// How the app gets at folders someone chose. Each `place` is one of those.
pub trait Disk: Sync {
    /// Has someone choose a folder, and calls `App::add_folder` with it.
    fn pick(&self, app: &mut crate::App, tx: &mut Tx);
    /// Every file in it and in the folders inside.
    fn list(&self, place: &str) -> io::Result<Vec<Entry>>;
    fn open(&self, place: &str, key: &str) -> io::Result<fs::File>;
    /// Where other programs find the file, if they can.
    fn path(&self, _place: &str, _key: &str) -> Option<PathBuf> { None }
    /// The folder left the library.
    fn forget(&self, _place: &str) {}
}

/// Where files have paths and apps may read them.
pub struct Paths;

impl Disk for Paths {
    fn pick(&self, _: &mut crate::App, tx: &mut Tx) {
        let options = FileDialogOptions { title: "Add folder".into(), ..FileDialogOptions::new() };
        tx.open_folder(options, |s: &mut crate::App, answer, _| match answer {
            Ok(Some(path)) => match path.to_str() {
                Some(place) => {
                    let title = path.file_name().map_or(place.into(), |name| name.to_string_lossy());
                    s.add_folder(place, &title);
                }
                None => s.say(CANT_OPEN.into()),
            },
            Ok(None) => {}
            Err(why) => s.say(why.0),
        });
    }

    fn list(&self, place: &str) -> io::Result<Vec<Entry>> {
        let mut found = vec![];
        let mut seen = HashSet::new();
        let mut todo = vec![(PathBuf::from(place), String::new(), 0)];
        while let Some((path, name, depth)) = todo.pop() {
            // A link can lead back to where it is.
            if !fs::canonicalize(&path).is_ok_and(|real| seen.insert(real)) && depth > 0 { continue }
            let inside = match fs::read_dir(&path) {
                Ok(inside) => inside,
                Err(why) if depth == 0 => return Err(why),
                Err(_) => continue,
            };
            for file in inside.flatten() {
                let Ok(last) = file.file_name().into_string() else { continue };
                // Macs put a hidden file next to each song on a stick.
                if last.starts_with('.') { continue }
                let name = format!("{name}{last}");
                let Ok(info) = fs::metadata(file.path()) else { continue };
                if info.is_dir() { if depth < DEEP { todo.push((file.path(), name + "/", depth + 1)) } }
                else {
                    let changed = info.modified().ok().and_then(|at| at.duration_since(UNIX_EPOCH).ok()).map_or(0, |at| at.as_millis() as u64);
                    found.push(Entry { key: name.clone(), name, bytes: info.len(), changed });
                }
            }
        }
        Ok(found)
    }

    fn open(&self, place: &str, key: &str) -> io::Result<fs::File> { fs::File::open(Path::new(place).join(key)) }
    fn path(&self, place: &str, key: &str) -> Option<PathBuf> { Some(Path::new(place).join(key)) }
}

pub const CANT_OPEN: &str = "can't open this folder";

/// The same folder always gets the same number, so songs in the history still play when it is added again.
pub fn id_of(place: &str) -> u64 {
    // FNV-1a.
    place.bytes().fold(0x811c_9dc5_u32, |hash, b| (hash ^ u32::from(b)).wrapping_mul(0x0100_0193)).into()
}

/// The folder and the file that a song's id names.
fn parts(song: &str) -> Option<(u64, &str)> {
    let (folder, key) = song.strip_prefix("file:")?.split_once('/')?;
    Some((folder.parse().ok()?, key))
}

/// The song is a file of the user's own.
pub fn is_local(song: &str) -> bool { song.starts_with("file:") }

/// A file of a folder in the library, to open on any thread.
#[derive(Clone)]
pub struct Local { system: System, place: String, key: String }

impl Local {
    /// `None` when its folder isn't in the library.
    pub fn find(system: System, folders: &[Folder], song: &str) -> Option<Local> {
        let (id, key) = parts(song)?;
        let folder = folders.iter().find(|f| f.id == id)?;
        Some(Local { system, place: folder.place.clone(), key: key.into() })
    }

    fn open(&self) -> io::Result<fs::File> { self.system.disk().open(&self.place, &self.key) }

    pub fn sound(&self) -> io::Result<Arc<Sound>> { Sound::local(self.open()?, &self.key, self.system.disk().path(&self.place, &self.key)) }

    /// The picture inside the file.
    pub fn cover(&self) -> Option<Vec<u8>> {
        let file = read(self.open().ok()?, &self.key, true)?;
        let pictures = || file.tags().iter().flat_map(|tag| tag.pictures());
        let picture = pictures().find(|p| p.pic_type() == PictureType::CoverFront).or_else(|| pictures().next())?;
        Some(picture.data().to_vec())
    }
}

/// `name` tells the kind when the file itself doesn't.
fn read(file: fs::File, name: &str, pictures: bool) -> Option<TaggedFile> {
    // Room for big covers. It is kept for each thread.
    apply_global_options(GlobalOptions::new().allocation_limit(32 << 20));
    let kind = FileType::from_ext(sound::kind(name));
    let probe = Probe::new(BufReader::new(file)).options(ParseOptions::new().read_properties(!pictures));
    let probe = if let Some(kind) = kind { probe.set_file_type(kind) } else { probe };
    probe.guess_file_type().ok()?.read().ok()
}

/// What a file says about its song. Without a title it goes by its name.
fn song_of(system: System, folder: &Folder, entry: &Entry) -> Song {
    let id = format!("file:{}/{}", folder.id, entry.key);
    let last = entry.name.rsplit('/').next().unwrap_or(&entry.name);
    let mut song = Song { title: last.rsplit_once('.').map_or(last, |(name, _)| name).into(), ..Song::default() };
    if let Some(file) = system.disk().open(&folder.place, &entry.key).ok().and_then(|file| read(file, &entry.name, false)) {
        let first = |get: &dyn Fn(&lofty::tag::Tag) -> Option<String>| {
            file.primary_tag().into_iter().chain(file.tags()).filter_map(get).map(|words| words.replace(char::is_control, " ").trim().to_owned()).find(|words| !words.is_empty())
        };
        if let Some(title) = first(&|tag| tag.title().map(Into::into)) { song.title = title }
        song.artist = first(&|tag| tag.artist().map(Into::into)).unwrap_or_default();
        song.album = first(&|tag| tag.album().map(Into::into)).unwrap_or_default();
        song.secs = file.properties().duration().as_secs_f64().round() as u64;
        // With the time, because the file may get another one.
        if file.tags().iter().any(|tag| !tag.pictures().is_empty()) { song.art = format!("{id}?{}", entry.changed) }
    }
    song.id = id;
    song
}

/// Text with numbers in it, as people sort it: 2 before 10.
fn by_name(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a, b);
    loop {
        let (Some(x), Some(y)) = (a.chars().next(), b.chars().next()) else { return a.len().cmp(&b.len()) };
        if x.is_ascii_digit() && y.is_ascii_digit() {
            let number = |s: &str| s.len() - s.trim_start_matches(|c: char| c.is_ascii_digit()).len();
            let ((n, rest_a), (m, rest_b)) = (a.split_at(number(a)), b.split_at(number(b)));
            let (n, m) = (n.trim_start_matches('0'), m.trim_start_matches('0'));
            match n.len().cmp(&m.len()).then_with(|| n.cmp(m)) { Ordering::Equal => (a, b) = (rest_a, rest_b), other => return other }
        } else {
            match x.to_lowercase().cmp(y.to_lowercase()) { Ordering::Equal => (a, b) = (&a[x.len_utf8()..], &b[y.len_utf8()..]), other => return other }
        }
    }
}

/// Looks into a folder. `show` first gets the songs from the last time, if there was one, and then those that are there now.
/// The first time the list grows while the files are read. False from it ends the look.
pub fn look(system: System, folder: &Folder, mut show: impl FnMut(Vec<Song>) -> bool) -> io::Result<()> {
    let file = core::folder_file(folder.id);
    let known = fs::read_to_string(&file).ok().and_then(|json| known(&json));
    let first = known.is_none();
    let known = known.unwrap_or_default();
    if !first && !show(known.iter().map(|(_, song)| song.clone()).collect()) { return Ok(()) }
    let mut entries = system.disk().list(&folder.place)?;
    let more = system.habits().more_kinds;
    entries.retain(|e| { let kind = sound::kind(&e.name); KINDS.iter().any(|(known, _)| *known == kind) || more.contains(&&*kind) });
    entries.sort_by(|a, b| by_name(&a.name, &b.name).then_with(|| a.name.cmp(&b.name)));
    let old: HashMap<&str, &(Entry, Song)> = known.iter().map(|x| (&*x.0.key, x)).collect();
    let mut songs: Vec<Song> = Vec::with_capacity(entries.len());
    for batch in entries.chunks(BATCH) {
        let one = |entry: &Entry| old.get(&*entry.key).filter(|(was, _)| was == entry).map_or_else(|| song_of(system, folder, entry), |(_, song)| song.clone());
        std::thread::scope(|scope| {
            let parts: Vec<_> = batch.chunks(BATCH.div_ceil(AT_ONCE)).map(|part| scope.spawn(move || part.iter().map(one).collect::<Vec<_>>())).collect();
            for part in parts { songs.extend(part.join().unwrap_or_default()) }
        });
        if first && songs.len() < entries.len() && !show(songs.clone()) { return Ok(()) }
    }
    let now: Vec<(Entry, Song)> = entries.into_iter().zip(songs.iter().cloned()).collect();
    if first || now != known { keep(&file, &now) }
    show(songs);
    Ok(())
}

fn known(json: &str) -> Option<Vec<(Entry, Song)>> {
    let doc = rune_json::parse(json).ok()?;
    doc.root().iter_array()?.map(|n| {
        let number = |key: &str| n.get(key).and_then(|v| v.as_u64());
        Some((Entry { key: n.get("key")?.as_str()?.into(), name: n.get("name")?.as_str()?.into(), bytes: number("bytes")?, changed: number("changed")? }, Song::read(n.get("song")?)?))
    }).collect()
}

/// Nothing is lost when this fails. The files are only read again.
fn keep(file: &Path, songs: &[(Entry, Song)]) {
    let all = Value::Array(songs.iter().map(|(e, song)| json!({ "key": e.key.as_str(), "name": e.name.as_str(), "bytes": e.bytes, "changed": e.changed, "song": song.json() })).collect());
    let Ok(json) = rune_json::to_string(&all) else { return };
    if let Some(dir) = file.parent() { fs::create_dir_all(dir).ok(); }
    // In one step, so the app can't be closed halfway.
    let new = file.with_extension("new");
    if fs::write(&new, json).is_ok() { fs::rename(new, file).ok(); }
}

#[cfg(all(test, feature = "dev"))]
mod tests;
