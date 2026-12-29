//! What new versions on a computer have in common. A system may refuse to change a program that runs, but not to rename it.

use std::{io, path::Path, process::{Command, Stdio}};

/// Someone who isn't an administrator may put files here.
pub fn writable(folder: &Path) -> bool {
    let probe = folder.join(format!(".acomusic-{}", std::process::id()));
    std::fs::File::create(&probe).is_ok() && std::fs::remove_file(&probe).is_ok()
}

/// Runs a program to its end. Without its words when it fails, there is no telling why.
pub fn run(what: &mut Command) -> io::Result<()> {
    let out = what.stdin(Stdio::null()).output()?;
    if out.status.success() { return Ok(()) }
    Err(io::Error::other(format!("{:?}: {} {}", what.get_program(), out.status, String::from_utf8_lossy(&out.stderr).trim())))
}

/// This new version starts on this computer. One may need a newer system than the last.
pub fn starts(program: &Path) -> io::Result<()> { run(Command::new(program).arg("--version")) }
