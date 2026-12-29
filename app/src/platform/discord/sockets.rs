//! Discord on a Mac and on Linux: a socket, which is a file.

use super::{Pipe, Wire};
use std::{ffi::OsString, io::{self, Read}, os::unix::net::UnixStream, path::{Path, PathBuf}};
#[cfg(any(test, feature = "drive"))]
use {super::Door, std::os::unix::net::UnixListener};

pub struct Sockets;

impl Wire for Sockets {
    fn places(&self) -> Vec<PathBuf> { places(|name| std::env::var_os(name)) }

    fn call(&self, place: &Path) -> io::Result<Box<dyn Pipe>> { pipe(UnixStream::connect(place)?) }

    #[cfg(any(test, feature = "drive"))]
    fn own_place(&self, folder: &Path, name: &str) -> PathBuf { folder.join(name) }

    #[cfg(any(test, feature = "drive"))]
    fn listen(&self, place: &Path) -> io::Result<Box<dyn Door>> {
        let door = UnixListener::bind(place)?;
        door.set_nonblocking(true)?;
        Ok(Box::new(Socket(door, place.to_owned())))
    }
}

/// `var` reads an environment variable.
#[cfg_attr(any(feature = "dev", feature = "drive"), allow(dead_code))]
fn places(var: impl Fn(&str) -> Option<OsString>) -> Vec<PathBuf> {
    let mut folders: Vec<PathBuf> = ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"].into_iter().filter_map(&var).map(PathBuf::from).collect();
    folders.push("/tmp".into());
    // Flatpak and Snap give each app a folder of its own in there.
    if let Some(own) = var("XDG_RUNTIME_DIR").map(PathBuf::from) {
        let inside = |folder: PathBuf| std::fs::read_dir(folder).into_iter().flatten().flatten().map(|x| x.path());
        folders.extend(inside(own.join("app")));
        folders.extend(inside(own.join(".flatpak")).map(|app| app.join("xdg-run")));
        folders.extend(inside(own).filter(|x| x.file_name().is_some_and(|name| name.to_string_lossy().starts_with("snap."))));
    }
    folders.iter().flat_map(|folder| (0..10).map(move |n| folder.join(format!("discord-ipc-{n}")))).collect()
}

fn pipe(stream: UnixStream) -> io::Result<Box<dyn Pipe>> {
    stream.set_nonblocking(true)?;
    Ok(Box::new(stream))
}

impl Pipe for UnixStream {
    fn take(&mut self, got: &mut Vec<u8>) -> io::Result<()> {
        let mut some = [0; 4096];
        loop {
            match self.read(&mut some) {
                Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
                Ok(n) => got.extend(&some[..n]),
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Ok(()),
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
    }
}

#[cfg(any(test, feature = "drive"))]
struct Socket(UnixListener, PathBuf);

#[cfg(any(test, feature = "drive"))]
impl Door for Socket {
    fn answer(&self) -> Option<Box<dyn Pipe>> { pipe(self.0.accept().ok()?.0).ok() }
}

#[cfg(any(test, feature = "drive"))]
impl Drop for Socket {
    fn drop(&mut self) { std::fs::remove_file(&self.1).ok(); }
}

#[test]
fn discord_is_found_where_each_kind_of_it_listens() {
    let own = super::tests::place();
    for app in ["app/com.discordapp.Discord", ".flatpak/dev.vencord.Vesktop/xdg-run", "snap.discord", "other"] { std::fs::create_dir_all(own.join(app)).unwrap() }
    let all = places(|name| match name { "XDG_RUNTIME_DIR" => Some(own.clone().into()), "TMPDIR" => Some("/var/tmp".into()), _ => None });
    std::fs::remove_dir_all(&own).unwrap();
    assert_eq!(all[..2], [own.join("discord-ipc-0"), own.join("discord-ipc-1")]);
    for file in ["app/com.discordapp.Discord/discord-ipc-0", ".flatpak/dev.vencord.Vesktop/xdg-run/discord-ipc-9", "snap.discord/discord-ipc-0"] {
        assert!(all.contains(&own.join(file)), "{file}");
    }
    for file in ["/var/tmp/discord-ipc-0", "/tmp/discord-ipc-0"] { assert!(all.contains(&file.into()), "{file}") }
    assert!(!all.contains(&own.join("other/discord-ipc-0")));
}
