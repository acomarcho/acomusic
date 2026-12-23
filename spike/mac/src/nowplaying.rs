//! Control Center's Now Playing card and the media keys. Rune only sees media keys while its
//! window has focus; the system's remote commands arrive whatever is in front.

use rune_objc::{AnyObject, NSInteger, NSString, NSUInteger, RcBlock, autoreleasepool, class, msg_send};

#[link(name = "MediaPlayer", kind = "framework")]
unsafe extern "C" {
    static MPMediaItemPropertyTitle: *const AnyObject;
    static MPMediaItemPropertyArtist: *const AnyObject;
    static MPMediaItemPropertyPlaybackDuration: *const AnyObject;
    static MPNowPlayingInfoPropertyElapsedPlaybackTime: *const AnyObject;
    static MPNowPlayingInfoPropertyPlaybackRate: *const AnyObject;
}

#[derive(Clone, Copy, Debug)]
pub enum Command { Play, Pause, Toggle, Next, Previous }

/// Calls `f` on the main thread for each media key or Control Center button. Call once.
pub fn listen(f: impl Fn(Command) + Clone + 'static) {
    // SAFETY: documented MediaPlayer calls on the main thread; the center keeps the blocks.
    unsafe {
        let center: *mut AnyObject = msg_send![class!(MPRemoteCommandCenter), sharedCommandCenter];
        let commands: [(*mut AnyObject, Command); 5] = [
            (msg_send![center, playCommand], Command::Play),
            (msg_send![center, pauseCommand], Command::Pause),
            (msg_send![center, togglePlayPauseCommand], Command::Toggle),
            (msg_send![center, nextTrackCommand], Command::Next),
            (msg_send![center, previousTrackCommand], Command::Previous),
        ];
        for (command, which) in commands {
            let f = f.clone();
            let block: RcBlock<dyn Fn(*mut AnyObject) -> NSInteger> =
                RcBlock::new(move |_event: *mut AnyObject| -> NSInteger { f(which); 0 });
            let _: *mut AnyObject = msg_send![command, addTargetWithHandler: &*block];
        }
    }
}

/// Send on play, pause, seek and song change; macOS advances the time itself in between.
pub fn show(title: &str, artist: &str, duration: f64, position: f64, playing: bool) {
    let (title, artist) = (NSString::from_str(title), NSString::from_str(artist));
    // SAFETY: documented Foundation and MediaPlayer calls on the main thread. The dictionary
    // retains its values, and the keys are MediaPlayer's constant strings.
    autoreleasepool(|| unsafe {
        let number = |n: f64| -> *const AnyObject { msg_send![class!(NSNumber), numberWithDouble: n] };
        let info: *mut AnyObject = msg_send![class!(NSMutableDictionary), dictionary];
        for (value, key) in [
            (title.as_objc_ptr(), MPMediaItemPropertyTitle),
            (artist.as_objc_ptr(), MPMediaItemPropertyArtist),
            (number(duration), MPMediaItemPropertyPlaybackDuration),
            (number(position), MPNowPlayingInfoPropertyElapsedPlaybackTime),
            (number(f64::from(u8::from(playing))), MPNowPlayingInfoPropertyPlaybackRate),
        ] {
            let _: () = msg_send![info, setObject: value, forKey: key];
        }
        let center: *mut AnyObject = msg_send![class!(MPNowPlayingInfoCenter), defaultCenter];
        let _: () = msg_send![center, setNowPlayingInfo: info];
        let state: NSUInteger = if playing { 1 } else { 2 };
        let _: () = msg_send![center, setPlaybackState: state];
    });
}
