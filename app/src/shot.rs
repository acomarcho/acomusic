//! Writes this app's own window to a PNG. macOS lets an app picture its own windows without the
//! screen recording permission that `screencapture` over SSH needs.

use rune_objc::{CGPoint, CGRect, CGSize, CFString, CFURL};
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

pub fn window(number: u32, path: &str) -> Result<String, String> {
    const ONLY_THIS_WINDOW: u32 = 1 << 3;
    let null = CGRect { origin: CGPoint { x: f64::INFINITY, y: f64::INFINITY }, size: CGSize { width: 0.0, height: 0.0 } };
    let url = CFURL::from_file_system_representation(path.as_bytes(), false).ok_or("bad path")?;
    let kind = CFString::from_str("public.png");
    // SAFETY: plain CoreGraphics calls with live arguments; null results are checked. The process
    // exits right after a shot, so the image is not released.
    unsafe {
        let image = CGWindowListCreateImage(null, ONLY_THIS_WINDOW, number, 0);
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
