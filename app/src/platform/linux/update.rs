//! The archive of a new version. Only the program in it changes: its icon and menu entry stay as they are, and wherever
//! someone unpacked them is fine.

use super::super::{Updates, swap::{run, starts, writable}};
use rune::Tx;
use std::{fs, io, path::{Path, PathBuf}, process::{Command, Stdio}, sync::OnceLock};

/// Where the app is. Linux no longer knows that once another file has its name.
static PLACE: OnceLock<PathBuf> = OnceLock::new();

pub fn remember_place() { if let Ok(exe) = std::env::current_exe() { PLACE.set(exe).ok(); } }

fn place() -> io::Result<&'static PathBuf> { PLACE.get().ok_or_else(|| io::ErrorKind::NotFound.into()) }

const KIND: &str = if cfg!(target_arch = "x86_64") { "linux-x86_64.tar.gz" } else { "linux-aarch64.tar.gz" };

pub struct Archive;

impl Updates for Archive {
    /// A package manager's folder isn't writable.
    fn kind(&self) -> Option<&'static str> {
        writable(place().ok()?.parent()?).then_some(KIND)
    }

    fn install(&self, file: &Path) -> io::Result<()> { put(file, place()?) }

    fn restart(&self, tx: &mut Tx) {
        let Ok(place) = place() else { return };
        // With this it waits until the old one is gone.
        let next = Command::new(place).args(std::env::args_os().skip(1)).env("RUNE_RELAUNCH_AFTER", std::process::id().to_string())
            .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
        if next.is_ok() { tx.quit() }
    }
}

fn put(file: &Path, place: &Path) -> io::Result<()> {
    // In the same folder, because only there a rename is all or nothing.
    let folder = place.with_file_name(".acomusic-new");
    fs::remove_dir_all(&folder).ok();
    fs::create_dir(&folder)?;
    let done = (|| {
        run(Command::new("tar").arg("-xzf").arg(file).arg("-C").arg(&folder).arg("--strip-components=1"))?;
        let new = folder.join("bin/acomusic");
        starts(&new)?;
        // Or a power cut could leave the new name without its bytes.
        fs::File::open(&new)?.sync_all()?;
        fs::rename(new, place)
    })();
    fs::remove_dir_all(&folder).ok();
    done
}

#[cfg(test)]
mod tests;
