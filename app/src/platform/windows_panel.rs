//! The media keys and the panel Windows shows for them, which reach the app whatever is in front.
//! Rune's own media keys only work while its window has focus.

use crate::{App, core::Change, platform::Playing};
use rune::{AppHandle, WindowHandle, raw_window_handle::RawWindowHandle};
use rune_core::com::{ComInterface, ComPtr, ComResult, FreeThreaded, Guid, HResult, IInspectableVtbl, winrt::{TypedEventHandlerCom, ro_get_activation_factory, with_hstring_ref}};
use std::{ffi::c_void, sync::OnceLock};

type This = *mut c_void;
/// A function nobody calls here. It keeps those after it at their place.
type Skip = *const c_void;
type Set<T> = unsafe extern "system" fn(This, T) -> HResult;
type Get<T> = unsafe extern "system" fn(This, *mut T) -> HResult;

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
    _stop: Skip, _set_stop: Skip,
    _pause: Skip, set_pause: Set<u8>,
    _record_forward_rewind: [Skip; 6],
    _previous: Skip, set_previous: Set<u8>,
    _next: Skip, set_next: Set<u8>,
    _channels: [Skip; 4],
    on_button: unsafe extern "system" fn(This, This, *mut i64) -> HResult,
});
interface!(Pressed, PressedTable, 0xb7f47116_a56f_4dc8_9e11_92031f4a87c2, { button: Get<i32> });
interface!(Updater, UpdaterTable, 0x8abbc53e_fa55_4ecf_ad8e_c984e5dd1550, {
    _kind: Skip, set_kind: Set<i32>,
    _id_and_picture: [Skip; 4],
    music: Get<This>,
    _others: [Skip; 4],
    update: unsafe extern "system" fn(This) -> HResult,
});
interface!(Music, MusicTable, 0x6bbf0c59_d0a0_4d26_92a0_f978e1d18e7b, {
    _title: Skip, set_title: Set<This>,
    _album_artist: [Skip; 2],
    _artist: Skip, set_artist: Set<This>,
});

// SAFETY: the SDK marks the class as agile, so any thread may use it.
unsafe impl FreeThreaded for Controls {}

static CONTROLS: OnceLock<ComPtr<Controls>> = OnceLock::new();

/// Call when the window is there. It may be hidden later.
pub fn listen(window: &WindowHandle, app: &AppHandle<App>) {
    let Ok(RawWindowHandle::Win32(w)) = window.with_raw_handle(|h| h.as_raw()) else { return };
    // Without it only the buttons in the app work.
    if let Ok(controls) = connect(w.hwnd.get() as This, app) { CONTROLS.set(controls).ok(); }
}

fn connect(window: This, app: &AppHandle<App>) -> ComResult<ComPtr<Controls>> {
    let factory: ComPtr<Interop> = ro_get_activation_factory("Windows.Media.SystemMediaTransportControls")?;
    let mut raw = std::ptr::null_mut();
    // SAFETY: documented calls. What they return is owned by us, and `Controls` is the interface that was asked for.
    let c = unsafe {
        (factory.vtbl().for_window)(factory.as_raw(), window, &Controls::IID, &mut raw).ok()?;
        ComPtr::<Controls>::from_raw(raw).ok_or(HResult::E_NOINTERFACE)?
    };
    let app = app.clone();
    // SAFETY: the id of the handler for this very event, from the SDK. Its second argument is what was pressed.
    unsafe {
        let pressed = TypedEventHandlerCom::create(Guid::from_u128(0x0557e996_7b23_5bae_aa81_ea0d671143a4), move |_, what| {
            let what = ComPtr::<Pressed>::from_raw_borrowed(&what).ok_or(HResult::E_POINTER)?;
            let mut button = 0;
            (what.vtbl().button)(what.as_raw(), &mut button).ok()?;
            app.update(move |s, _| match button {
                0 => if !s.playback.is_on() { s.toggle() },
                1 => if s.playback.is_on() { s.toggle() },
                6 => s.change(Change::Next),
                7 => s.previous(),
                _ => {}
            });
            Ok(())
        });
        let (t, this) = (c.vtbl(), c.as_raw());
        (t.on_button)(this, pressed.as_raw(), &mut 0).ok()?;
        for set in [t.set_play, t.set_pause, t.set_previous, t.set_next, t.set_enabled] { set(this, 1).ok()? }
    }
    Ok(c)
}

/// Fills the panel.
pub fn show(now: &Playing) {
    let Some(controls) = CONTROLS.get() else { return };
    // 2 is stopped. A song that failed has to say so, or the key would ask to pause it instead of trying again.
    // SAFETY: a documented call.
    if now.loaded { fill(controls, now).ok(); } else { unsafe { (controls.vtbl().set_status)(controls.as_raw(), 2) }; }
}

fn fill(c: &ComPtr<Controls>, now: &Playing) -> ComResult<()> {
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
        (updater.vtbl().update)(updater.as_raw()).ok()?;
        // 3 is playing, 4 is paused. A song that loads counts as on, or the next press of the key would say play again.
        (c.vtbl().set_status)(c.as_raw(), if now.on { 3 } else { 4 }).ok()
    }
}
