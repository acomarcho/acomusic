//! The Now Playing panel and the media keys, which reach the app whatever is in front.
//! Rune's own media keys only work while its window has focus.
//!
//! The panel has no place for repeat, so it isn't told.

use crate::{App, platform::{Playing, cover::{self, Bytes, Cover}}, remote::Ask};
use rune::AppHandle;
use rune_objc::{AnyObject, BOOL, CGSize, NSInteger, NSString, NSUInteger, RcBlock, Retained, autoreleasepool, class, foundation::NSData, from_objc_bool, msg_send};
use std::{cell::RefCell, sync::OnceLock};

type Id = *const AnyObject;

#[link(name = "MediaPlayer", kind = "framework")]
unsafe extern "C" {
    static MPMediaItemPropertyTitle: Id;
    static MPMediaItemPropertyArtist: Id;
    static MPMediaItemPropertyAlbumTitle: Id;
    static MPMediaItemPropertyArtwork: Id;
    static MPMediaItemPropertyPlaybackDuration: Id;
    static MPNowPlayingInfoPropertyElapsedPlaybackTime: Id;
    static MPNowPlayingInfoPropertyPlaybackRate: Id;
    static MPNowPlayingInfoPropertyDefaultPlaybackRate: Id;
}

static APP: OnceLock<AppHandle<App>> = OnceLock::new();
static COVER: OnceLock<Cover<fn(&str) -> Option<Vec<u8>>>> = OnceLock::new();

thread_local! {
    /// The latest cover, made into what the panel takes. Only the main thread has one.
    static ART: RefCell<Option<(Bytes, Retained<AnyObject>)>> = const { RefCell::new(None) };
}

/// Call once, on the main thread.
pub fn listen(app: &AppHandle<App>) {
    APP.set(app.clone()).ok();
    let on = |command: Id, ask: fn(f64) -> Ask| {
        let app = app.clone();
        let block: RcBlock<dyn Fn(Id) -> NSInteger> = RcBlock::new(move |event: Id| {
            // SAFETY: only the position command's event is asked for a position.
            let to: f64 = unsafe {
                let seeks: BOOL = msg_send![event, isKindOfClass: class!(MPChangePlaybackPositionCommandEvent)];
                if from_objc_bool(seeks) { msg_send![event, positionTime] } else { 0.0 }
            };
            app.update(move |s, _| s.obey(ask(to)));
            0
        });
        // SAFETY: a documented call; the command keeps its own copy of the block.
        let _: Id = unsafe { msg_send![command, addTargetWithHandler: &*block] };
    };
    // SAFETY: documented getters on a shared object that lives as long as the app.
    unsafe {
        let center: Id = msg_send![class!(MPRemoteCommandCenter), sharedCommandCenter];
        on(msg_send![center, togglePlayPauseCommand], |_| Ask::PlayPause);
        on(msg_send![center, playCommand], |_| Ask::Play);
        on(msg_send![center, pauseCommand], |_| Ask::Pause);
        on(msg_send![center, nextTrackCommand], |_| Ask::Next);
        on(msg_send![center, previousTrackCommand], |_| Ask::Previous);
        on(msg_send![center, changePlaybackPositionCommand], Ask::To);
    }
}

/// The panel's kind of picture, or `None` until the cover is here.
fn art(now: &Playing) -> Option<Retained<AnyObject>> {
    let bytes = COVER.get_or_init(|| Cover::new(cover::read)).of(&now.song.id, &now.cover, || if let Some(app) = APP.get() { cover::tell_again(app) })?;
    ART.with_borrow_mut(|art| {
        if let Some((from, art)) = art && std::sync::Arc::ptr_eq(from, &bytes) { return Some(art.clone()) }
        let data = NSData::with_bytes(&bytes);
        // SAFETY: documented calls. What `init` returns is ours, and the block keeps the picture it hands out.
        let new = unsafe {
            let image: *mut AnyObject = msg_send![class!(NSImage), alloc];
            let image: *mut AnyObject = msg_send![image, initWithData: data.as_objc_ptr()];
            let image = Retained::from_retained(image)?;
            let size: CGSize = msg_send![image.as_ptr(), size];
            let block: RcBlock<dyn Fn(CGSize) -> Id> = RcBlock::new(move |_: CGSize| image.as_ptr().cast_const());
            let new: *mut AnyObject = msg_send![class!(MPMediaItemArtwork), alloc];
            let new: *mut AnyObject = msg_send![new, initWithBoundsSize: size, requestHandler: &*block];
            Retained::from_retained(new)?
        };
        *art = Some((bytes, new.clone()));
        Some(new)
    })
}

/// Fills the panel. macOS moves the time along by itself until the next call.
pub fn show(now: &Playing) {
    let texts = [&now.song.title, &now.song.artist, &now.song.album].map(|text| NSString::from_str(text));
    let art = art(now);
    // SAFETY: documented calls on the main thread; the dictionary retains what it is given.
    autoreleasepool(|| unsafe {
        let number = |n: f64| -> Id { msg_send![class!(NSNumber), numberWithDouble: n] };
        let info: Id = msg_send![class!(NSMutableDictionary), dictionary];
        for (value, key) in [
            (texts[0].as_objc_ptr(), MPMediaItemPropertyTitle),
            (texts[1].as_objc_ptr(), MPMediaItemPropertyArtist),
            (texts[2].as_objc_ptr(), MPMediaItemPropertyAlbumTitle),
            (number(now.length), MPMediaItemPropertyPlaybackDuration),
            (number(now.at), MPNowPlayingInfoPropertyElapsedPlaybackTime),
            (number(now.pace()), MPNowPlayingInfoPropertyPlaybackRate),
            (number(now.speed), MPNowPlayingInfoPropertyDefaultPlaybackRate),
        ] {
            let _: () = msg_send![info, setObject: value, forKey: key];
        }
        if let Some(art) = art { let _: () = msg_send![info, setObject: art.as_ptr(), forKey: MPMediaItemPropertyArtwork]; }
        let center: Id = msg_send![class!(MPNowPlayingInfoCenter), defaultCenter];
        let _: () = msg_send![center, setNowPlayingInfo: info];
        // Also while it waits for bytes, with a clock that stands still. Otherwise a key asks for play and can't stop it.
        let state: NSUInteger = if now.on { 1 } else { 2 };
        let _: () = msg_send![center, setPlaybackState: state];
        let commands: Id = msg_send![class!(MPRemoteCommandCenter), sharedCommandCenter];
        let next: Id = msg_send![commands, nextTrackCommand];
        let _: () = msg_send![next, setEnabled: BOOL::from(now.next)];
    });
}
