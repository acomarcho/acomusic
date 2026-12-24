//! What scripted Mac runs need from the system. `window` writes this app's own window to a PNG. macOS lets an app picture its own windows without the
//! screen recording permission that `screencapture` over SSH needs.

use rune_objc::{AnyObject, CGPoint, CGRect, CGSize, CFString, CFURL, NSInteger, NSString, NSUInteger, BOOL, class, foundation::NSURL, from_objc_bool, msg_send, sel};
use std::ffi::c_void;

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGWindowListCreateImage(bounds: CGRect, list: u32, window: u32, image: u32) -> *const c_void;
    fn CGImageGetWidth(image: *const c_void) -> usize;
    fn CGImageGetHeight(image: *const c_void) -> usize;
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
        let app: Id = msg_send![class!(NSApplication), sharedApplication];
        let window: Id = msg_send![app, windowWithWindowNumber: number as NSInteger];
        let screen: Id = msg_send![class!(NSScreen), mainScreen];
        let area: CGRect = msg_send![screen, visibleFrame];
        let _: () = msg_send![window, setLevel: 3 as NSInteger];
        let _: () = msg_send![window, setFrameOrigin: CGPoint { x: area.origin.x + area.size.width - 24.0, y: area.origin.y }];
        let _: () = msg_send![window, orderFrontRegardless];
    }
}

/// A left click in this app's window, `x` and `y` points from its top left. Only the window hears of it: the
/// pointer stays where it is and no focus moves.
pub fn click(number: u32, x: f64, y: f64) {
    #[link(name = "System")]
    unsafe extern "C" {
        static _dispatch_main_q: c_void;
        fn dispatch_async_f(queue: *const c_void, what: *mut c_void, run: extern "C" fn(*mut c_void));
    }
    extern "C" fn press(what: *mut c_void) {
        // SAFETY: the box made below, used once.
        let (number, x, y) = *unsafe { Box::from_raw(what.cast::<(u32, f64, f64)>()) };
        // SAFETY: documented AppKit calls on the main thread. 1 is the button going down, 2 up.
        unsafe {
            let app: Id = msg_send![class!(NSApplication), sharedApplication];
            let window: Id = msg_send![app, windowWithWindowNumber: number as NSInteger];
            let view: Id = msg_send![window, contentView];
            let area: CGRect = msg_send![view, bounds];
            let place = CGPoint { x, y: area.size.height - y };
            let hit: Id = msg_send![view, hitTest: place];
            for kind in [1usize, 2] {
                let event: Id = msg_send![class!(NSEvent), mouseEventWithType: kind as NSUInteger, location: place, modifierFlags: 0 as NSUInteger,
                    timestamp: mach_absolute_time() as f64 / 24e6, windowNumber: number as NSInteger, context: std::ptr::null::<AnyObject>(), eventNumber: 0 as NSInteger,
                    clickCount: 1 as NSInteger, pressure: 1.0f32];
                if kind == 1 { let _: () = msg_send![hit, mouseDown: event]; } else { let _: () = msg_send![hit, mouseUp: event]; }
            }
        }
    }
    // Later, because Rune is busy with the command that asked for this.
    // SAFETY: the main queue lives as long as the process, and `press` frees the box.
    unsafe { dispatch_async_f(&raw const _dispatch_main_q, Box::into_raw(Box::new((number, x, y))).cast(), press) }
}

/// Presses at `from`, moves by `by` and lets go, `clicks` times. Unlike `click` this goes through the app's event queue, as the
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
        let url = CHOSEN.with_borrow(|path| NSURL::file_url_with_path(&NSString::from_str(path)));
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
    let url = CFURL::from_file_system_representation(path.as_bytes(), false).ok_or("bad path")?;
    let kind = CFString::from_str("public.png");
    // SAFETY: plain CoreGraphics calls with live arguments; null results are checked. The process
    // exits right after a shot, so the image is not released.
    unsafe {
        let image = CGWindowListCreateImage(null, ONLY_THIS_WINDOW, number, NO_SHADOW);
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
