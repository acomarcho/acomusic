//! A new version for Android. Only the system may install, and only when the new one has the same key. It asks someone
//! first if it wants to, and then ends the app. `Updates.kt` hands it the file.

use super::{super::Updates, folders::ask};
use std::{io, path::Path};

pub struct Package;

impl Updates for Package {
    fn kind(&self) -> Option<&'static str> { Some("android.apk") }

    fn note(&self) -> &'static str { "The app closes when it is done" }

    /// Only comes back when nothing was installed.
    fn install(&self, file: &Path) -> io::Result<()> {
        let why = ask("install", file.to_str().unwrap_or(""), "").recv().ok().and_then(|(_, words)| words);
        Err(match why {
            Some(why) if why.is_empty() => io::ErrorKind::Interrupted.into(),
            why => io::Error::other(why.unwrap_or_default()),
        })
    }
}
