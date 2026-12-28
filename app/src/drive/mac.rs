//! What scripted Mac runs need from the system. `window` writes this app's own window to a PNG. macOS lets an app picture its own windows without the
//! screen recording permission that `screencapture` over SSH needs.

use rune_objc::{AnyObject, CGPoint, CGRect, CGSize, CFString, CFURL, NSInteger, NSString, NSUInteger, BOOL, class, foundation::NSURL, from_objc_bool, msg_send, sel};
use std::ffi::c_void;

pub fn number(window: &rune::WindowHandle) -> Option<u32> { window.window_number() }

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGWindowListCreateImage(bounds: CGRect, list: u32, window: u32, image: u32) -> *const c_void;
    fn CGImageGetWidth(image: *const c_void) -> usize;
    fn CGImageGetHeight(image: *const c_void) -> usize;
    fn CGEventCreateScrollWheelEvent2(source: *const c_void, unit: u32, wheels: u32, down: i32, right: i32, third: i32) -> *const c_void;
    fn CGEventSetLocation(event: *const c_void, at: CGPoint);
}
#[link(name = "ImageIO", kind = "framework")]
unsafe extern "C" {
    fn CGImageDestinationCreateWithURL(url: *const c_void, kind: *const c_void, count: usize, options: *const c_void) -> *const c_void;
    fn CGImageDestinationAddImage(dest: *const c_void, image: *const c_void, props: *const c_void);
    fn CGImageDestinationFinalize(dest: *const c_void) -> bool;
}

/// Keeps the window drawing without covering anyone's work: above the others, but past the right
/// edge of the screen with only a strip showing. Rune stops drawing a window that is fully covered.
pub fn peek(number: u32) {
    // SAFETY: documented AppKit calls on the main thread.
    unsafe {
        let window = this(number).1;
        let screen: Id = msg_send![class!(NSScreen), mainScreen];
        let area: CGRect = msg_send![screen, visibleFrame];
        let _: () = msg_send![window, setLevel: 3 as NSInteger];
        let _: () = msg_send![window, setFrameOrigin: CGPoint { x: area.origin.x + area.size.width - 24.0, y: area.origin.y }];
        let _: () = msg_send![window, orderFrontRegardless];
    }
}

/// What a mouse does, as AppKit's kinds of event and which click in a row each belongs to.
pub const CLICK: &[(NSUInteger, NSInteger)] = &[(1, 1), (2, 1)];
pub const DOUBLE: &[(NSUInteger, NSInteger)] = &[(1, 1), (2, 1), (1, 2), (2, 2)];
pub const RIGHT: &[(NSUInteger, NSInteger)] = &[(3, 1), (4, 1)];
pub const MOVE: &[(NSUInteger, NSInteger)] = &[(5, 0)];

#[link(name = "System")]
unsafe extern "C" {
    static _dispatch_main_q: c_void;
    fn dispatch_async_f(queue: *const c_void, what: *mut c_void, run: extern "C" fn(*mut c_void));
    fn dispatch_sync_f(queue: *const c_void, what: *mut c_void, run: extern "C" fn(*mut c_void));
}

/// A mouse at work in this app's window, `x` and `y` points from its top left. Only the window hears of it: the
/// pointer stays where it is and no focus moves.
pub fn mouse(number: u32, x: f64, y: f64, does: &'static [(NSUInteger, NSInteger)]) {
    type Job = (u32, f64, f64, &'static [(NSUInteger, NSInteger)]);
    extern "C" fn run(what: *mut c_void) {
        // SAFETY: the box made below, used once.
        let (number, x, y, does) = *unsafe { Box::from_raw(what.cast::<Job>()) };
        // SAFETY: documented AppKit calls on the main thread.
        unsafe {
            let view: Id = msg_send![this(number).1, contentView];
            let area: CGRect = msg_send![view, bounds];
            let place = CGPoint { x, y: area.size.height - y };
            let hit: Id = msg_send![view, hitTest: place];
            for &(kind, clicks) in does {
                let event: Id = msg_send![class!(NSEvent), mouseEventWithType: kind, location: place, modifierFlags: 0 as NSUInteger,
                    timestamp: mach_absolute_time() as f64 / 24e6, windowNumber: number as NSInteger, context: std::ptr::null::<AnyObject>(), eventNumber: 0 as NSInteger,
                    clickCount: clicks, pressure: 1.0f32];
                match kind {
                    1 => { let _: () = msg_send![hit, mouseDown: event]; }
                    2 => { let _: () = msg_send![hit, mouseUp: event]; }
                    3 => { let _: () = msg_send![hit, rightMouseDown: event]; }
                    4 => { let _: () = msg_send![hit, rightMouseUp: event]; }
                    _ => { let _: () = msg_send![hit, mouseMoved: event]; }
                }
            }
        }
    }
    // Later, because Rune is busy with the command that asked for this.
    // SAFETY: the main queue lives as long as the process, and `run` frees the box.
    unsafe { dispatch_async_f(&raw const _dispatch_main_q, Box::into_raw(Box::new((number, x, y, does) as Job)).cast(), run) }
}

/// Turns the wheel `by` points over a place in this app's window. Below zero goes down a list.
pub fn wheel(number: u32, x: f64, y: f64, by: i32) {
    extern "C" fn run(what: *mut c_void) {
        // SAFETY: the box made below, used once.
        let (number, x, y, by) = *unsafe { Box::from_raw(what.cast::<(u32, f64, f64, i32)>()) };
        // SAFETY: documented calls on the main thread. The event is never posted, only handed to this view.
        unsafe {
            let view: Id = msg_send![this(number).1, contentView];
            let area: CGRect = msg_send![view, bounds];
            // Such an event has no window, so its place counts from the bottom left of the first screen.
            let screens: Id = msg_send![class!(NSScreen), screens];
            let first: Id = msg_send![screens, objectAtIndex: 0 as NSUInteger];
            let screen: CGRect = msg_send![first, frame];
            let event = CGEventCreateScrollWheelEvent2(std::ptr::null(), 0, 1, by, 0, 0);
            CGEventSetLocation(event, CGPoint { x, y: screen.size.height - (area.size.height - y) });
            let event: Id = msg_send![class!(NSEvent), eventWithCGEvent: event];
            let _: () = msg_send![view, scrollWheel: event];
        }
    }
    // SAFETY: as in `mouse`.
    unsafe { dispatch_async_f(&raw const _dispatch_main_q, Box::into_raw(Box::new((number, x, y, by))).cast(), run) }
}

/// The names of all that a screen reader finds in this app's window. Not from the main thread. The first look only
/// wakes Rune's side of it, so look twice.
pub fn heard(number: u32) -> Vec<String> {
    extern "C" fn run(what: *mut c_void) {
        // SAFETY: `job` below, which waits for this. Documented AppKit getters on the main thread.
        unsafe {
            let (number, names) = &mut *what.cast::<(u32, Vec<String>)>();
            let mut open: Vec<Id> = vec![msg_send![this(*number).1, contentView]];
            while let Some(one) = open.pop() {
                let title: Id = msg_send![one, accessibilityTitle];
                if !title.is_null() { names.push(text(title)) }
                let children: Id = msg_send![one, accessibilityChildren];
                if children.is_null() { continue }
                let count: NSUInteger = msg_send![children, count];
                open.extend((0..count).rev().map(|i| -> Id { msg_send![children, objectAtIndex: i] }));
            }
        }
    }
    let mut job = (number, Vec::<String>::new());
    // SAFETY: the call returns after `run` is done with `job`.
    unsafe { dispatch_sync_f(&raw const _dispatch_main_q, (&raw mut job).cast(), run) }
    job.1.retain(|name| !name.is_empty());
    job.1
}

/// Presses at `from`, moves by `by` and lets go, `clicks` times. Unlike `mouse` this goes through the app's event queue, as the
/// mouse does, so macOS's own frame around the page gets its share: the edges resize the window. `from` is in points from
/// the window's top left, or from the right and bottom when negative. Says what is under it.
pub fn drag(number: u32, from: (f64, f64), by: (f64, f64), clicks: usize) -> String {
    record_moves(number);
    // SAFETY: documented AppKit calls on the main thread. 1 is the button going down, 6 dragged, 2 up.
    unsafe {
        let (app, window) = this(number);
        let frame: CGRect = msg_send![window, frame];
        let place = |at: f64, size: f64| if at < 0.0 { size + at } else { at };
        let (x, y) = (place(from.0, frame.size.width), frame.size.height - place(from.1, frame.size.height));
        let content: Id = msg_send![window, contentView];
        let around: Id = msg_send![content, superview];
        let hit: Id = msg_send![around, hitTest: CGPoint { x, y }];
        let post = |kind: usize, part: f64, click: usize| {
            let event: Id = msg_send![class!(NSEvent), mouseEventWithType: kind as NSUInteger, location: CGPoint { x: x + by.0 * part, y: y - by.1 * part },
                modifierFlags: 0 as NSUInteger, timestamp: mach_absolute_time() as f64 / 24e6, windowNumber: number as NSInteger,
                context: std::ptr::null::<AnyObject>(), eventNumber: 0 as NSInteger, clickCount: click as NSInteger, pressure: 1.0f32];
            let _: () = msg_send![app, postEvent: event, atStart: BOOL::default()];
        };
        for click in 1..=clicks {
            post(1, 0.0, click);
            if by != (0.0, 0.0) { for step in 1..=5 { post(6, f64::from(step) / 5.0, click) } }
            post(2, 1.0, click);
        }
        let class: Id = msg_send![hit, className];
        format!("on {}", text(class))
    }
}

/// How often the app asked macOS to move its window with the mouse since the last look, and how the window is now.
pub fn frame(number: u32) -> (u32, String) {
    // SAFETY: documented AppKit getters on the main thread. 1 << 14 is a window in full screen.
    unsafe {
        let (_, window) = this(number);
        let f: CGRect = msg_send![window, frame];
        let style: NSUInteger = msg_send![window, styleMask];
        let state = if from_objc_bool(msg_send![window, isMiniaturized]) { " minimized" } else if !from_objc_bool(msg_send![window, isVisible]) { " closed" } else if style & (1 << 14) != 0 { " full screen" }
            else if from_objc_bool(msg_send![window, isZoomed]) { " zoomed" } else { "" };
        let state = format!("{state}{}", if from_objc_bool(msg_send![window, isKeyWindow]) { " focused" } else { "" });
        (MOVES.take(), format!("{}x{} at {},{}{state}", f.size.width, f.size.height, f.origin.x, f.origin.y))
    }
}

/// Presses one of the window's own three buttons: 0 closes, 1 minimizes, 2 zooms or goes to full screen.
pub fn button(number: u32, which: usize) {
    // SAFETY: documented AppKit calls on the main thread.
    unsafe {
        let button: Id = msg_send![this(number).1, standardWindowButton: which as NSUInteger];
        let _: () = msg_send![button, performClick: std::ptr::null::<AnyObject>()];
    }
}

/// Puts the whole window on the screen but behind every other one, so it can change size without getting in anyone's way.
pub fn behind(number: u32) {
    // SAFETY: documented AppKit calls on the main thread.
    unsafe {
        let window = this(number).1;
        let _: () = msg_send![window, setLevel: 0 as NSInteger];
        let _: () = msg_send![window, orderBack: std::ptr::null::<AnyObject>()];
        let screen: Id = msg_send![class!(NSScreen), mainScreen];
        let area: CGRect = msg_send![screen, visibleFrame];
        let _: () = msg_send![window, setFrameOrigin: CGPoint { x: area.origin.x + 100.0, y: area.origin.y + 50.0 }];
    }
}

thread_local!(static MOVES: std::cell::Cell<u32> = const { std::cell::Cell::new(0) });

/// Counts the requests to move the window instead of passing them on: macOS would follow the real pointer.
fn record_moves(number: u32) {
    extern "C" fn count(_: Id, _: rune_objc::Sel, event: Id) {
        // macOS only follows the pointer from the event of the button going down.
        // SAFETY: a documented getter of a live NSEvent, or of nothing.
        let kind: NSUInteger = unsafe { msg_send![event, type] };
        if kind == 1 { MOVES.set(MOVES.get() + 1) }
    }
    // SAFETY: a live window, and a method that takes one object and returns nothing.
    unsafe { class_replaceMethod(object_getClass(this(number).1), sel!(performWindowDragWithEvent:), count as *const c_void, c"v@:@".as_ptr()) };
}

type Id = *const AnyObject;

/// The app and its window.
fn this(number: u32) -> (Id, Id) {
    // SAFETY: documented AppKit getters on the main thread.
    unsafe {
        let app: Id = msg_send![class!(NSApplication), sharedApplication];
        (app, msg_send![app, windowWithWindowNumber: number as NSInteger])
    }
}

#[link(name = "objc")]
unsafe extern "C" {
    fn object_getClass(of: Id) -> *const c_void;
    fn class_replaceMethod(class: *const c_void, name: rune_objc::Sel, run: *const c_void, types: *const std::ffi::c_char) -> *const c_void;
}

fn text(s: Id) -> String {
    // SAFETY: a live NSString. Its UTF-8 lives until the pool drains, after this copy.
    unsafe {
        let c: *const std::ffi::c_char = msg_send![s, UTF8String];
        if c.is_null() { String::new() } else { std::ffi::CStr::from_ptr(c).to_string_lossy().into_owned() }
    }
}

/// Closes the system's open or save window as if `path` was chosen in it. Its inside belongs to another process, which takes no
/// scripted clicks, so the panel is made to answer with `path`.
pub fn choose(path: &str) {
    use std::cell::RefCell;
    thread_local!(static CHOSEN: RefCell<String> = const { RefCell::new(String::new()) });
    extern "C" fn url(_: Id, _: rune_objc::Sel) -> Id {
        let url = CHOSEN.with_borrow(|path| NSURL::file_url_with_path(&NSString::from_str(path))).unwrap();
        // SAFETY: a live NSURL. Never released: a scripted run ends soon.
        unsafe { msg_send![&*url, retain] }
    }
    extern "C" fn urls(panel: Id, name: rune_objc::Sel) -> Id {
        // SAFETY: a documented call with a live NSURL.
        unsafe { msg_send![class!(NSArray), arrayWithObject: url(panel, name)] }
    }
    let Some(panel) = file_panel() else { return };
    CHOSEN.set(path.into());
    // SAFETY: on the main thread. Both getters take nothing and return an object, and 1 is NSModalResponseOK.
    unsafe {
        let class = object_getClass(panel);
        class_replaceMethod(class, sel!(URL), url as *const c_void, c"@@:".as_ptr());
        class_replaceMethod(class, sel!(URLs), urls as *const c_void, c"@@:".as_ptr());
        let window: Id = msg_send![panel, sheetParent];
        let _: () = msg_send![window, endSheet: panel, returnCode: 1 as NSInteger];
    }
}

fn file_panel() -> Option<*const AnyObject> {
    // SAFETY: documented AppKit getters on the main thread. An NSOpenPanel is an NSSavePanel too.
    unsafe {
        let app: Id = msg_send![class!(NSApplication), sharedApplication];
        let windows: Id = msg_send![app, windows];
        let count: NSUInteger = msg_send![windows, count];
        (0..count).map(|i| -> Id { msg_send![windows, objectAtIndex: i] }).find(|w| {
            from_objc_bool(msg_send![*w, isKindOfClass: class!(NSSavePanel)]) && from_objc_bool(msg_send![*w, isVisible])
        })
    }
}

/// Every menu item with a shortcut, such as `Quit acomusic (q)`.
pub fn menu() -> Vec<String> {
    let mut all = Vec::new();
    // SAFETY: documented AppKit getters on the main thread.
    unsafe {
        let app: Id = msg_send![class!(NSApplication), sharedApplication];
        let mut open: Vec<Id> = vec![msg_send![app, mainMenu]];
        while let Some(menu) = open.pop() {
            let count: NSInteger = msg_send![menu, numberOfItems];
            for i in 0..count {
                let item: Id = msg_send![menu, itemAtIndex: i];
                let sub: Id = msg_send![item, submenu];
                if !sub.is_null() { open.push(sub) }
                let key = text(msg_send![item, keyEquivalent]);
                if !key.is_empty() { all.push(format!("{} ({key})", text(msg_send![item, title]))) }
            }
        }
    }
    all
}

/// Presses Cmd and `key` as the menu bar sees it. False when no menu item has that shortcut.
pub fn cmd(key: &str) -> bool {
    let (key, none) = (NSString::from_str(key), CGPoint { x: 0.0, y: 0.0 });
    // SAFETY: documented AppKit calls on the main thread. 10 is a key press, 1 << 20 is Cmd.
    unsafe {
        let event: Id = msg_send![class!(NSEvent), keyEventWithType: 10 as NSUInteger, location: none, modifierFlags: (1usize << 20) as NSUInteger,
            timestamp: 0.0f64, windowNumber: 0 as NSInteger, context: std::ptr::null::<AnyObject>(), characters: key.as_objc_ptr(),
            charactersIgnoringModifiers: key.as_objc_ptr(), isARepeat: BOOL::default(), keyCode: 0u16];
        let app: Id = msg_send![class!(NSApplication), sharedApplication];
        let menu: Id = msg_send![app, mainMenu];
        from_objc_bool(msg_send![menu, performKeyEquivalent: event])
    }
}

#[link(name = "MediaPlayer", kind = "framework")]
unsafe extern "C" {
    static MPMediaItemPropertyTitle: Id;
    static MPMediaItemPropertyArtwork: Id;
    static MPNowPlayingInfoPropertyElapsedPlaybackTime: Id;
    static MPNowPlayingInfoPropertyPlaybackRate: Id;
}

/// What the panel knows about the time, the cover and the next song.
pub fn knows() -> String {
    // SAFETY: as in `panel`. The size is that of the picture the panel would draw.
    unsafe {
        let center: Id = msg_send![class!(MPNowPlayingInfoCenter), defaultCenter];
        let info: Id = msg_send![center, nowPlayingInfo];
        if info.is_null() { return "nothing".into() }
        let number = |key: Id| -> f64 { let n: Id = msg_send![info, objectForKey: key]; msg_send![n, doubleValue] };
        let art: Id = msg_send![info, objectForKey: MPMediaItemPropertyArtwork];
        let cover = if art.is_null() { "no cover".into() } else {
            let image: Id = msg_send![art, imageWithSize: CGSize { width: 300.0, height: 300.0 }];
            let size: CGSize = if image.is_null() { CGSize { width: 0.0, height: 0.0 } } else { msg_send![image, size] };
            format!("cover {}x{}", size.width, size.height)
        };
        let commands: Id = msg_send![class!(MPRemoteCommandCenter), sharedCommandCenter];
        let next: Id = msg_send![commands, nextTrackCommand];
        let next = from_objc_bool(msg_send![next, isEnabled]);
        format!("at {:.1}, speed {}, {cover}, next {next}", number(MPNowPlayingInfoPropertyElapsedPlaybackTime), number(MPNowPlayingInfoPropertyPlaybackRate))
    }
}

/// The title and speed that macOS's Now Playing panel was last given.
pub fn panel() -> Option<(String, f64)> {
    // SAFETY: documented getters on the main thread, on a dictionary that `mac_panel.rs` filled.
    unsafe {
        let center: Id = msg_send![class!(MPNowPlayingInfoCenter), defaultCenter];
        let info: Id = msg_send![center, nowPlayingInfo];
        if info.is_null() { return None }
        let title: Id = msg_send![info, objectForKey: MPMediaItemPropertyTitle];
        let title: *const std::ffi::c_char = msg_send![title, UTF8String];
        let speed: Id = msg_send![info, objectForKey: MPNowPlayingInfoPropertyPlaybackRate];
        Some((std::ffi::CStr::from_ptr(title).to_string_lossy().into_owned(), msg_send![speed, doubleValue]))
    }
}

/// Sends a media key's command through macOS's media service, which picks the app that gets it.
pub fn media_key(command: u32) {
    unsafe extern "C" {
        fn dlopen(path: *const i8, mode: i32) -> *const c_void;
        fn dlsym(lib: *const c_void, name: *const i8) -> *const c_void;
    }
    // SAFETY: a private call with a long-known signature, in test builds only.
    unsafe {
        let lib = dlopen(c"/System/Library/PrivateFrameworks/MediaRemote.framework/MediaRemote".as_ptr().cast(), 1);
        let send = dlsym(lib, c"MRMediaRemoteSendCommand".as_ptr().cast());
        assert!(!send.is_null(), "no MediaRemote");
        std::mem::transmute::<*const c_void, extern "C" fn(u32, *const c_void) -> bool>(send)(command, std::ptr::null());
    }
}

unsafe extern "C" {
    fn proc_pid_rusage(pid: i32, flavor: i32, out: *mut u64) -> i32;
    fn mach_absolute_time() -> u64;
}

fn rusage() -> [u64; 12] {
    // rusage_info_v0: a 16 byte id, then user, system, idle wakeups, interrupt wakeups, page-ins,
    // wired, resident, footprint, start, exit.
    let mut r = [0u64; 12];
    // SAFETY: the buffer is the size of version 0 of the struct.
    unsafe { proc_pid_rusage(std::process::id() as i32, 0, r.as_mut_ptr()) };
    r
}

/// Seconds since this process started.
pub fn age() -> f64 {
    // SAFETY: takes nothing and can't fail.
    (unsafe { mach_absolute_time() } - rusage()[10]) as f64 / 24e6
}

/// CPU seconds used so far, times woken from idle, and memory as Activity Monitor counts it.
pub fn usage() -> (f64, u64, u64) {
    let r = rusage();
    // Times are in ticks of the 24 MHz clock on Apple silicon.
    ((r[2] + r[3]) as f64 / 24e6, r[4] + r[5], r[9])
}

pub fn window(number: u32, path: &str) -> Result<String, String> {
    const ONLY_THIS_WINDOW: u32 = 1 << 3;
    const NO_SHADOW: u32 = 1;
    let null = CGRect { origin: CGPoint { x: f64::INFINITY, y: f64::INFINITY }, size: CGSize { width: 0.0, height: 0.0 } };
    save(null, ONLY_THIS_WINDOW, number, NO_SHADOW, path)
}

fn save(place: CGRect, list: u32, number: u32, how: u32, path: &str) -> Result<String, String> {
    let url = CFURL::from_file_system_representation(path.as_bytes(), false).ok_or("bad path")?;
    let kind = CFString::from_str("public.png");
    // SAFETY: plain CoreGraphics calls with live arguments; null results are checked. The image is
    // never released: a scripted run ends soon.
    unsafe {
        let image = CGWindowListCreateImage(place, list, number, how);
        if image.is_null() {
            return Err("macOS gave no image of the window".into());
        }
        let dest = CGImageDestinationCreateWithURL(url.as_ptr().cast(), kind.as_ptr().cast(), 1, std::ptr::null());
        if dest.is_null() {
            return Err("cannot write the PNG".into());
        }
        CGImageDestinationAddImage(dest, image, std::ptr::null());
        if !CGImageDestinationFinalize(dest) {
            return Err("PNG encoding failed".into());
        }
        Ok(format!("{}x{}", CGImageGetWidth(image), CGImageGetHeight(image)))
    }
}

/// The window of the icon in the menu bar.
fn bar() -> Option<Id> {
    // SAFETY: documented AppKit getters on the main thread.
    unsafe {
        let app: Id = msg_send![class!(NSApplication), sharedApplication];
        let windows: Id = msg_send![app, windows];
        let count: NSUInteger = msg_send![windows, count];
        (0..count).map(|i| -> Id { msg_send![windows, objectAtIndex: i] }).find(|w| text(msg_send![*w, className]).contains("StatusBar"))
    }
}

/// Presses the icon in the menu bar. The app hears of it from its event queue, as it would from a mouse.
pub fn icon(right: bool) {
    let Some(bar) = bar() else { return eprintln!("WRONG: no window of the icon") };
    // SAFETY: documented AppKit calls on the main thread. The kinds are a button going down and up.
    unsafe {
        let app: Id = msg_send![class!(NSApplication), sharedApplication];
        let (number, frame): (NSInteger, CGRect) = (msg_send![bar, windowNumber], msg_send![bar, frame]);
        for kind in if right { [3, 4] } else { [1, 2] } {
            let event: Id = msg_send![class!(NSEvent), mouseEventWithType: kind as NSUInteger, location: CGPoint { x: frame.size.width / 2.0, y: frame.size.height / 2.0 },
                modifierFlags: 0 as NSUInteger, timestamp: mach_absolute_time() as f64 / 24e6, windowNumber: number, context: std::ptr::null::<AnyObject>(),
                eventNumber: 0 as NSInteger, clickCount: 1 as NSInteger, pressure: 1.0f32];
            let _: () = msg_send![app, postEvent: event, atStart: BOOL::default()];
        }
    }
}

/// A picture of the icon as macOS draws it, without the bar around it, which belongs to another app.
pub fn icon_window(path: &str) -> Result<String, String> {
    // SAFETY: documented AppKit calls on the main thread. 4 is PNG.
    unsafe {
        let view: Id = msg_send![bar().ok_or("no icon")?, contentView];
        let area: CGRect = msg_send![view, bounds];
        let bits: Id = msg_send![view, bitmapImageRepForCachingDisplayInRect: area];
        let _: () = msg_send![view, cacheDisplayInRect: area, toBitmapImageRep: bits];
        let none: Id = msg_send![class!(NSDictionary), dictionary];
        let png: Id = msg_send![bits, representationUsingType: 4 as NSUInteger, properties: none];
        let path = NSString::from_str(path);
        let done: BOOL = msg_send![png, writeToFile: path.as_objc_ptr(), atomically: BOOL::default()];
        Ok(format!("{}x{} {}", area.size.width, area.size.height, from_objc_bool(done)))
    }
}

/// Closes the icon's menu if it is open. Not from the main thread, which the menu keeps to itself.
pub fn end_menu() { in_menu(NONE) }

/// Chooses the first or the second thing in it.
pub fn pick(which: usize) { in_menu(which * 2) }

const NONE: usize = usize::MAX;

fn in_menu(item: usize) {
    extern "C" fn act(item: *mut c_void) {
        // SAFETY: on the main thread. The icon has its menu only while that is open. Asking the main menu instead loses the next press.
        unsafe {
            let Some(bar) = bar() else { return };
            let key = NSString::from_str("statusItem");
            let icon: Id = msg_send![bar, valueForKey: key.as_objc_ptr()];
            let menu: Id = msg_send![icon, menu];
            let _: () = msg_send![menu, cancelTracking];
            if item as usize != NONE { let _: () = msg_send![menu, performActionForItemAtIndex: item as NSInteger]; }
        }
    }
    // SAFETY: the main queue lives as long as the process.
    unsafe { dispatch_async_f(&raw const _dispatch_main_q, item as *mut c_void, act) }
}

/// What macOS lets this app see of the screen: its own windows and the bare desktop.
pub fn area(icon: [i32; 4], [left, below, w, h]: [f64; 4], path: &str) -> Result<String, String> {
    let scale = 2.0;
    let (x, y) = (f64::from(icon[0]) / scale - left, f64::from(icon[1]) / scale + below);
    save(CGRect { origin: CGPoint { x, y }, size: CGSize { width: w, height: h } }, 1, 0, 0, path)
}
