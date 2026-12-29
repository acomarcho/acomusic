//! A new version for Windows: the installer for an app that was installed, or else the program itself.

use super::super::{Updates, swap::{run, starts, writable}};
use std::{fs, io, path::{Path, PathBuf}, process::Command};

pub struct Program;

fn place() -> io::Result<PathBuf> { std::env::current_exe() }

/// Where the running one goes. It can't be removed before it ends.
fn old(place: &Path) -> PathBuf { place.with_extension("old.exe") }

/// The new one, until it gets the name of the running one. The installer knows it too.
fn new(place: &Path) -> PathBuf { place.with_extension("new.exe") }

/// Removes what the last update left.
pub fn tidy() { if let Ok(place) = place() { for left in [old(&place), new(&place)] { fs::remove_file(left).ok(); } } }

fn installed(place: &Path) -> bool { place.with_file_name("uninstall.exe").exists() }

impl Updates for Program {
    fn kind(&self) -> Option<&'static str> {
        let place = place().ok()?;
        writable(place.parent()?).then_some(if installed(&place) { "windows-setup.exe" } else { "windows-portable.exe" })
    }

    fn install(&self, file: &Path) -> io::Result<()> {
        let place = place()?;
        let new = new(&place);
        fs::remove_file(&new).ok();
        let done = lay(file, &new, installed(&place)).and_then(|()| swap(&place, &old(&place), &new));
        fs::remove_file(new).ok();
        done
    }
}

/// Puts the new one next to the running one, whole and on the disk. Nothing else has changed until it is known to start.
fn lay(file: &Path, new: &Path, installed: bool) -> io::Result<()> {
    if installed {
        // It also tells Windows about the new version. /S is without a window, and /UPDATE leaves the running one alone.
        run(Command::new(file).args(["/S", "/UPDATE"]))?;
    } else {
        fs::copy(file, new)?;
    }
    fs::File::options().write(true).open(new)?.sync_all()?;
    starts(new)
}

fn swap(place: &Path, old: &Path, new: &Path) -> io::Result<()> {
    fs::remove_file(old).ok();
    fs::rename(place, old)?;
    fs::rename(new, place).inspect_err(|_| { fs::rename(old, place).ok(); })
}
