//! The Now Playing panel and the media keys, which reach the app whatever is in front.
//! Rune's own media keys only work while its window has focus.

use crate::{App, core::Change, platform::Playing};
use rune::AppHandle;
use rune_objc::{AnyObject, BOOL, NSInteger, NSString, NSUInteger, RcBlock, autoreleasepool, class, from_objc_bool, msg_send};

type Id = *const AnyObject;

#[link(name = "MediaPlayer", kind = "framework")]
unsafe extern "C" {
    static MPMediaItemPropertyTitle: Id;
    static MPMediaItemPropertyArtist: Id;
    static MPMediaItemPropertyPlaybackDuration: Id;
    static MPNowPlayingInfoPropertyElapsedPlaybackTime: Id;
    static MPNowPlayingInfoPropertyPlaybackRate: Id;
}

/// Call once, on the main thread.
pub fn listen(app: &AppHandle<App>) {
    let on = |command: Id, act: fn(&mut App, f64)| {
        let app = app.clone();
        let block: RcBlock<dyn Fn(Id) -> NSInteger> = RcBlock::new(move |event: Id| {
            // SAFETY: only the position command's event is asked for a position.
            let to: f64 = unsafe {
                let seeks: BOOL = msg_send![event, isKindOfClass: class!(MPChangePlaybackPositionCommandEvent)];
                if from_objc_bool(seeks) { msg_send![event, positionTime] } else { 0.0 }
            };
            app.update(move |s, _| act(s, to));
            0
        });
        // SAFETY: a documented call; the command keeps its own copy of the block.
        let _: Id = unsafe { msg_send![command, addTargetWithHandler: &*block] };
    };
    // SAFETY: documented getters on a shared object that lives as long as the app.
    unsafe {
        let center: Id = msg_send![class!(MPRemoteCommandCenter), sharedCommandCenter];
        on(msg_send![center, togglePlayPauseCommand], |s, _| s.toggle());
        on(msg_send![center, playCommand], |s, _| if !s.is_on() { s.toggle() });
        on(msg_send![center, pauseCommand], |s, _| s.pause());
        on(msg_send![center, nextTrackCommand], |s, _| s.change(Change::Next));
        on(msg_send![center, previousTrackCommand], |s, _| s.previous());
        on(msg_send![center, changePlaybackPositionCommand], |s, to| s.seek(to));
    }
}

/// Fills the panel. macOS moves the time along by itself until the next call.
pub fn show(now: &Playing) {
    let (title, artist) = (NSString::from_str(&now.song.title), NSString::from_str(&now.song.artist));
    // SAFETY: documented calls on the main thread; the dictionary retains what it is given.
    autoreleasepool(|| unsafe {
        let number = |n: f64| -> Id { msg_send![class!(NSNumber), numberWithDouble: n] };
        let info: Id = msg_send![class!(NSMutableDictionary), dictionary];
        for (value, key) in [
            (title.as_objc_ptr(), MPMediaItemPropertyTitle),
            (artist.as_objc_ptr(), MPMediaItemPropertyArtist),
            (number(now.length), MPMediaItemPropertyPlaybackDuration),
            (number(now.at), MPNowPlayingInfoPropertyElapsedPlaybackTime),
            (number(if now.loading { 0.0 } else { now.speed }), MPNowPlayingInfoPropertyPlaybackRate),
        ] {
            let _: () = msg_send![info, setObject: value, forKey: key];
        }
        let center: Id = msg_send![class!(MPNowPlayingInfoCenter), defaultCenter];
        let _: () = msg_send![center, setNowPlayingInfo: info];
        // Also while it waits for bytes, with a clock that stands still. Otherwise a key asks for play and can't stop it.
        let state: NSUInteger = if now.on { 1 } else { 2 };
        let _: () = msg_send![center, setPlaybackState: state];
    });
}
