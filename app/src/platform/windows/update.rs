//! A new version for Windows: the installer for an app that was installed, or else the program itself.

use super::super::{Updates, swap::{run, starts, writable}};
use std::{fs, io, path::{Path, PathBuf}, process::Command};

pub struct Program;

fn place() -> io::Result<PathBuf> { std::env::current_exe() }

/// Where the running one goes. It can't be removed before it ends.
fn old(place: &Path) -> PathBuf { place.with_extension("old.exe") }

/// Removes what the last update left.
pub fn tidy() { if let Ok(place) = place() { fs::remove_file(old(&place)).ok(); } }

fn installed(place: &Path) -> bool { place.with_file_name("uninstall.exe").exists() }

impl Updates for Program {
    fn kind(&self) -> Option<&'static str> {
        let place = place().ok()?;
        writable(place.parent()?).then_some(if installed(&place) { "windows-setup.exe" } else { "windows-portable.exe" })
    }

    fn install(&self, file: &Path) -> io::Result<()> {
        let place = place()?;
        let old = old(&place);
        if !installed(&place) {
            // First on the same disk, so that a full one is known before anything changes.
            let new = place.with_extension("new.exe");
            let done = fs::copy(file, &new).and_then(|_| fs::File::options().write(true).open(&new)?.sync_all()).and_then(|()| starts(&new)).and_then(|()| aside(&place, &old, || fs::rename(&new, &place)));
            fs::remove_file(new).ok();
            return done;
        }
        aside(&place, &old, || {
            // It also tells Windows about the new version. /S is without a window.
            run(Command::new(file).arg("/S"))?;
            starts(&place)
        })
    }
}

/// Has `put` fill the place of the running program. When that fails, everything is as before.
fn aside(place: &Path, old: &Path, put: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
    fs::remove_file(old).ok();
    fs::rename(place, old)?;
    put().inspect_err(|_| {
        fs::remove_file(place).ok();
        fs::rename(old, place).ok();
    })
}
