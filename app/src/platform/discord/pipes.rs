//! Discord on Windows: a named pipe.

use super::{Pipe, Wire};
use std::{ffi::c_void, fs::File, io::{self, Read}, os::windows::{fs::OpenOptionsExt, io::AsRawHandle}, path::{Path, PathBuf}, ptr::null_mut};
#[cfg(any(test, feature = "drive"))]
use {super::Door, std::{cell::RefCell, os::windows::{ffi::OsStrExt, io::{FromRawHandle, RawHandle}}, ptr::null}};

pub struct Pipes;

impl Wire for Pipes {
    fn places(&self) -> Vec<PathBuf> { (0..10).map(|n| format!(r"\\.\pipe\discord-ipc-{n}").into()).collect() }

    fn call(&self, place: &Path) -> io::Result<Box<dyn Pipe>> {
        // Whoever made the pipe may learn who we are, but not act in our name.
        const IDENTIFICATION: u32 = 1 << 16;
        Ok(Box::new(File::options().read(true).write(true).security_qos_flags(IDENTIFICATION).open(place)?))
    }

    #[cfg(any(test, feature = "drive"))]
    fn own_place(&self, _: &Path, name: &str) -> PathBuf { format!(r"\\.\pipe\{name}").into() }

    #[cfg(any(test, feature = "drive"))]
    fn listen(&self, place: &Path) -> io::Result<Box<dyn Door>> {
        let name: Vec<u16> = place.as_os_str().encode_wide().chain([0]).collect();
        Ok(Box::new(Named(next(&name)?.into(), name)))
    }
}

impl Pipe for File {
    fn take(&mut self, got: &mut Vec<u8>) -> io::Result<()> {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn PeekNamedPipe(pipe: *mut c_void, out: *mut u8, cap: u32, read: *mut u32, there: *mut u32, left: *mut u32) -> i32;
        }
        let mut there = 0;
        // SAFETY: a documented getter on a live handle, which only writes that number.
        if unsafe { PeekNamedPipe(self.as_raw_handle(), null_mut(), 0, null_mut(), &mut there, null_mut()) } == 0 { return Err(io::Error::last_os_error()) }
        let old = got.len();
        got.resize(old + there as usize, 0);
        self.read_exact(&mut got[old..])
    }
}

#[cfg(any(test, feature = "drive"))]
struct Named(RefCell<File>, Vec<u16>);

#[cfg(any(test, feature = "drive"))]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateNamedPipeW(name: *const u16, open: u32, mode: u32, most: u32, out: u32, into: u32, wait: u32, security: *const u8) -> RawHandle;
    fn ConnectNamedPipe(pipe: RawHandle, overlapped: *const u8) -> i32;
}

/// A pipe for the next call: both ways, not waiting, and up to four at once.
#[cfg(any(test, feature = "drive"))]
fn next(name: &[u16]) -> io::Result<File> {
    // SAFETY: a documented call with a name that ends in a zero. The handle is ours alone.
    unsafe {
        let pipe = CreateNamedPipeW(name.as_ptr(), 3, 1, 4, 4096, 4096, 0, null());
        if pipe as isize == -1 { Err(io::Error::last_os_error()) } else { Ok(File::from_raw_handle(pipe)) }
    }
}

#[cfg(any(test, feature = "drive"))]
impl Door for Named {
    fn answer(&self) -> Option<Box<dyn Pipe>> {
        const CONNECTED: i32 = 535;
        // SAFETY: a documented call on a live handle.
        let called = unsafe { ConnectNamedPipe(self.0.borrow().as_raw_handle(), null()) } == 0 && io::Error::last_os_error().raw_os_error() == Some(CONNECTED);
        if !called { return None }
        Some(Box::new(self.0.replace(next(&self.1).ok()?)))
    }
}
