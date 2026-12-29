//! A folder of downloads in the place of GitHub, for tests of the real thing on each system. ACOMUSIC_RELEASES names it. How
//! the core talks to GitHub has tests of its own.

use super::{Source, VERSION};
use crate::core::{Piece, Trouble, Update};
use std::{fs, path::PathBuf};

fn place() -> Option<PathBuf> { std::env::var_os("ACOMUSIC_RELEASES").map(PathBuf::from) }

pub fn there() -> bool { place().is_some() }

pub const FOLDER: Source = Source {
    newer: |kind| {
        let names: Vec<String> = fs::read_dir(place().ok_or("no folder")?)?.flatten().filter_map(|x| x.file_name().into_string().ok()).collect();
        let version = names.iter().find_map(|name| name.strip_prefix("acomusic-")?.split('-').next()).ok_or("no release")?.to_owned();
        let fits = !kind.is_empty() && names.contains(&format!("acomusic-{version}-{kind}"));
        Ok((version != VERSION).then(|| Update { version, sha256: if fits { "unchecked".into() } else { String::new() }, news: true }))
    },
    get: |update, kind| {
        let name = format!("acomusic-{}-{kind}", update.version);
        // Where the core would put it.
        let folder = rune::dirs::AppDirs::new("dev.acomusic.app").ok_or("no folder")?.data().join("update");
        fs::create_dir_all(&folder)?;
        let bytes = fs::copy(place().ok_or("no folder")?.join(&name), folder.join(&name)).map_err(Trouble::from)?;
        Ok(Piece { file: folder.join(name), have: bytes, bytes })
    },
};
