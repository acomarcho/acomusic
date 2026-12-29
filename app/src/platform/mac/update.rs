//! The disk image of a new version. The whole app changes places with this one.

use super::super::{Updates, swap::{run, starts, writable}};
use std::{ffi::{CString, c_char, c_int, c_uint}, fs, io, os::unix::ffi::OsStrExt, path::{Path, PathBuf}, process::Command};

/// `acomusic.app`, wherever it is.
fn place() -> Option<PathBuf> {
    let app = std::env::current_exe().ok()?.ancestors().nth(3)?.to_owned();
    app.extension().is_some_and(|x| x == "app").then_some(app)
}

pub struct Bundle;

impl Updates for Bundle {
    /// Not when it runs from the disk image, or from the read-only copy macOS makes of an app that was never moved out of
    /// Downloads.
    fn kind(&self) -> Option<&'static str> { writable(place()?.parent()?).then_some("mac.dmg") }

    fn install(&self, file: &Path) -> io::Result<()> {
        let place = place().ok_or(io::ErrorKind::NotFound)?;
        let image = file.with_extension("mounted");
        // Next to the old one, because only on the same disk they can change places.
        let new = place.with_file_name(".acomusic-new.app");
        fs::remove_dir_all(&new).ok();
        fs::create_dir_all(&image)?;
        let copied = run(Command::new("/usr/bin/hdiutil").args(["attach", "-nobrowse", "-readonly", "-noautoopen", "-mountpoint"]).arg(&image).arg(file))
            .and_then(|()| run(Command::new("/usr/bin/ditto").arg(image.join("acomusic.app")).arg(&new)));
        run(Command::new("/usr/bin/hdiutil").args(["detach", "-force"]).arg(&image)).ok();
        fs::remove_dir(&image).ok();
        let done = copied
            .and_then(|()| run(Command::new("/usr/bin/codesign").args(["--verify", "--deep", "--strict"]).arg(&new)))
            .and_then(|()| starts(&new.join("Contents/MacOS/acomusic")))
            .and_then(|()| swap(&new, &place));
        // The old one by now, or a new one that is no good.
        fs::remove_dir_all(&new).ok();
        done
    }
}

/// Both change names in one step, so at no time there is no app.
fn swap(a: &Path, b: &Path) -> io::Result<()> {
    unsafe extern "C" { fn renamex_np(a: *const c_char, b: *const c_char, how: c_uint) -> c_int; }
    const RENAME_SWAP: c_uint = 2;
    let name = |path: &Path| CString::new(path.as_os_str().as_bytes()).map_err(io::Error::other);
    // SAFETY: both names outlive the call.
    if unsafe { renamex_np(name(a)?.as_ptr(), name(b)?.as_ptr(), RENAME_SWAP) } == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
}
