//! What scripted Windows runs need from the system: pictures of this app's own window, clicks that only it
//! hears of, and what it uses. See mac.rs for the Mac. What isn't here yet says so in the log.

use std::ffi::c_void;

type Hwnd = *mut c_void;
#[repr(C)]
#[derive(Default)]
struct Rect { left: i32, top: i32, right: i32, bottom: i32 }
#[repr(C)]
#[derive(Default)]
struct Memory { size: u32, faults: u32, peak: usize, now: usize, rest: [usize; 7] }

#[link(name = "user32")]
unsafe extern "system" {
    fn EnumWindows(each: extern "system" fn(Hwnd, isize) -> i32, with: isize) -> i32;
    fn GetWindowThreadProcessId(window: Hwnd, process: *mut u32) -> u32;
    fn FindWindowExW(within: Hwnd, after: Hwnd, class: *const u16, name: *const u16) -> Hwnd;
    fn RegisterWindowMessageW(name: *const u16) -> u32;
    fn GetClientRect(window: Hwnd, rect: *mut Rect) -> i32;
    fn GetWindowRect(window: Hwnd, rect: *mut Rect) -> i32;
    fn GetDpiForWindow(window: Hwnd) -> u32;
    fn GetSystemMetrics(which: i32) -> i32;
    fn SetWindowPos(window: Hwnd, after: Hwnd, x: i32, y: i32, w: i32, h: i32, flags: u32) -> i32;
    fn PostMessageW(window: Hwnd, message: u32, w: usize, l: isize) -> i32;
    fn GetDC(window: Hwnd) -> Hwnd;
    fn ReleaseDC(window: Hwnd, dc: Hwnd) -> i32;
    fn EnumChildWindows(window: Hwnd, each: extern "system" fn(Hwnd, isize) -> i32, with: isize) -> i32;
    fn GetClassNameW(window: Hwnd, name: *mut u16, room: i32) -> i32;
    fn GetDlgItem(window: Hwnd, id: i32) -> Hwnd;
    fn GetForegroundWindow() -> Hwnd;
    fn IsWindowVisible(window: Hwnd) -> i32;
    fn SendMessageW(window: Hwnd, message: u32, w: usize, l: isize) -> isize;
    fn keybd_event(key: u8, scan: u8, flags: u32, extra: usize);
    fn PrintWindow(window: Hwnd, dc: Hwnd, flags: u32) -> i32;
}
#[link(name = "gdi32")]
unsafe extern "system" {
    fn BitBlt(to: Hwnd, x: i32, y: i32, w: i32, h: i32, from: Hwnd, from_x: i32, from_y: i32, how: u32) -> i32;
    fn CreateCompatibleDC(dc: Hwnd) -> Hwnd;
    fn CreateCompatibleBitmap(dc: Hwnd, w: i32, h: i32) -> Hwnd;
    fn SelectObject(dc: Hwnd, what: Hwnd) -> Hwnd;
    fn GetDIBits(dc: Hwnd, bitmap: Hwnd, start: u32, lines: u32, bits: *mut u8, info: *mut u8, usage: u32) -> i32;
    fn DeleteObject(what: Hwnd) -> i32;
    fn DeleteDC(dc: Hwnd) -> i32;
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentProcess() -> Hwnd;
    fn GetProcessTimes(process: Hwnd, made: *mut u64, ended: *mut u64, kernel: *mut u64, user: *mut u64) -> i32;
    fn GetSystemTimeAsFileTime(now: *mut u64);
    fn K32GetProcessMemoryInfo(process: Hwnd, memory: *mut Memory, size: u32) -> i32;
}

pub const CLICK: &[(u32, usize)] = &[(0x201, 1), (0x202, 0)];
pub const DOUBLE: &[(u32, usize)] = &[(0x201, 1), (0x202, 0), (0x203, 1), (0x202, 0)];
pub const RIGHT: &[(u32, usize)] = &[(0x204, 2), (0x205, 0)];
pub const MOVE: &[(u32, usize)] = &[(0x200, 0)];

fn this(number: u32) -> Hwnd { number as usize as Hwnd }

/// A window's handle always fits in 32 bits.
pub fn number(window: &rune::WindowHandle) -> Option<u32> {
    use rune::raw_window_handle::RawWindowHandle::Win32;
    if let Ok(Win32(w)) = window.with_raw_handle(|h| h.as_raw()) { Some(w.hwnd.get() as u32) } else { None }
}

/// One of the hidden windows Rune has for what Windows tells the app: `RuneTray` hears of the icon, `RuneSession` of the session's end.
fn hidden(class: &str) -> Hwnd {
    let class: Vec<u16> = class.encode_utf16().chain([0]).collect();
    let mut last = std::ptr::null_mut();
    // SAFETY: documented getters.
    unsafe {
        loop {
            last = FindWindowExW(std::ptr::null_mut(), last, class.as_ptr(), std::ptr::null());
            let mut process = 0;
            if last.is_null() || GetWindowThreadProcessId(last, &mut process) != 0 && process == std::process::id() { return last }
        }
    }
}

/// Presses the icon in the taskbar, with the message Windows sends for that. The menu opens at the icon, as it does for the menu key.
pub fn icon(right: bool) {
    // SAFETY: plain numbers to our own window: the message Rune asked for, the icon's number in Rune, and what happened to it.
    unsafe { PostMessageW(hidden("RuneTray"), 0x8001, 1, if right { 0x7b } else { 0x202 }) };
}

pub fn end_menu() {
    // SAFETY: 0x1f makes a window give up its menu, and nothing when it has none.
    unsafe { PostMessageW(hidden("RuneTray"), 0x1f, 0, 0) };
}

/// Chooses the first or the second thing in the icon's menu, with the keys for that.
pub fn pick(which: usize) {
    const DOWN: usize = 0x28;
    const ENTER: usize = 0x0d;
    // SAFETY: posts key presses to our own window, whose menu takes them while it is open.
    for key in std::iter::repeat_n(DOWN, which + 1).chain([ENTER]) { unsafe { PostMessageW(hidden("RuneTray"), 0x100, key, 0) }; }
}

/// Tells the window that it has the focus or lost it, without taking it from the app someone uses.
pub fn focus(window: u32, on: bool) {
    // SAFETY: posts plain numbers to our own window: its frame's new look, and the focus.
    unsafe { PostMessageW(this(window), 0x86, on.into(), 0); PostMessageW(this(window), if on { 7 } else { 8 }, 0, 0) };
}

/// A picture of the screen itself, so also of what covers the app.
pub fn area(icon: [i32; 4], [left, below, w, h]: [f64; 4], path: &str) -> Result<String, String> {
    // SAFETY: a documented getter, and the screen's own picture.
    unsafe {
        let scale = f64::from(GetDpiForWindow(hidden("RuneTray"))) / 96.0;
        let px = |n: f64| (n * scale).round() as i32;
        copy(std::ptr::null_mut(), (px(w), px(h)), path, |to, from| BitBlt(to, 0, 0, px(w), px(h), from, icon[0] - px(left), icon[1] + px(below), 0x00cc0020))
    }
}

/// Sends one of the messages the system has for special days to this app alone: `taskbar`, Explorer started anew, or `end`, the
/// user logs out.
pub fn system(what: &str) {
    let name: Vec<u16> = "TaskbarCreated\0".encode_utf16().collect();
    // SAFETY: plain numbers to our own windows. 0x11 asks whether the session may end, 0x16 says that it does.
    unsafe {
        if what == "taskbar" { PostMessageW(hidden("RuneTray"), RegisterWindowMessageW(name.as_ptr()), 0, 0); }
        else { PostMessageW(hidden("RuneSession"), 0x11, 0, 0); PostMessageW(hidden("RuneSession"), 0x16, 1, 0); }
    }
}

/// Moves the window past the right edge of the screen with only a strip showing, without taking the focus.
pub fn peek(number: u32) {
    // SAFETY: documented calls on a live window. 0x15 is no resize, no new order, no focus.
    unsafe { SetWindowPos(this(number), std::ptr::null_mut(), GetSystemMetrics(0) - 24, 40, 0, 0, 0x15) };
}

/// Puts the window behind every other one.
pub fn behind(number: u32) {
    // SAFETY: as in `peek`. 1 is the bottom, 0x13 is no move, no resize, no focus.
    unsafe { SetWindowPos(this(number), 1 as Hwnd, 0, 0, 0, 0, 0x13) };
}

/// A mouse at work in this app's window, `x` and `y` points from its top left. The pointer stays where it is.
pub fn mouse(number: u32, x: f64, y: f64, does: &'static [(u32, usize)]) {
    // SAFETY: posts plain numbers to a live window.
    unsafe {
        let scale = f64::from(GetDpiForWindow(this(number))) / 96.0;
        let place = ((x * scale) as isize & 0xffff) | (((y * scale) as isize & 0xffff) << 16);
        PostMessageW(this(number), 0x200, 0, place);
        for &(message, buttons) in does { PostMessageW(this(number), message, buttons, place); }
    }
}

pub fn wheel(number: u32, x: f64, y: f64, by: i32) {
    // SAFETY: as in `mouse`. The wheel counts its place from the screen's corner.
    unsafe {
        let scale = f64::from(GetDpiForWindow(this(number))) / 96.0;
        let mut r = Rect::default();
        GetWindowRect(this(number), &mut r);
        let place = ((r.left as isize + (x * scale) as isize) & 0xffff) | (((r.top as isize + (y * scale) as isize) & 0xffff) << 16);
        // The pointer is really elsewhere, so right after the move Windows says that it left. The wheel has to come first.
        mouse(number, x, y, MOVE);
        PostMessageW(this(number), 0x20a, (by as i16 as u16 as usize) << 16, place);
    }
}

pub fn heard(_: u32) -> Vec<String> { vec!["not on Windows yet".into()] }
pub fn drag(_: u32, _: (f64, f64), _: (f64, f64), _: usize) -> String { "not on Windows yet".into() }

/// Types `path` into the system's file window and presses its main button.
pub fn choose(path: &str) {
    extern "system" fn look(window: Hwnd, with: isize) -> i32 {
        // SAFETY: `find` below, which waits for this, and documented getters.
        unsafe {
            let (class, found) = &mut *(with as *mut (&str, Hwnd));
            let (mut process, mut name) = (0, [0u16; 64]);
            GetWindowThreadProcessId(window, &mut process);
            let n = GetClassNameW(window, name.as_mut_ptr(), 64) as usize;
            if process == std::process::id() && IsWindowVisible(window) != 0 && String::from_utf16_lossy(&name[..n]) == *class { *found = window }
            found.is_null() as i32
        }
    }
    let find = |within: Hwnd, class: &str| -> Hwnd {
        let mut job: (&str, Hwnd) = (class, std::ptr::null_mut());
        // SAFETY: `look` only runs during the call.
        unsafe { if within.is_null() { EnumWindows(look, &raw mut job as isize) } else { EnumChildWindows(within, look, &raw mut job as isize) } };
        job.1
    };
    let path: Vec<u16> = path.encode_utf16().collect();
    // The app may wait for the file window, so this can't be its thread.
    std::thread::spawn(move || for _ in 0..50 {
        std::thread::sleep(std::time::Duration::from_millis(100));
        let window = find(std::ptr::null_mut(), "#32770");
        if window.is_null() { continue }
        let name = find(window, "Edit");
        if name.is_null() { continue }
        // The window doesn't notice a text that is set, only one that is typed.
        // SAFETY: plain numbers. 0xb1 selects what is there, 0x102 is a letter, 0xf5 presses a button, and number 1 is the main one.
        unsafe {
            SendMessageW(name, 0xb1, 0, -1);
            for letter in &path { SendMessageW(name, 0x102, *letter as usize, 0); }
            std::thread::sleep(std::time::Duration::from_millis(300));
            PostMessageW(GetDlgItem(window, 1), 0xf5, 0, 0);
        }
        return;
    });
}
pub fn menu() -> Vec<String> { vec![] }
pub fn cmd(_: &str) -> bool { false }

/// Presses a media key, counted as macOS does: 0 to 2 are play, pause and both, 4 next, 5 back.
pub fn media_key(command: u32) {
    let key = match command { 4 => 0xb0, 5 => 0xb1, _ => 0xb3 };
    // SAFETY: plain numbers. 1 is a key of the extended kind, 2 is letting go.
    unsafe { keybd_event(key, 0, 1, 0); keybd_event(key, 0, 3, 0) };
}
pub fn button(number: u32, which: usize) {
    // SAFETY: as in `mouse`. The same as the window's own buttons.
    unsafe { PostMessageW(this(number), 0x112, [0xf060, 0xf020, 0xf030][which], 0) };
}

pub fn frame(number: u32) -> (u32, String) {
    let mut r = Rect::default();
    // SAFETY: documented getters.
    let (open, focus) = unsafe {
        GetWindowRect(this(number), &mut r);
        (IsWindowVisible(this(number)) != 0, GetForegroundWindow() == this(number))
    };
    (0, format!("{}x{} at {},{}{}{}", r.right - r.left, r.bottom - r.top, r.left, r.top, if open { "" } else { " closed" }, if focus { " focused" } else { "" }))
}

fn times() -> (u64, u64) {
    let (mut made, mut ended, mut kernel, mut user) = (0, 0, 0, 0);
    // SAFETY: documented getters of this process.
    unsafe { GetProcessTimes(GetCurrentProcess(), &mut made, &mut ended, &mut kernel, &mut user) };
    (made, kernel + user)
}

/// Seconds since this process was made.
pub fn age() -> f64 {
    let mut now = 0;
    // SAFETY: a documented getter.
    unsafe { GetSystemTimeAsFileTime(&mut now) };
    (now - times().0) as f64 / 1e7
}

/// CPU seconds so far, wakeups (Windows has no count), and bytes of memory now.
pub fn usage() -> (f64, u64, u64) {
    let mut m = Memory { size: size_of::<Memory>() as u32, ..Memory::default() };
    // SAFETY: a documented getter of this process.
    unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut m, m.size) };
    (times().1 as f64 / 1e7, 0, m.now as u64)
}

/// Writes the window to a BMP next to `path`.
pub fn window(number: u32, path: &str) -> Result<String, String> {
    let mut r = Rect::default();
    // SAFETY: documented calls on a live window. 1 is without the frame, 2 also what the graphics card drew.
    unsafe {
        GetClientRect(this(number), &mut r);
        copy(this(number), (r.right, r.bottom), path, |to, _| PrintWindow(this(number), to, 3))
    }
}

/// Writes what `draw` puts in a new picture, given that and the screen's or the window's own.
fn copy(of: Hwnd, (w, h): (i32, i32), path: &str, draw: impl Fn(Hwnd, Hwnd) -> i32) -> Result<String, String> {
    if w <= 0 || h <= 0 { return Err("the window has no size".into()) }
    // SAFETY: documented GDI calls. `bits` has room for every line, 4 bytes a pixel.
    unsafe {
        let (dc, mut bits) = (GetDC(of), vec![0u8; (w * h * 4) as usize]);
        let (copy, bitmap) = (CreateCompatibleDC(dc), CreateCompatibleBitmap(dc, w, h));
        let before = SelectObject(copy, bitmap);
        let ok = draw(copy, dc);
        SelectObject(copy, before);
        let mut head = [0u8; 54];
        head[..2].copy_from_slice(b"BM");
        for (at, n) in [(2, 54 + w * h * 4), (10, 54), (14, 40), (18, w), (22, -h), (26, 1 | 32 << 16), (34, w * h * 4)] {
            head[at..at + 4].copy_from_slice(&n.to_le_bytes());
        }
        let lines = GetDIBits(copy, bitmap, 0, h as u32, bits.as_mut_ptr(), head[14..].as_mut_ptr(), 0);
        DeleteObject(bitmap);
        DeleteDC(copy);
        ReleaseDC(of, dc);
        if ok == 0 || lines != h { return Err(format!("printed {ok}, {lines} of {h} lines")) }
        let file = std::path::Path::new(path).with_extension("bmp");
        std::fs::write(&file, [&head[..], &bits].concat()).map_err(|e| e.to_string())?;
        Ok(format!("{w}x{h}"))
    }
}

/// Rune fills Windows' own panel, and there is no way here yet to read it back.
pub fn panel() -> Option<(String, f64)> { None }
pub fn knows() -> String { "not on Windows yet".into() }
