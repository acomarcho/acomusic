//! MPRIS, how a Linux desktop, its media keys and `playerctl` talk to a music player: an object on the session's
//! D-Bus with what is on and what can be asked for. https://specifications.freedesktop.org/mpris-spec/latest/
//!
//! Volume and Shuffle aren't there. Both may be left out, and shuffle isn't something to turn on or off in this app.

use crate::{App, core::{Repeat, Song}, platform::Playing, remote::Ask};
use rune::AppHandle;
use rune_dbus::{CallContext, Connection, DbusDecode, Decoder, EncodedBody, Interface, MethodError, ObjectPath, PollSource, Signature, Value, VarDict, Wakeup, poll_until};
use std::{sync::{Arc, Mutex, OnceLock}, time::{Duration, Instant}};

const PATH: &str = "/org/mpris/MediaPlayer2";
const NAME: &str = "org.mpris.MediaPlayer2.acomusic";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";
const PATIENCE: Duration = Duration::from_secs(5);
/// Desktops count the time by themselves. Further off than this, in seconds, they are told.
const OFF: f64 = 0.3;

type Reply<T> = Result<T, MethodError>;

/// What was last shown, and when.
#[derive(Clone)]
struct Now { song: Song, cover: String, loaded: bool, on: bool, at: f64, pace: f64, length: f64, speed: f64, next: bool, repeat: Repeat, since: Instant }

struct Desk { now: Mutex<Now>, news: Wakeup }

static DESK: OnceLock<Arc<Desk>> = OnceLock::new();

/// Shows up on the session's bus. Without one, only the buttons and keys in the app work.
pub fn start(app: &AppHandle<App>) {
    let Ok(news) = Wakeup::new() else { return };
    let nothing = Now {
        song: Song::default(), cover: String::new(), loaded: false, on: false, at: 0.0, pace: 0.0, length: 0.0, speed: 1.0, next: false, repeat: Repeat::Off,
        since: Instant::now(),
    };
    let desk = DESK.get_or_init(|| Arc::new(Desk { now: Mutex::new(nothing), news })).clone();
    let app = app.clone();
    std::thread::spawn(move || if let Err(why) = serve(&desk, &app) { eprintln!("no media controls: {why}") });
}

pub fn show(now: &Playing) {
    let Some(desk) = DESK.get() else { return };
    *desk.now.lock().unwrap() = Now {
        song: now.song.clone(), cover: link(&now.cover), loaded: now.loaded, on: now.on, at: now.at, pace: now.pace(), length: now.length, speed: now.speed,
        next: now.next, repeat: now.repeat, since: Instant::now(),
    };
    desk.news.wake();
}

fn serve(desk: &Arc<Desk>, app: &AppHandle<App>) -> rune_dbus::Result<()> {
    let bus = Connection::session()?;
    bus.serve_at(PATH, Root(app.clone()));
    let ask = { let app = app.clone(); move |ask| app.update(move |s: &mut App, _| s.obey(ask)) };
    bus.serve_at(PATH, Player { desk: desk.clone(), ask });
    // 4 is not to wait in line for a name that is taken, and 1 is the answer of who got it.
    if bus.request_name(NAME, 4, PATIENCE)? != 1 { bus.request_name(&format!("{NAME}.instance{}", std::process::id()), 4, PATIENCE)?; }
    let mut told = desk.now.lock().unwrap().clone();
    while !bus.is_closed() {
        desk.news.clear();
        let now = desk.now.lock().unwrap().clone();
        let news = changes(&told, &now);
        // A title that D-Bus can't carry is no reason to stop for good.
        if !news.is_empty() && let Err(why) = bus.emit_properties_changed(PATH, PLAYER, news, &[]) { eprintln!("media controls: {why}") }
        if jumped(&told, &now) { bus.emit_signal(None, PATH, PLAYER, "Seeked", &(micros(now.at),))? }
        told = believed(&told, now);
        bus.pump_incoming()?;
        poll_until(&mut [PollSource::read(bus.as_fd()), PollSource::read(desk.news.as_fd())], None)?;
    }
    Ok(())
}

fn micros(secs: f64) -> i64 { (secs * 1e6) as i64 }

/// A link to a file may have spaces and letters that a link can't have.
fn link(cover: &str) -> String {
    let Some(file) = cover.strip_prefix("file://") else { return cover.to_owned() };
    let escaped = file.bytes().map(|b| if b.is_ascii_alphanumeric() || b"/-_.~".contains(&b) { char::from(b).to_string() } else { format!("%{b:02X}") });
    format!("file://{}", escaped.collect::<String>())
}

/// The song as an object, whose name may only have letters, digits and underscores.
fn track(id: &str) -> ObjectPath {
    if id.is_empty() { return ObjectPath::from_static("/org/mpris/MediaPlayer2/TrackList/NoTrack") }
    let name = id.bytes().map(|b| if b.is_ascii_alphanumeric() { char::from(b).to_string() } else { format!("_{b:02x}") });
    ObjectPath::from_string_unchecked(format!("/dev/acomusic/app/song/{}", name.collect::<String>()))
}

impl Now {
    /// Where the song is by now.
    fn time(&self) -> f64 {
        let at = self.at + self.since.elapsed().as_secs_f64() * self.pace;
        if self.length > 0.0 { at.min(self.length) } else { at }
    }

    /// All there is to know but the position, which nobody is told of when it only moves on.
    fn properties(&self) -> VarDict {
        let here = !self.song.id.is_empty();
        // Not a `VarDict`, which has another order each time, so the same song would look like a change.
        let mut song: Vec<(Value, Value)> = vec![("mpris:trackid".into(), track(&self.song.id).into())];
        if self.length > 0.0 { song.push(("mpris:length".into(), micros(self.length).into())) }
        for (key, text) in [("xesam:title", &self.song.title), ("xesam:album", &self.song.album), ("mpris:artUrl", &self.cover)] {
            if !text.is_empty() { song.push((key.into(), text.as_str().into())) }
        }
        if !self.song.artist.is_empty() { song.push(("xesam:artist".into(), vec![self.song.artist.clone()].into())) }
        let all: [(&str, Value); 13] = [
            // A song that waits for bytes counts as on, or the next press would ask for play and nobody could stop it.
            ("PlaybackStatus", if self.on { "Playing" } else if self.loaded { "Paused" } else { "Stopped" }.into()),
            ("LoopStatus", match self.repeat { Repeat::Off => "None", Repeat::All => "Playlist", Repeat::One => "Track" }.into()),
            ("Rate", self.speed.into()),
            ("MinimumRate", 0.5.into()),
            ("MaximumRate", 2.0.into()),
            ("Metadata", Value::Dict(Signature::from_static("s"), Signature::from_static("v"), song)),
            ("CanGoNext", self.next.into()),
            ("CanGoPrevious", here.into()),
            ("CanPlay", here.into()),
            ("CanPause", here.into()),
            ("CanSeek", (here && self.length > 0.0).into()),
            ("CanControl", true.into()),
            ("Position", micros(self.time()).into()),
        ];
        all.into_iter().map(|(name, value)| (name.to_owned(), value)).collect()
    }
}

fn changes(told: &Now, now: &Now) -> VarDict {
    let before = told.properties();
    now.properties().into_iter().filter(|(name, value)| name != "Position" && before.get(name) != Some(value)).collect()
}

/// Where a desktop thinks the song is by now.
fn thought(told: &Now, now: &Now) -> f64 {
    if told.song.id != now.song.id { return 0.0 }
    told.at + if told.on { (now.since - told.since).as_secs_f64() * told.speed } else { 0.0 }
}

/// The time isn't there, after a jump or a wait for bytes.
fn jumped(told: &Now, now: &Now) -> bool { (thought(told, now) - now.at).abs() > OFF }

/// What a desktop knows once it was told. Small errors in the time stay, so that many of them add up to one worth telling.
fn believed(told: &Now, now: Now) -> Now { if jumped(told, &now) { now } else { Now { at: thought(told, &now), ..now } } }

struct Root(AppHandle<App>);

impl Interface for Root {
    fn name(&self) -> &'static str { "org.mpris.MediaPlayer2" }

    fn call(&self, _: &CallContext<'_>, member: &str, _: &mut Decoder<'_>) -> Reply<EncodedBody> {
        match member {
            "Raise" => self.0.open(),
            "Quit" => self.0.update(|_, tx| tx.quit()),
            _ => return Err(MethodError::unknown_method(member)),
        }
        Ok(EncodedBody::empty())
    }

    fn introspect_methods(&self, out: &mut String) { out.push_str("<method name=\"Raise\"/><method name=\"Quit\"/>\n") }

    rune_dbus::dbus_properties!(self, get: {
        "CanQuit": "b" => Ok::<_, MethodError>(true),
        "CanRaise": "b" => Ok::<_, MethodError>(true),
        "HasTrackList": "b" => Ok::<_, MethodError>(false),
        "Identity": "s" => Ok::<_, MethodError>("acomusic"),
        "DesktopEntry": "s" => Ok::<_, MethodError>("acomusic"),
        "SupportedUriSchemes": "as" => Ok::<_, MethodError>(Vec::<String>::new()),
        "SupportedMimeTypes": "as" => Ok::<_, MethodError>(Vec::<String>::new()),
    });
}

/// `ask` hands on what someone asked for.
struct Player<F> { desk: Arc<Desk>, ask: F }

impl<F: Fn(Ask) + Send + Sync + 'static> Player<F> {
    fn now(&self) -> Now { self.desk.now.lock().unwrap().clone() }

    /// What a call asks for. `None` for one that the rules say to ignore.
    fn asks(&self, member: &str, args: &mut Decoder<'_>) -> Reply<Option<Ask>> {
        Ok(Some(match member {
            "PlayPause" => Ask::PlayPause,
            "Play" => Ask::Play,
            "Pause" => Ask::Pause,
            "Stop" => Ask::Stop,
            "Next" => Ask::Next,
            "Previous" => Ask::Previous,
            "Seek" => Ask::By(i64::decode(args)? as f64 / 1e6),
            "SetPosition" => {
                let (song, to, now) = (ObjectPath::decode(args)?, i64::decode(args)? as f64 / 1e6, self.now());
                // Meant for the song before, or outside of this one.
                if song != track(&now.song.id) || to < 0.0 || to > now.length { return Ok(None) }
                Ask::To(to)
            }
            "OpenUri" => return Err(MethodError::not_supported("acomusic opens no links")),
            _ => return Err(MethodError::unknown_method(member)),
        }))
    }

    fn sets(&self, name: &str, value: &Value) -> Option<Reply<Ask>> {
        let ask = match name {
            "LoopStatus" => match value.as_str() {
                Some("None") => Some(Ask::Repeat(Repeat::Off)),
                Some("Playlist") => Some(Ask::Repeat(Repeat::All)),
                Some("Track") => Some(Ask::Repeat(Repeat::One)),
                _ => None,
            },
            // The rules want a pause for 0.
            "Rate" => value.as_f64().filter(|speed| *speed >= 0.0).map(|speed| if speed == 0.0 { Ask::Pause } else { Ask::Speed(speed) }),
            _ => return None,
        };
        Some(ask.ok_or_else(|| MethodError::invalid_args(name)))
    }
}

impl<F: Fn(Ask) + Send + Sync + 'static> Interface for Player<F> {
    fn name(&self) -> &'static str { PLAYER }

    fn call(&self, _: &CallContext<'_>, member: &str, args: &mut Decoder<'_>) -> Reply<EncodedBody> {
        // With no song there is nothing to do any of it with.
        if let Some(ask) = self.asks(member, args)? && !self.now().song.id.is_empty() { (self.ask)(ask) }
        Ok(EncodedBody::empty())
    }

    fn get_property(&self, name: &str) -> Option<Reply<Value>> { self.now().properties().remove(name).map(Ok) }
    fn get_all_properties(&self, out: &mut VarDict) { out.extend(self.now().properties()) }
    fn set_property(&self, name: &str, value: Value) -> Option<Reply<()>> { self.sets(name, &value).map(|ask| ask.map(&self.ask)) }

    fn expected_method_signature(&self, member: &str) -> Option<&'static str> {
        Some(match member { "Seek" => "x", "SetPosition" => "ox", "OpenUri" => "s", _ => "" })
    }

    fn introspect_methods(&self, out: &mut String) {
        for name in ["Next", "Previous", "Pause", "PlayPause", "Stop", "Play"] { *out += &format!("<method name=\"{name}\"/>\n") }
        *out += r#"<method name="Seek"><arg name="Offset" type="x" direction="in"/></method>
<method name="SetPosition"><arg name="TrackId" type="o" direction="in"/><arg name="Position" type="x" direction="in"/></method>
<method name="OpenUri"><arg name="Uri" type="s" direction="in"/></method>
<signal name="Seeked"><arg name="Position" type="x"/></signal>
"#;
    }

    fn introspect_properties(&self, out: &mut String) {
        for (name, value) in self.now().properties() {
            let access = if ["LoopStatus", "Rate"].contains(&name.as_str()) { "readwrite" } else { "read" };
            let kind = value.value_signature().unwrap_or(Signature::from_static("v"));
            *out += &format!("<property name=\"{name}\" type=\"{}\" access=\"{access}\"/>\n", kind.as_str());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now() -> Now {
        let song = Song { id: "0_M2JX-Olv8".into(), title: "Feather".into(), artist: "Nujabes".into(), album: "Modal Soul".into(), secs: 176, art: String::new() };
        Now { song, cover: "https://x/y=w544-h544".into(), loaded: true, on: true, at: 10.0, pace: 1.5, length: 176.0, speed: 1.5, next: true, repeat: Repeat::Off, since: Instant::now() }
    }

    /// The same, told this many seconds later.
    fn later(now: &Now, secs: f64, at: f64) -> Now { Now { at, since: now.since + Duration::from_secs_f64(secs), ..now.clone() } }

    fn names(news: VarDict) -> Vec<String> { let mut names: Vec<_> = news.into_keys().collect(); names.sort(); names }

    fn player(now: Now) -> (Player<impl Fn(Ask) + Send + Sync + 'static>, Arc<Mutex<Vec<Ask>>>) {
        let asked = Arc::new(Mutex::new(vec![]));
        let all = asked.clone();
        (Player { desk: Arc::new(Desk { now: Mutex::new(now), news: Wakeup::new().unwrap() }), ask: move |ask| all.lock().unwrap().push(ask) }, asked)
    }

    fn ask(p: &Player<impl Fn(Ask) + Send + Sync + 'static>, member: &str, args: EncodedBody) -> Option<Ask> {
        p.asks(member, &mut Decoder::new(&args.bytes, false, &[])).unwrap()
    }

    #[test]
    fn a_desktop_gets_all_there_is_to_know() {
        let all = now().properties();
        let Value::Dict(_, _, song) = &all["Metadata"] else { panic!() };
        let song: std::collections::HashMap<_, _> = song.iter().map(|(k, v)| (k.as_str().unwrap(), v.unwrap_variants())).collect();
        assert_eq!(song["mpris:trackid"].as_object_path().unwrap().as_str(), "/dev/acomusic/app/song/0_5fM2JX_2dOlv8");
        rune_dbus::validate_object_path(track("0_M2JX-Olv8").as_str()).unwrap();
        assert_eq!((song["mpris:length"].as_i64(), song["mpris:artUrl"].as_str()), (Some(176_000_000), Some("https://x/y=w544-h544")));
        assert_eq!((song["xesam:title"].as_str(), song["xesam:album"].as_str()), (Some("Feather"), Some("Modal Soul")));
        assert_eq!((all["PlaybackStatus"].as_str(), all["Rate"].as_f64()), (Some("Playing"), Some(1.5)));
        let none = Now { song: Song::default(), loaded: false, on: false, next: false, length: 0.0, ..now() }.properties();
        for can in ["CanPlay", "CanPause", "CanSeek", "CanGoNext", "CanGoPrevious"] { assert_eq!((all[can].as_bool(), none[can].as_bool()), (Some(true), Some(false)), "{can}") }
        assert_eq!(none["PlaybackStatus"].as_str(), Some("Stopped"));
    }

    #[test]
    fn only_what_changed_is_told_and_a_jump_apart_from_it() {
        let a = now();
        let same = later(&a, 4.0, 16.0);
        assert!(names(changes(&a, &same)).is_empty() && !jumped(&a, &same), "at its speed");
        let sought = later(&a, 4.0, 90.0);
        assert!(names(changes(&a, &sought)).is_empty() && jumped(&a, &sought));
        // A desktop knows nothing of a wait, and is told where the music is once it goes on.
        let waits = Now { pace: 0.0, ..later(&a, 2.0, 13.0) };
        assert!(names(changes(&a, &waits)).is_empty() && !jumped(&a, &waits));
        assert!(jumped(&waits, &later(&a, 5.0, 13.0)));
        // Each of these waits is too short to tell, but not all of them together.
        let short = believed(&a, later(&a, 2.0, 12.8));
        assert!(!jumped(&a, &short) && jumped(&short, &later(&a, 4.0, 15.6)));
        let paused = Now { on: false, pace: 0.0, ..later(&a, 2.0, 13.0) };
        assert_eq!(names(changes(&a, &paused)), ["PlaybackStatus"]);
        assert!(!jumped(&a, &paused) && !jumped(&paused, &later(&a, 60.0, 13.0)));
        let last = Now { next: false, repeat: Repeat::One, song: Song { id: "x".into(), ..a.song.clone() }, ..later(&a, 5.0, 0.0) };
        assert_eq!(names(changes(&a, &last)), ["CanGoNext", "LoopStatus", "Metadata"]);
        assert!(!jumped(&a, &last), "a new song begins at 0");
    }

    #[test]
    fn calls_become_what_the_app_knows() {
        let (p, asked) = player(now());
        let to = |id: &str, at: i64| EncodedBody::encode(&(track(id), at)).unwrap();
        assert_eq!(ask(&p, "SetPosition", to("0_M2JX-Olv8", 30_500_000)), Some(Ask::To(30.5)));
        for (id, at) in [("another", 5), ("0_M2JX-Olv8", -1), ("0_M2JX-Olv8", 177_000_000)] { assert_eq!(ask(&p, "SetPosition", to(id, at)), None) }
        assert_eq!(ask(&p, "Seek", EncodedBody::encode(&(-5_000_000i64,)).unwrap()), Some(Ask::By(-5.0)));
        assert!(p.asks("Dance", &mut Decoder::new(&[], false, &[])).is_err());
        for (name, value) in [("LoopStatus", Value::from("Track")), ("Rate", 1.25.into()), ("Rate", 0.0.into())] { p.set_property(name, value).unwrap().unwrap() }
        assert_eq!(*asked.lock().unwrap(), [Ask::Repeat(Repeat::One), Ask::Speed(1.25), Ask::Pause]);
        assert!(p.set_property("LoopStatus", "Sideways".into()).unwrap().is_err() && p.set_property("CanSeek", true.into()).is_none());
    }

    #[test]
    fn a_saved_cover_is_a_proper_link() {
        assert_eq!(link("file:///home/Zoë B/a-b_c.jpg"), "file:///home/Zo%C3%AB%20B/a-b_c.jpg");
        assert_eq!(link("https://x/y=w544"), "https://x/y=w544");
    }
}
