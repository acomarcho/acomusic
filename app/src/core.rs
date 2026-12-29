//! The bridge to the Blood core. Everything that isn't pixels or sound happens over there.

use acomusic_romanize::Readings;
use rune_json::{Node, Value, json};
use crate::platform::{Answer, System};
use std::{collections::HashSet, path::PathBuf, sync::{OnceLock, RwLock}};

unsafe extern "C" {
    fn acomusic_call(dir: *const u8, dir_len: usize, req: *const u8, req_len: usize, certs: *const u8, certs_len: usize, out: *mut u8, cap: usize) -> i64;
    fn acomusic_fetch(url: *const u8, url_len: usize, certs: *const u8, certs_len: usize, out: *mut u8, cap: usize) -> i64;
}

/// Room for the largest reply: a full library, and a queue as long as that. Zeroed pages cost nothing until used, and one fixed size means a
/// change is never sent twice because its answer didn't fit.
pub const REPLY_MAX: usize = 16 << 20;

/// The core's answer when a server's certificate was refused with the list it got.
const REFUSED: i64 = i64::MIN;

static DIR: OnceLock<PathBuf> = OnceLock::new();
static SYSTEM: RwLock<Option<System>> = RwLock::new(None);

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Song {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub secs: u64,
    pub art: String,
}

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub enum Repeat {
    #[default]
    Off,
    All,
    One,
}

/// How the music plays: this many semitones higher, at this percentage of its speed.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Tune {
    pub semitones: i64,
    pub percent: i64,
}

impl Default for Tune {
    fn default() -> Tune { Tune { semitones: 0, percent: 100 } }
}

/// How loud the user wants it, from 0 to 100. Muting keeps the level.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Volume {
    pub level: i64,
    pub muted: bool,
}

impl Default for Volume {
    fn default() -> Volume { Volume { level: 100, muted: false } }
}

#[derive(Clone, Default)]
pub struct Album {
    pub id: u64,
    pub title: String,
    pub songs: Vec<Song>,
    /// The id of the YouTube list it was saved from, who made that, and its picture. Empty for an album made here.
    pub from: String,
    pub by: String,
    pub art: String,
    /// Asks for the songs of that list that aren't here yet, and whether those are for offline too.
    pub rest: Option<String>,
    pub keep_rest: bool,
    /// Some of its songs couldn't be had.
    pub cut: bool,
}

/// A folder of music files on this device. `place` is how the system finds it again.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Folder {
    pub id: u64,
    pub title: String,
    pub place: String,
}

/// Something of YouTube to open. `by` is who made it, and `info` the year of an album or how many listen to an artist.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Link {
    pub id: String,
    pub title: String,
    pub by: String,
    pub info: String,
    pub art: String,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Leads { Artist, Album, Playlist, /** All releases of an artist. */ Releases }

impl Link {
    pub fn leads(&self) -> Leads {
        match &self.id {
            id if id.starts_with("UC") => Leads::Artist,
            id if id.starts_with("MPAD") => Leads::Releases,
            id if id.starts_with("VLOLAK") => Leads::Album,
            _ => Leads::Playlist,
        }
    }
}

/// Some links under a title. `all` opens the rest of them.
#[derive(Clone, Default)]
pub struct Shelf {
    pub title: String,
    pub links: Vec<Link>,
    pub all: Option<String>,
}

/// The page behind a link. An artist has shelves too, and `list` is the playlist that the songs are from.
#[derive(Clone, Default)]
pub struct Opened {
    pub title: String,
    pub by: String,
    pub info: String,
    pub art: String,
    /// How many songs there are, with those still to come. 0 when YouTube doesn't say.
    pub total: usize,
    pub songs: Vec<Song>,
    pub next: Option<String>,
    pub list: Option<String>,
    pub shelves: Vec<Shelf>,
}

/// What to search for. `Top` is the best few of any kind but songs.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub enum Kind {
    #[default]
    Songs,
    Top,
    Albums,
    Artists,
    Playlists,
    Videos,
}

#[derive(Clone, Default)]
pub struct Library {
    /// Songs to have offline, and which of them are there.
    pub kept: Vec<Song>,
    pub kept_ids: HashSet<String>,
    pub saved: HashSet<String>,
    pub queue: Vec<Song>,
    pub at: Option<usize>,
    pub repeat: Repeat,
    /// Asks for the songs of the playing list that aren't here yet.
    pub rest: Option<String>,
    pub albums: Vec<Album>,
    pub artists: Vec<Link>,
    pub folders: Vec<Folder>,
    /// The folder that the queue follows.
    pub from_folder: Option<u64>,
    /// What was searched for, newest first.
    pub searches: Vec<String>,
    pub tune: Tune,
    /// Friends on Discord see what plays.
    pub discord: bool,
    /// The app looks for new versions of itself.
    pub updates: bool,
    /// Lyrics are also written in Latin letters.
    pub roman: bool,
    pub volume: Volume,
}

#[derive(Clone, Default)]
pub struct Lyrics {
    pub synced: bool,
    /// Who they are from.
    pub source: String,
    pub lines: Vec<(u64, String)>,
}

/// Some of what a search found, and what to hand to [`more`] for what comes after it. No `next` on the last page.
#[derive(Clone, Default)]
pub struct Found {
    pub songs: Vec<Song>,
    pub links: Vec<Link>,
    pub next: Option<String>,
}

pub struct Play {
    pub song: Song,
    pub at_ms: u64,
}

/// How much of a song is in its file.
#[derive(Clone, Debug)]
pub struct Piece {
    pub file: PathBuf,
    pub have: u64,
    pub bytes: u64,
}

/// Call before anything else, with the folder for the app's data.
pub fn begin(dir: PathBuf, system: System) {
    *SYSTEM.write().unwrap() = Some(system);
    let _ = std::fs::create_dir_all(&dir);
    let _ = DIR.set(dir);
}

/// Has `f` write its answer to a buffer with room for `cap` bytes.
pub fn read(cap: usize, f: impl FnOnce(*mut u8, usize) -> i64) -> Result<Vec<u8>, String> {
    let mut out = vec![0u8; cap];
    let n = f(out.as_mut_ptr(), cap);
    if n <= 0 {
        return Err("something broke".into());
    }
    out.truncate(n as usize);
    out.shrink_to_fit();
    Ok(out)
}

/// Asks the core for something from the network. `ask` gets the certificates to check servers with, or none, and then
/// the core asks the system itself.
fn online(cap: usize, ask: impl Fn(&[u8], *mut u8, usize) -> i64) -> Answer {
    let ask = |certs: &[u8]| {
        let mut refused = false;
        let got = read(cap, |out, cap| {
            let n = ask(certs, out, cap);
            refused = n == REFUSED;
            n
        });
        (!refused).then_some(got)
    };
    let system = SYSTEM.read().unwrap().unwrap_or_default();
    system.ask_server(&ask).unwrap_or_else(|| Err("something broke".into()))
}

/// Why something didn't work, in words for the person using the app.
#[derive(Clone, Debug)]
pub struct Trouble {
    pub why: String,
    /// YouTube won't play this song at all, so trying again is no use.
    pub refused: bool,
    /// The disk is full.
    pub full: bool,
}

impl<T: std::fmt::Display> From<T> for Trouble {
    fn from(why: T) -> Trouble { Trouble { why: why.to_string(), refused: false, full: false } }
}

/// Sends one request and hands the `ok` part of the reply to `decode`. For what needs no network.
fn call<T>(req: Value, decode: impl FnOnce(Node<'_>) -> Option<T>) -> Result<T, Trouble> {
    let req = rune_json::to_string(&req)?;
    answer(&String::from_utf8(read(REPLY_MAX, |out, cap| send(&req, &[], out, cap))?)?, decode)
}

/// The same for what may use the network. Blocks as long as that takes.
fn call_online<T>(req: Value, decode: impl FnOnce(Node<'_>) -> Option<T>) -> Result<T, Trouble> {
    let req = rune_json::to_string(&req)?;
    answer(&String::from_utf8(online(REPLY_MAX, |certs, out, cap| send(&req, certs, out, cap))?)?, decode)
}

fn send(req: &str, certs: &[u8], out: *mut u8, cap: usize) -> i64 {
    let dir = DIR.get().and_then(|d| d.to_str()).unwrap_or("");
    // SAFETY: the inputs and the output outlive the call. Blood only reads the inputs, keeps none of them, and writes
    // at most `cap` bytes.
    unsafe { acomusic_call(dir.as_ptr(), dir.len(), req.as_ptr(), req.len(), certs.as_ptr(), certs.len(), out, cap) }
}

fn answer<T>(reply: &str, decode: impl FnOnce(Node<'_>) -> Option<T>) -> Result<T, Trouble> {
    let doc = rune_json::parse(reply)?;
    let root = doc.root();
    match root.get("ok") {
        Some(ok) => decode(ok).ok_or_else(|| "unexpected reply".into()),
        None => Err(Trouble {
            why: root.get("err").and_then(|e| e.as_str()).unwrap_or("unexpected reply").into(),
            refused: yes(root, "refused"),
            full: yes(root, "full"),
        }),
    }
}

/// Any https resource, as bytes. Used for cover art.
pub fn fetch(url: &str, cap: usize) -> Result<Vec<u8>, String> {
    #[cfg(feature = "drive")]
    let began = std::time::Instant::now();
    // SAFETY: as in `send`.
    let got = online(cap, |certs, out, cap| unsafe { acomusic_fetch(url.as_ptr(), url.len(), certs.as_ptr(), certs.len(), out, cap) });
    #[cfg(feature = "drive")]
    eprintln!("fetch {:.2}s {:?} ...{}", began.elapsed().as_secs_f64(), got.as_ref().map(Vec::len), &url[url.len().saturating_sub(40)..]);
    got
}

fn text(n: Node<'_>, key: &str) -> String {
    n.get(key).and_then(|v| v.as_str()).unwrap_or("").to_owned()
}

fn yes(n: Node<'_>, key: &str) -> bool {
    n.get(key).and_then(|v| v.as_bool()).unwrap_or(false)
}

fn list<T>(n: Node<'_>, f: impl Fn(Node<'_>) -> Option<T>) -> Vec<T> {
    // Not with `index`, which walks from the start each time: with 5,000 plays each letter typed in the history took 39 ms.
    n.iter_array().into_iter().flatten().filter_map(f).collect()
}

impl Song {
    pub fn read(n: Node<'_>) -> Option<Song> {
        Some(Song {
            id: n.get("id")?.as_str()?.to_owned(),
            title: text(n, "title"),
            artist: text(n, "artist"),
            album: text(n, "album"),
            secs: n.get("secs").and_then(|v| v.as_u64()).unwrap_or(0),
            art: text(n, "art"),
        })
    }

    pub fn json(&self) -> Value {
        json!({
            "id": self.id.as_str(), "title": self.title.as_str(), "artist": self.artist.as_str(),
            "album": self.album.as_str(), "secs": self.secs, "art": self.art.as_str()
        })
    }
}

impl Link {
    fn read(n: Node<'_>) -> Option<Link> {
        Some(Link { id: n.get("id")?.as_str()?.to_owned(), title: text(n, "title"), by: text(n, "by"), info: text(n, "info"), art: text(n, "art") })
    }

    fn json(&self) -> Value {
        json!({ "id": self.id.as_str(), "title": self.title.as_str(), "by": self.by.as_str(), "info": self.info.as_str(), "art": self.art.as_str() })
    }
}

fn maybe(n: Node<'_>, key: &str) -> Option<String> { n.get(key)?.as_str().map(str::to_owned) }

fn or_null(text: &Option<String>) -> Value { text.as_deref().map_or(Value::Null, Value::from) }

fn read_opened(n: Node<'_>) -> Option<Opened> {
    Some(Opened {
        title: text(n, "title"),
        by: text(n, "by"),
        info: text(n, "info"),
        art: text(n, "art"),
        total: n.get("total")?.as_u64()? as usize,
        songs: list(n.get("songs")?, Song::read),
        next: maybe(n, "next"),
        list: maybe(n, "list"),
        shelves: list(n.get("shelves")?, |x| Some(Shelf { title: text(x, "title"), links: list(x.get("links")?, Link::read), all: maybe(x, "all") })),
    })
}

fn read_found(n: Node<'_>) -> Option<Found> {
    Some(Found { songs: list(n.get("songs")?, Song::read), links: list(n.get("links")?, Link::read), next: maybe(n, "next") })
}

/// Parts of a saved JSON object: what a search found, and a page.
#[cfg(any(feature = "dev", feature = "drive"))]
pub fn read_saved(json: &str, search: &str) -> (Found, Opened) {
    let part = |key: &str| rune_json::parse(json).ok().and_then(|d| Some((d.root().get(key).and_then(read_found).unwrap_or_default(), d.root().get(key).and_then(read_opened).unwrap_or_default())));
    part(search).unwrap_or_default()
}

/// Songs from a saved JSON list.
#[cfg(any(feature = "dev", feature = "drive"))]
pub fn read_songs(json: &str) -> Vec<Song> {
    rune_json::parse(json).map(|d| list(d.root(), Song::read)).unwrap_or_default()
}

/// A list the queue follows while it plays.
#[derive(Clone, Copy)]
pub enum Source { Album(u64), Offline }

/// Makes the core mix the songs. It takes any number below 2^31, and the same one gives the same order.
fn mix() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    std::hash::RandomState::new().build_hasher().finish() >> 33
}

/// A change to the library or queue. The rules for each live in the Blood core.
pub enum Change {
    Load,
    Play { songs: Vec<Song>, at: usize },
    /// An album or the Offline page, from this song on. The queue then follows that list.
    PlayList(Source, usize),
    /// All of it, in a random order.
    Shuffle(Source),
    /// The YouTube list `id`, from this song on or mixed. `next` asks for the songs that aren't in `songs` yet.
    PlayFound { id: String, songs: Vec<Song>, next: Option<String>, at: usize, mix: bool },
    /// Puts a YouTube list in the library as an album, and with `keep` on this device. One that is there already only gets
    /// the songs that it was cut off from.
    SaveFound { list: Link, songs: Vec<Song>, next: Option<String>, keep: bool },
    /// What [`rest`] answered for `at`: for the queue and every album that wait for it.
    Arrived { at: String, songs: Vec<Song>, next: Option<String> },
    /// What [`rest`] would answer for this can't be had any more.
    CutOff(String),
    SaveArtist(Link),
    ForgetArtist(String),
    AddFolder(Folder),
    ForgetFolder(u64),
    /// These songs of a folder, from this one on or mixed. The queue then follows the folder, by what `FolderChanged` says.
    PlayFolder { id: u64, songs: Vec<Song>, at: usize, mix: bool },
    /// Songs that came to a folder, and the ids of those that are gone.
    FolderChanged { id: u64, came: Vec<Song>, gone: Vec<String> },
    Next,
    Prev { position_ms: u64 },
    Ended,
    /// The current song can't be fetched now.
    Missing,
    Jump(usize),
    Enqueue(Song),
    Dequeue(usize),
    Repeat(Repeat),
    /// The core moves values that are out of reach to the nearest one.
    Tune(Tune),
    Discord(bool),
    Updates(bool),
    /// Whether lyrics are also written in Latin letters.
    Roman(bool),
    Volume(Volume),
    CreateAlbum(String),
    RenameAlbum(u64, String),
    DeleteAlbum(u64),
    AddSong(u64, Song),
    RemoveSong(u64, String),
    /// Songs to have offline, and songs not to.
    Keep(Vec<Song>),
    LetGo(Vec<String>),
    /// The same for all songs of an album, also those still to come.
    KeepAlbum(u64, bool),
    /// Adds the albums of an exported file.
    Import(String),
    /// This search found something. Or it should no longer be offered.
    Searched(String),
    ForgetSearch(String),
    ForgetSearches,
}

impl Source {
    fn json(&self) -> Value {
        match self { Source::Album(id) => json!({ "kind": "album", "id": *id }), Source::Offline => json!({ "kind": "offline" }) }
    }
}

impl Change {
    fn json(&self) -> Value {
        let all = |songs: &[Song]| Value::Array(songs.iter().map(Song::json).collect());
        match self {
            Change::Load => json!({ "op": "load" }),
            Change::Play { songs, at } => json!({ "op": "play", "songs": all(songs), "at": *at }),
            Change::PlayList(from, at) => json!({ "op": "play_list", "list": from.json(), "at": *at }),
            Change::Shuffle(from) => json!({ "op": "play_list", "list": from.json(), "at": 0, "mix": mix() }),
            Change::PlayFound { id, songs, next, at, mix: mixed } => {
                let mix = if *mixed { Value::from(mix()) } else { Value::Null };
                json!({ "op": "play_found", "id": id.as_str(), "songs": all(songs), "next": or_null(next), "at": *at, "mix": mix })
            }
            Change::SaveFound { list, songs, next, keep } => json!({ "op": "save_found", "list": list.json(), "songs": all(songs), "next": or_null(next), "keep": *keep }),
            Change::Arrived { at, songs, next } => json!({ "op": "arrived", "at": at.as_str(), "songs": all(songs), "next": or_null(next) }),
            Change::CutOff(at) => json!({ "op": "cut_off", "at": at.as_str() }),
            Change::SaveArtist(artist) => json!({ "op": "save_artist", "artist": artist.json() }),
            Change::ForgetArtist(id) => json!({ "op": "forget_artist", "id": id.as_str() }),
            Change::AddFolder(f) => json!({ "op": "add_folder", "folder": json!({ "id": f.id, "title": f.title.as_str(), "place": f.place.as_str() }) }),
            Change::ForgetFolder(id) => json!({ "op": "forget_folder", "id": *id }),
            Change::PlayFolder { id, songs, at, mix: mixed } => {
                let mix = if *mixed { Value::from(mix()) } else { Value::Null };
                json!({ "op": "play_folder", "id": *id, "songs": all(songs), "at": *at, "mix": mix })
            }
            Change::FolderChanged { id, came, gone } => json!({ "op": "folder_changed", "id": *id, "came": all(came), "gone": gone }),
            Change::Next => json!({ "op": "next" }),
            Change::Prev { position_ms } => json!({ "op": "prev", "position_ms": *position_ms }),
            Change::Ended => json!({ "op": "ended" }),
            Change::Missing => json!({ "op": "missing" }),
            Change::Jump(at) => json!({ "op": "jump", "at": *at }),
            Change::Enqueue(song) => json!({ "op": "enqueue", "song": song.json() }),
            Change::Dequeue(at) => json!({ "op": "dequeue", "at": *at }),
            Change::Repeat(r) => {
                let mode = match r { Repeat::Off => "off", Repeat::All => "all", Repeat::One => "one" };
                json!({ "op": "set_repeat", "mode": mode })
            }
            Change::Tune(t) => json!({ "op": "set_tune", "tune": json!({ "semitones": t.semitones, "percent": t.percent }) }),
            Change::Discord(on) => json!({ "op": "set_discord", "on": *on }),
            Change::Updates(on) => json!({ "op": "set_updates", "on": *on }),
            Change::Roman(on) => json!({ "op": "set_roman", "on": *on }),
            Change::Volume(v) => json!({ "op": "set_volume", "volume": json!({ "level": v.level, "muted": v.muted }) }),
            Change::CreateAlbum(title) => json!({ "op": "create_album", "title": title.as_str() }),
            Change::RenameAlbum(id, title) => json!({ "op": "rename_album", "id": *id, "title": title.as_str() }),
            Change::DeleteAlbum(id) => json!({ "op": "delete_album", "id": *id }),
            Change::AddSong(id, song) => json!({ "op": "add_song", "album": *id, "song": song.json() }),
            Change::RemoveSong(id, song) => json!({ "op": "remove_song", "album": *id, "song": song.as_str() }),
            Change::Searched(query) => json!({ "op": "searched", "query": query.as_str() }),
            Change::ForgetSearch(query) => json!({ "op": "forget_search", "query": query.as_str() }),
            Change::ForgetSearches => json!({ "op": "forget_searches" }),
            Change::Keep(songs) => json!({ "op": "keep", "songs": all(songs) }),
            Change::LetGo(ids) => json!({ "op": "let_go", "ids": ids }),
            Change::KeepAlbum(id, on) => json!({ "op": "keep_album", "id": *id, "on": *on }),
            Change::Import(text) => json!({ "op": "import", "text": text.as_str() }),
        }
    }
}

/// Applies a change and returns the new library, plus whether the current song should start over.
/// Takes well under a millisecond, so it is fine on the UI thread.
pub fn apply(change: &Change) -> Result<(Library, bool), Trouble> {
    call(change.json(), |n| {
        let (state, start) = (n.get("state")?, n.get("start")?.as_bool()?);
        let queue = state.get("queue")?;
        let kept = list(state.get("kept")?, Song::read);
        let library = Library {
            kept_ids: kept.iter().map(|x| x.id.clone()).collect(),
            kept,
            saved: list(n.get("saved")?, |id| Some(id.as_str()?.to_owned())).into_iter().collect(),
            queue: list(queue.get("songs")?, Song::read),
            at: queue.get("at").and_then(|v| v.as_u64()).map(|v| v as usize),
            repeat: match queue.get("repeat")?.as_str()? {
                "all" => Repeat::All,
                "one" => Repeat::One,
                _ => Repeat::Off,
            },
            rest: maybe(queue, "rest"),
            artists: list(state.get("artists")?, Link::read),
            folders: list(state.get("folders")?, |f| Some(Folder { id: f.get("id")?.as_u64()?, title: text(f, "title"), place: text(f, "place") })),
            from_folder: queue.get("source").filter(|s| text(*s, "kind") == "folder").and_then(|s| s.get("id")?.as_u64()),
            albums: list(state.get("albums")?, |a| Some(Album {
                id: a.get("id")?.as_u64()?,
                title: text(a, "title"),
                songs: list(a.get("songs")?, Song::read),
                from: text(a, "from"),
                by: text(a, "by"),
                art: text(a, "art"),
                rest: maybe(a, "rest"),
                keep_rest: yes(a, "keep_rest"),
                cut: yes(a, "cut"),
            })),
            searches: list(state.get("searches")?, |q| Some(q.as_str()?.to_owned())),
            volume: { let v = state.get("volume")?; Volume { level: v.get("level")?.as_i64()?, muted: yes(v, "muted") } },
            tune: { let t = state.get("tune")?; Tune { semitones: t.get("semitones")?.as_i64()?, percent: t.get("percent")?.as_i64()? } },
            discord: yes(state, "discord"),
            updates: yes(state, "updates"),
            roman: yes(state, "roman"),
        };
        Some((library, start))
    })
}

/// The text of a file with these albums, for [`Change::Import`] here or on another device.
pub fn export(albums: &[u64]) -> Result<String, Trouble> {
    call(json!({ "op": "export", "albums": albums }), |n| Some(n.as_str()?.to_owned()))
}

/// Puts the current song in the history.
pub fn played() -> Result<(), Trouble> {
    call(json!({ "op": "played" }), |_| Some(()))
}

/// Someone pressed play, perhaps on another network. YouTube may be asked at once, even if it just turned us away.
pub fn ask_again() { call(json!({ "op": "ask_again" }), |_| Some(())).ok(); }

pub fn history(query: &str) -> Result<Vec<Play>, Trouble> {
    call(json!({ "op": "history", "query": query }), |n| {
        Some(list(n, |p| Some(Play { song: Song::read(p.get("song")?)?, at_ms: p.get("at_ms")?.as_u64()? })))
    })
}

/// Test runs set `ACOMUSIC_OFFLINE` so they never ask YouTube for songs, searches or lyrics.
fn offline() -> Result<(), Trouble> {
    #[cfg(feature = "drive")]
    if crate::drive::CUT.load(std::sync::atomic::Ordering::Relaxed) { return Err("can't reach YouTube".into()) }
    if cfg!(feature = "dev") && std::env::var_os("ACOMUSIC_OFFLINE").is_some() { return Err("offline".into()) }
    Ok(())
}

/// These use the network, so they belong on a background thread.
pub fn search(query: &str, kind: Kind) -> Result<Found, Trouble> {
    let kind = match kind {
        Kind::Songs => "songs",
        Kind::Top => "top",
        Kind::Albums => "albums",
        Kind::Artists => "artists",
        Kind::Playlists => "playlists",
        Kind::Videos => "videos",
    };
    ask(json!({ "op": "search", "query": query, "kind": kind }), read_found)
}

/// The page behind a link.
pub fn open(id: &str) -> Result<Opened, Trouble> { ask(json!({ "op": "open", "id": id }), read_opened) }

/// The songs of a list from `next` on.
pub fn rest(next: &str) -> Result<Found, Trouble> { ask(json!({ "op": "rest", "next": next }), read_found) }

/// What a search found after `next`, without those whose ids are in `have`.
pub fn more(next: &str, have: Vec<String>) -> Result<Found, Trouble> {
    let have = Value::Array(have.into_iter().map(Value::from).collect());
    ask(json!({ "op": "more", "next": next, "have": have }), read_found)
}

fn ask<T>(req: Value, read: impl FnOnce(Node<'_>) -> Option<T>) -> Result<T, Trouble> {
    #[cfg(feature = "dev")]
    if let Some(reply) = crate::scenes::saved_reply(&req) { return answer(&reply, read) }
    offline()?;
    call_online(req, read)
}

fn read_piece(n: Node<'_>) -> Option<Piece> {
    Some(Piece { file: text(n, "file").into(), have: n.get("have")?.as_u64()?, bytes: n.get("bytes")?.as_u64()? })
}

/// Fetches the next piece of a song, or nothing when it is whole. A small one when someone waits for sound.
pub fn piece(id: &str, soon: bool) -> Result<Piece, Trouble> {
    let req = json!({ "op": "fetch", "id": id, "soon": soon });
    if cover_file(id).with_extension("m4a").exists() { return call(req, read_piece) }
    offline()?;
    call_online(req, read_piece)
}

/// The same for a song to keep, and with the last piece its cover and lyrics.
pub fn save(song: &Song) -> Result<Piece, Trouble> {
    offline()?;
    call_online(json!({ "op": "save", "song": song.json() }), read_piece)
}

/// Where the cover of a saved song is.
pub fn cover_file(id: &str) -> PathBuf {
    DIR.get().map(|d| d.join("songs").join(format!("{id}.jpg"))).unwrap_or_default()
}

/// Where to keep what is known of the files in a folder.
pub fn folder_file(id: u64) -> PathBuf { DIR.get().map(|d| d.join("folders").join(format!("{id}.json"))).unwrap_or_default() }

/// Those of a saved song come from its file.
pub fn lyrics(song: &Song) -> Result<Lyrics, Trouble> {
    let read = |n: Node<'_>| Some(Lyrics {
        synced: n.get("synced")?.as_bool()?,
        source: text(n, "source"),
        lines: list(n.get("lines")?, |l| Some((l.get("ms")?.as_u64()?, text(l, "text")))),
    });
    let req = json!({ "op": "lyrics", "song": song.json() });
    // An empty file says that none came when the song was saved, and then the core asks again.
    let file = cover_file(&song.id).with_extension("lyrics");
    if std::fs::metadata(file).is_ok_and(|f| f.len() > 0) { return call(req, read) }
    #[cfg(feature = "dev")]
    if let Some(reply) = crate::scenes::saved_lyrics(&song.id) { return answer(&reply, read) }
    offline()?;
    call_online(req, read)
}

/// A Japanese song as someone heard it, in Latin letters, or nothing when nobody typed it. A saved one needs no network.
pub fn sung(song: &Song, lyrics: &Lyrics) -> Result<String, Trouble> {
    let words = Value::Array(lyrics.lines.iter().map(|l| Value::from(l.1.clone())).collect());
    if !cover_file(&song.id).with_extension("sung").exists() { offline()? }
    call_online(json!({ "op": "sung", "song": song.json(), "words": words }), |n| Some(n.as_str()?.to_owned()))
}

/// How Japanese is read. The core gets the file the first time.
pub fn readings() -> Result<Readings, Trouble> {
    let file = call_online(json!({ "op": "readings", "get": offline().is_ok() }), |n| Some(PathBuf::from(n.as_str()?)))?;
    Readings::new(&std::fs::read(&file)?).ok_or_else(|| {
        // Something happened to it since, so the next try gets a new one.
        let _ = std::fs::remove_file(&file);
        "a saved file was damaged".into()
    })
}

/// A version of the app that is newer than the one that runs.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Update {
    pub version: String,
    /// Of the download that fits. Empty when there is none.
    pub sha256: String,
    /// Nobody was told about it yet.
    pub news: bool,
}

/// Looks for one at `from`, the page of all releases. `kind` is how the name of the download that fits ends.
pub fn newer(from: &str, have: &str, kind: &str) -> Result<Option<Update>, Trouble> {
    offline()?;
    call_online(json!({ "op": "newer", "from": from, "have": have, "kind": kind }), |n| {
        if n.is_null() { return Some(None) }
        Some(Some(Update { version: n.get("version")?.as_str()?.into(), sha256: text(n, "sha256"), news: yes(n, "news") }))
    })
}

/// Gets the next piece of its download. The core checks the file once it is whole.
pub fn get_update(from: &str, update: &Update, kind: &str) -> Result<Piece, Trouble> {
    offline()?;
    call_online(json!({ "op": "get_update", "from": from, "version": update.version.as_str(), "kind": kind, "sha256": update.sha256.as_str() }), read_piece)
}

#[cfg(test)]
mod tests;
