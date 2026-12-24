//! What scripted Mac runs need from the system. `window` writes this app's own window to a PNG. macOS lets an app picture its own windows without the
//! screen recording permission that `screencapture` over SSH needs.

use rune_objc::{AnyObject, CGPoint, CGRect, CGSize, CFString, CFURL, NSInteger, NSString, NSUInteger, BOOL, class, from_objc_bool, msg_send};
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
    type Id = *const AnyObject;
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
    type Id = *const AnyObject;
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

/// Every menu item with a shortcut, such as `Quit acomusic (q)`.
pub fn menu() -> Vec<String> {
    type Id = *const AnyObject;
    let text = |s: Id| -> String {
        // SAFETY: an NSString's UTF-8 lives until the pool drains, after this copy.
        unsafe {
            let c: *const std::ffi::c_char = msg_send![s, UTF8String];
            if c.is_null() { String::new() } else { std::ffi::CStr::from_ptr(c).to_string_lossy().into_owned() }
        }
    };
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
    type Id = *const AnyObject;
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
