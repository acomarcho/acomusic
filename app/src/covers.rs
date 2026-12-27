//! Loads cover art, and keeps what was downloaded on disk so that the next start shows it at once.

use rune::{Image, ImageCache, image::{self, FetchResponse, ImageError, PersistentCache, PersistentCacheConfig}};
use std::{path::{Path, PathBuf}, sync::Arc, time::Duration};

/// The covers not seen for longest go first. A full folder is read through for each new cover, so there aren't many.
const DISK_MAX: u64 = 32 << 20;
const COUNT_MAX: usize = 1000;
/// After this a cover is shown and downloaded again, for the few links that don't change with their picture.
const FRESH: Duration = Duration::from_secs(30 * 24 * 3600);
const COVER_MAX: usize = 4 << 20;

/// `wake` runs when a cover arrives. Without a folder that works, covers are only kept in memory.
pub fn open(cache: Option<&Path>, wake: impl Fn() + Send + Sync + 'static) -> ImageCache {
    let covers = ImageCache::new(Arc::new(wake));
    let config = PersistentCacheConfig::new().with_max_bytes(DISK_MAX).with_max_entries(COUNT_MAX).with_max_entry_bytes(COVER_MAX as u64).with_default_ttl(Some(FRESH));
    match cache.and_then(|dir| PersistentCache::open_dir(dir.join("covers"), config).ok()) {
        Some(disk) => covers.with_persistent_cache(disk),
        None => covers,
    }
}

/// The cover at `url`, `px` wide. A saved song has its own in `file`, which isn't stored a second time.
pub fn load(covers: &ImageCache, url: String, px: u32, file: Option<PathBuf>, fetch: impl FnOnce(&str, usize) -> Result<Vec<u8>, String> + Send + 'static) -> Image {
    let key = image::cache_key(&url);
    let get = move |max: usize| fetch(&url, max.min(COVER_MAX)).map_err(ImageError);
    match file {
        Some(file) => {
            let disk = covers.persistent_cache().cloned();
            covers.fetch_keyed_scaled(key, px as f32, 1.0, move |max| {
                if let Ok(bytes) = std::fs::read(file) { return Ok(bytes.into()) }
                // A song kept without a network may not have its file yet.
                if let Some(cover) = disk.and_then(|d| d.get(key)) { return Ok(cover.bytes) }
                get(max).map(Into::into)
            })
        }
        None => covers.fetch_persistent_scaled(key, px as f32, 1.0, move |ask| {
            let bytes = get(ask.max_bytes)?.into();
            Ok(FetchResponse::Fresh { bytes, etag: None, last_modified: None, cache_control: None, content_type: None })
        }),
    }
}

/// The picture that `read` finds in a file of the user's own. It is in there already, so it isn't stored a second time.
pub fn from_file(covers: &ImageCache, name: &str, px: u32, read: impl FnOnce() -> Option<Vec<u8>> + Send + 'static) -> Image {
    covers.fetch_keyed_scaled(image::cache_key(name), px as f32, 1.0, move |_| read().map(Into::into).ok_or_else(|| ImageError("no picture".into())))
}

#[cfg(test)]
mod tests;
