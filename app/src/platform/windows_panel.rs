//! The media keys and the panel Windows shows for them, which reach the app whatever is in front.
//! Rune's own media keys only work while its window has focus.

use crate::{App, core::Repeat, hang::Alarm, platform::{Playing, cover::{self, Bytes, Cover}}, remote::Ask};
use rune::{AppHandle, WindowHandle, raw_window_handle::RawWindowHandle};
use rune_core::com::{ComInterface, ComPtr, ComResult, FreeThreaded, Guid, HResult, IInspectableVtbl, IUnknown, winrt::{TypedEventHandlerCom, ro_activate_instance, ro_get_activation_factory, with_hstring_ref}};
use std::{ffi::c_void, sync::{Arc, Mutex, OnceLock}, time::{Duration, Instant}};

type This = *mut c_void;
/// A function nobody calls here. It keeps those after it at their place.
type Skip = *const c_void;
type Set<T> = unsafe extern "system" fn(This, T) -> HResult;
type Get<T> = unsafe extern "system" fn(This, *mut T) -> HResult;
type On = unsafe extern "system" fn(This, This, *mut i64) -> HResult;

/// One of Windows' interfaces, with its functions in the order of `windows.media.idl` in the SDK.
macro_rules! interface {
    ($name:ident, $table:ident, $id:literal, { $($field:ident: $kind:ty),* $(,)? }) => {
        #[repr(C)]
        struct $table { base: IInspectableVtbl, $($field: $kind),* }
        struct $name;
        // SAFETY: the id and the order of the functions are those of the SDK.
        unsafe impl ComInterface for $name {
            type Vtbl = $table;
            const IID: Guid = Guid::from_u128($id);
        }
    };
}

interface!(Interop, InteropTable, 0xddb0472d_c911_4a1f_86d9_dc3d71a95f5a, {
    for_window: unsafe extern "system" fn(This, This, *const Guid, *mut This) -> HResult,
});
interface!(Controls, ControlsTable, 0x99fa3ff4_1742_42a6_902e_087d41f965ec, {
    _status: Skip, set_status: Set<i32>,
    updater: Get<This>, _sound_level: Skip,
    _enabled: Skip, set_enabled: Set<u8>,
    _play: Skip, set_play: Set<u8>,
    _stop: Skip, set_stop: Set<u8>,
    _pause: Skip, set_pause: Set<u8>,
    _record_forward_rewind: [Skip; 6],
    _previous: Skip, set_previous: Set<u8>,
    _next: Skip, set_next: Set<u8>,
    _channels: [Skip; 4],
    on_button: On,
});
interface!(Controls2, Controls2Table, 0xea98d2f6_7f3c_4af2_a586_72889808efb1, {
    _repeat: Skip, set_repeat: Set<i32>,
    _shuffle: [Skip; 2],
    _rate: Skip, set_rate: Set<f64>,
    set_timeline: Set<This>,
    on_jump: On, _off_jump: Skip,
    _rate_and_shuffle_wishes: [Skip; 4],
    on_repeat: On, _off_repeat: Skip,
});
// Each tells what was asked for: a button, a place in the song, a way to repeat.
interface!(Pressed, PressedTable, 0xb7f47116_a56f_4dc8_9e11_92031f4a87c2, { button: Get<i32> });
interface!(Jumped, JumpedTable, 0xb4493f88_eb28_4961_9c14_335e44f3e125, { to: Get<i64> });
interface!(Repeated, RepeatedTable, 0xea137efa_d852_438e_882b_c990109a78f4, { mode: Get<i32> });
// Times are in steps of 100 ns.
interface!(Timeline, TimelineTable, 0x5125316a_c3a2_475b_8507_93534dc88f15, {
    _start: Skip, set_start: Set<i64>,
    _end: Skip, set_end: Set<i64>,
    _first: Skip, set_first: Set<i64>,
    _last: Skip, set_last: Set<i64>,
    _at: Skip, set_at: Set<i64>,
});
interface!(Updater, UpdaterTable, 0x8abbc53e_fa55_4ecf_ad8e_c984e5dd1550, {
    _kind: Skip, set_kind: Set<i32>,
    _id: [Skip; 2],
    _picture: Skip, set_picture: Set<This>,
    music: Get<This>,
    _others: [Skip; 4],
    update: unsafe extern "system" fn(This) -> HResult,
});
interface!(Music, MusicTable, 0x6bbf0c59_d0a0_4d26_92a0_f978e1d18e7b, {
    _title: Skip, set_title: Set<This>,
    _album_artist: [Skip; 2],
    _artist: Skip, set_artist: Set<This>,
});

interface!(Music2, Music2Table, 0x00368462_97d3_44b9_b00f_008afcefaf18, { _album: Skip, set_album: Set<This> });
interface!(Pictures, PicturesTable, 0x857309dc_3fbf_4e7d_986f_ef3b1a07a964, {
    _from_file: Skip, _from_link: Skip,
    from_stream: unsafe extern "system" fn(This, This, *mut This) -> HResult,
});

/// `IRandomAccessStream`, Windows' newer kind of stream.
const STREAM: Guid = Guid::from_u128(0x905a0fe1_bc53_11df_8c49_001e4fc686da);

#[link(name = "shlwapi")]
unsafe extern "system" { fn SHCreateMemStream(bytes: *const u8, size: u32) -> This; }
#[link(name = "shcore")]
unsafe extern "system" { fn CreateRandomAccessStreamOverStream(stream: This, options: i32, id: *const Guid, out: *mut This) -> HResult; }

// SAFETY: the SDK marks the class as agile, so any thread may use it.
unsafe impl FreeThreaded for Controls {}

struct Panel {
    controls: ComPtr<Controls>,
    app: AppHandle<App>,
    cover: Cover<fn(&str) -> Option<Vec<u8>>>,
    /// The song and cover it shows.
    shown: Mutex<Option<(String, Option<Bytes>)>>,
    /// Windows doesn't move the time along by itself, so it is told now and then.
    clock: Alarm,
}

static PANEL: OnceLock<Panel> = OnceLock::new();
/// As often as Microsoft asks for.
const TICK: Duration = Duration::from_secs(5);

/// Call when the window is there. It may be hidden later.
pub fn listen(window: &WindowHandle, app: &AppHandle<App>) {
    let Ok(RawWindowHandle::Win32(w)) = window.with_raw_handle(|h| h.as_raw()) else { return };
    // Without it only the buttons in the app work.
    let Ok(controls) = connect(w.hwnd.get() as This, app) else { return };
    let clock = { let app = app.clone(); Alarm::new(move || cover::tell_again(&app)) };
    PANEL.set(Panel { controls, app: app.clone(), cover: Cover::new(cover::read), shown: Mutex::new(None), clock }).ok();
}

/// Has `add` call back with what someone asked for. `id` is that of the handler for this very event, from the SDK, and `read`
/// gets the ask out of the event's second argument.
fn on<T: ComInterface>(this: This, add: On, id: u128, app: &AppHandle<App>, read: impl Fn(&ComPtr<T>) -> ComResult<Option<Ask>> + Send + Sync + 'static) -> ComResult<()> {
    let app = app.clone();
    // SAFETY: Windows hands over an object with the interface `T`, which it keeps during the call. It holds on to the handler.
    unsafe {
        let handler = TypedEventHandlerCom::create(Guid::from_u128(id), move |_, what| {
            let what = ComPtr::<T>::from_raw_borrowed(&what).ok_or(HResult::E_POINTER)?;
            if let Some(ask) = read(what)? { app.update(move |s, _| s.obey(ask)) }
            Ok(())
        });
        add(this, handler.as_raw(), &mut 0).ok()
    }
}

/// What a getter of an event tells.
fn get<T: Default>(this: This, get: Get<T>) -> ComResult<T> {
    let mut value = T::default();
    // SAFETY: a documented getter, called with the object it is from.
    unsafe { get(this, &mut value).ok()? };
    Ok(value)
}

fn connect(window: This, app: &AppHandle<App>) -> ComResult<ComPtr<Controls>> {
    let factory: ComPtr<Interop> = ro_get_activation_factory("Windows.Media.SystemMediaTransportControls")?;
    let mut raw = std::ptr::null_mut();
    // SAFETY: documented calls. What they return is owned by us, and `Controls` is the interface that was asked for.
    let c = unsafe {
        (factory.vtbl().for_window)(factory.as_raw(), window, &Controls::IID, &mut raw).ok()?;
        ComPtr::<Controls>::from_raw(raw).ok_or(HResult::E_NOINTERFACE)?
    };
    let (t, this) = (c.vtbl(), c.as_raw());
    on::<Pressed>(this, t.on_button, 0x0557e996_7b23_5bae_aa81_ea0d671143a4, app, |what| {
        Ok(match get(what.as_raw(), what.vtbl().button)? {
            0 => Some(Ask::Play),
            1 => Some(Ask::Pause),
            2 => Some(Ask::Stop),
            6 => Some(Ask::Next),
            7 => Some(Ask::Previous),
            _ => None,
        })
    })?;
    // Older ones have no time line and no repeat.
    if let Ok(c2) = c.cast::<Controls2>() {
        let (t, this) = (c2.vtbl(), c2.as_raw());
        on::<Jumped>(this, t.on_jump, 0x44e34f15_bdc0_50a7_ace4_39e91fb753f1, app, |what| {
            Ok(Some(Ask::To(get(what.as_raw(), what.vtbl().to)? as f64 / 1e7)))
        })?;
        on::<Repeated>(this, t.on_repeat, 0xa6214bde_02d5_55b3_ab0d_c6031be70da1, app, |what| {
            Ok(Some(Ask::Repeat(match get(what.as_raw(), what.vtbl().mode)? { 1 => Repeat::One, 2 => Repeat::All, _ => Repeat::Off })))
        })?;
    }
    // SAFETY: documented setters.
    unsafe { for set in [t.set_play, t.set_pause, t.set_stop, t.set_previous, t.set_enabled] { set(this, 1).ok()? } }
    Ok(c)
}

/// Fills the panel.
pub fn show(now: &Playing) {
    let Some(panel) = PANEL.get() else { return };
    let c = &panel.controls;
    // 2 is stopped. A song that failed has to say so, or the key would ask to pause it instead of trying again.
    // SAFETY: a documented call.
    if !now.loaded { unsafe { (c.vtbl().set_status)(c.as_raw(), 2) }; return }
    let art = panel.cover.of(&now.song.id, &now.cover, || if let Some(panel) = PANEL.get() { cover::tell_again(&panel.app) });
    let mut shown = panel.shown.lock().unwrap();
    // Only for another song or cover, because the panel draws all of it anew.
    let same = shown.as_ref().is_some_and(|(song, old)| *song == now.song.id && match (old, &art) {
        (Some(old), Some(art)) => Arc::ptr_eq(old, art),
        (old, art) => old.is_none() && art.is_none(),
    });
    if !same && describe(c, now, art.as_deref()).is_ok() { *shown = Some((now.song.id.clone(), art)) }
    state(c, now).ok();
    if let Ok(c) = c.cast::<Controls2>() { time(&c, now).ok(); }
    if now.pace() > 0.0 { panel.clock.set(Instant::now() + TICK) }
}

/// The song: its names and its cover.
fn describe(c: &ComPtr<Controls>, now: &Playing, art: Option<&Vec<u8>>) -> ComResult<()> {
    let (mut updater, mut music) = (std::ptr::null_mut(), std::ptr::null_mut());
    // SAFETY: documented calls, and what they return is owned by us. A text is copied during the call it is given to.
    unsafe {
        (c.vtbl().updater)(c.as_raw(), &mut updater).ok()?;
        let updater = ComPtr::<Updater>::from_raw(updater).ok_or(HResult::E_POINTER)?;
        // 1 is music.
        (updater.vtbl().set_kind)(updater.as_raw(), 1).ok()?;
        (updater.vtbl().music)(updater.as_raw(), &mut music).ok()?;
        let music = ComPtr::<Music>::from_raw(music).ok_or(HResult::E_POINTER)?;
        with_hstring_ref(&now.song.title, |s| (music.vtbl().set_title)(music.as_raw(), s).ok())?;
        with_hstring_ref(&now.song.artist, |s| (music.vtbl().set_artist)(music.as_raw(), s).ok())?;
        if let Ok(music) = music.cast::<Music2>() { with_hstring_ref(&now.song.album, |s| (music.vtbl().set_album)(music.as_raw(), s).ok())? }
        // Without one, the cover of the song before goes away.
        let picture = art.and_then(|art| picture(art).ok());
        (updater.vtbl().set_picture)(updater.as_raw(), picture.as_ref().map_or(std::ptr::null_mut(), |p| p.as_raw())).ok()?;
        (updater.vtbl().update)(updater.as_raw()).ok()
    }
}

fn picture(bytes: &[u8]) -> ComResult<ComPtr<IUnknown>> {
    let pictures: ComPtr<Pictures> = ro_get_activation_factory("Windows.Storage.Streams.RandomAccessStreamReference")?;
    let (mut stream, mut picture) = (std::ptr::null_mut(), std::ptr::null_mut());
    // SAFETY: documented calls, and what they return is owned by us. The first one copies the bytes.
    unsafe {
        let memory = ComPtr::<IUnknown>::from_raw(SHCreateMemStream(bytes.as_ptr(), bytes.len() as u32)).ok_or(HResult::E_POINTER)?;
        CreateRandomAccessStreamOverStream(memory.as_raw(), 0, &STREAM, &mut stream).ok()?;
        let stream = ComPtr::<IUnknown>::from_raw(stream).ok_or(HResult::E_POINTER)?;
        (pictures.vtbl().from_stream)(pictures.as_raw(), stream.as_raw(), &mut picture).ok()?;
        ComPtr::from_raw(picture).ok_or(HResult::E_POINTER)
    }
}

/// Whether it plays, and what can be pressed.
fn state(c: &ComPtr<Controls>, now: &Playing) -> ComResult<()> {
    // SAFETY: documented setters.
    unsafe {
        (c.vtbl().set_next)(c.as_raw(), now.next.into()).ok()?;
        // 3 is playing, 4 is paused. A song that loads counts as on, or the next press of the key would say play again.
        (c.vtbl().set_status)(c.as_raw(), if now.on { 3 } else { 4 }).ok()
    }
}

fn time(c: &ComPtr<Controls2>, now: &Playing) -> ComResult<()> {
    let line: ComPtr<Timeline> = ro_activate_instance("Windows.Media.SystemMediaTransportControlsTimelineProperties")?;
    let steps = |secs: f64| (secs * 1e7) as i64;
    let (l, this) = (line.vtbl(), line.as_raw());
    // SAFETY: documented setters. The controls copy what the time line says.
    unsafe {
        for (set, secs) in [(l.set_start, 0.0), (l.set_end, now.length), (l.set_first, 0.0), (l.set_last, now.length), (l.set_at, now.at.min(now.length))] { set(this, steps(secs)).ok()? }
        (c.vtbl().set_repeat)(c.as_raw(), match now.repeat { Repeat::Off => 0, Repeat::One => 1, Repeat::All => 2 }).ok()?;
        // While it waits for bytes the time stands still. 0 is not a speed here.
        (c.vtbl().set_rate)(c.as_raw(), now.speed).ok()?;
        (c.vtbl().set_timeline)(c.as_raw(), this).ok()
    }
}
