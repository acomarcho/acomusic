use super::*;
use std::{fs, sync::atomic::{AtomicUsize, Ordering}, time::{Duration, Instant}};

const COVER: &[u8] = include_bytes!("../../icon.png");
const URL: &str = "https://lh3.googleusercontent.com/a=w160-h160-l90-rj";

/// A cache folder of its own, and how often the network was asked.
struct Disk(PathBuf, Arc<AtomicUsize>);

impl Disk {
    fn new(name: &str) -> Disk {
        let dir = std::env::temp_dir().join(format!("acomusic-covers-{name}-{}", std::process::id()));
        fs::remove_dir_all(&dir).ok();
        Disk(dir, Arc::default())
    }

    /// What a freshly started app gets for the cover, with `reply` on the network.
    fn start(&self, file: Option<PathBuf>, reply: Result<&'static [u8], &'static str>) -> Image {
        let covers = open(Some(&self.0), || {});
        let asked = self.1.clone();
        let image = load(&covers, URL.into(), 160, file, move |url, _| {
            assert_eq!(url, URL);
            asked.fetch_add(1, Ordering::Relaxed);
            reply.map(<[u8]>::to_vec).map_err(Into::into)
        });
        let until = Instant::now() + Duration::from_secs(10);
        while image.size().is_none() && image.error().is_none() {
            assert!(Instant::now() < until, "the cover never came");
            std::thread::sleep(Duration::from_millis(1));
        }
        image
    }

    fn asked(&self) -> usize { self.1.load(Ordering::Relaxed) }
}

impl Drop for Disk {
    fn drop(&mut self) { fs::remove_dir_all(&self.0).ok(); }
}

#[test]
fn the_next_start_has_the_cover_without_the_network() {
    let disk = Disk::new("next");
    assert!(disk.start(None, Ok(COVER)).size().is_some());
    assert!(disk.start(None, Err("offline")).size().is_some());
    assert_eq!(disk.asked(), 1);
}

#[test]
fn a_failed_download_is_not_kept() {
    let disk = Disk::new("failed");
    assert!(disk.start(None, Err("offline")).error().is_some());
    assert!(disk.start(None, Ok(COVER)).size().is_some());
}

#[test]
fn a_broken_cover_is_replaced() {
    let disk = Disk::new("broken");
    assert!(disk.start(None, Ok(&COVER[..200])).error().is_some());
    // This try finds the broken one on disk and throws it away.
    assert!(disk.start(None, Ok(COVER)).error().is_some());
    assert_eq!(disk.asked(), 1);
    assert!(disk.start(None, Ok(COVER)).size().is_some());
    assert_eq!(disk.asked(), 2);
}

#[test]
fn a_saved_song_uses_its_own_file_and_stores_no_copy() {
    let disk = Disk::new("saved");
    fs::create_dir_all(&disk.0).unwrap();
    let file = disk.0.join("song.jpg");
    fs::write(&file, COVER).unwrap();
    assert!(disk.start(Some(file), Err("offline")).size().is_some());
    assert_eq!(disk.asked(), 0);
    assert!(!disk.0.join("covers").exists());
}

#[test]
fn a_kept_song_without_its_file_uses_the_cover_seen_before() {
    let disk = Disk::new("kept");
    assert!(disk.start(None, Ok(COVER)).size().is_some());
    assert!(disk.start(Some(disk.0.join("none.jpg")), Err("offline")).size().is_some());
    assert_eq!(disk.asked(), 1);
}

#[test]
fn covers_still_load_when_the_folder_does_not_work() {
    let disk = Disk::new("blocked");
    fs::create_dir_all(&disk.0).unwrap();
    fs::write(disk.0.join("covers"), "a file is in the way").unwrap();
    assert!(disk.start(None, Ok(COVER)).size().is_some());
}
