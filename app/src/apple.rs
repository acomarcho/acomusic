//! macOS: Apple's own player on a playlist link from `playlist.rs`. It has the same methods as
//! `rune::Player`, which other systems use. Rune's can't play playlists on a Mac: it looks for an audio
//! track before playing, and Apple only lists one later.

use rune::PlayerState;
use rune_objc::av_foundation::{AVPlayer, AVPlayerItem, AVPlayerItemDidPlayToEndTimeNotification, AVPlayerItemFailedToPlayToEndTimeNotification, AVPlayerItemStatus, AVPlayerTimeControlStatus};
use rune_objc::core_media::{CMTime, CMTimeFlags};
use rune_objc::foundation::{NSNotification, NSNotificationCenter, NSURL};
use rune_objc::{AnyObject, BOOL, NSString, RcBlock, Retained};
use std::{cell::Cell, ptr::NonNull, sync::{Arc, atomic::{AtomicBool, AtomicU64, Ordering::Relaxed}}};

type News = Arc<dyn Fn() + Send + Sync>;

/// Lives on the main thread, like everything in `App`.
pub struct Player {
    player: Retained<AVPlayer>,
    item: Retained<AVPlayerItem>,
    ended: Arc<AtomicBool>,
    broke: Arc<AtomicBool>,
    observers: [Retained<AnyObject>; 2],
    /// Where the latest jump goes. Until it lands, Apple still tells the old time.
    target: Cell<f64>,
    jumps: Cell<u64>,
    landed: Arc<AtomicU64>,
    news: News,
}

impl Player {
    pub fn new(link: &str, news: News) -> Option<Player> {
        let url = NSURL::with_string(&NSString::from_str(link))?;
        let (ended, broke) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        // SAFETY: documented calls on the main thread with live objects.
        unsafe {
            let item = AVPlayerItem::with_url(&url);
            let player = AVPlayer::with_player_item(Some(&item));
            let observers = [
                watch(&item, AVPlayerItemDidPlayToEndTimeNotification, ended.clone(), news.clone())?,
                watch(&item, AVPlayerItemFailedToPlayToEndTimeNotification, broke.clone(), news.clone())?,
            ];
            Some(Player { player, item, ended, broke, observers, target: Cell::new(0.0), jumps: Cell::new(0), landed: Arc::default(), news })
        }
    }

    pub fn play(&self) { self.player.play() }
    pub fn pause(&self) { self.player.pause() }
    pub fn set_volume(&self, volume: f32) { self.player.set_volume(volume) }

    /// Playing, or about to when more of the song is here.
    pub fn is_playing(&self) -> bool { self.player.rate() > 0.0 }

    pub fn seek(&self, secs: f64) {
        let jump = self.jumps.get() + 1;
        self.jumps.set(jump);
        self.target.set(secs);
        let (landed, news) = (self.landed.clone(), self.news.clone());
        let done = RcBlock::new(move |_: BOOL| {
            landed.fetch_max(jump, Relaxed);
            news();
        });
        let to = CMTime { value: (secs * 1000.0) as i64, timescale: 1000, flags: CMTimeFlags::Valid, epoch: 0 };
        // SAFETY: Apple copies the block, which only holds things any thread may use.
        unsafe { self.player.seek_to_time_with_tolerance_completion_handler(to, CMTime::ZERO, CMTime::ZERO, &done) }
    }

    pub fn time(&self) -> f64 {
        if self.landed.load(Relaxed) < self.jumps.get() { return self.target.get() }
        secs(self.player.current_time()).unwrap_or(0.0)
    }

    pub fn duration(&self) -> Option<f64> { secs(self.item.duration()) }

    pub fn state(&self) -> PlayerState {
        if self.ended.load(Relaxed) { return PlayerState::Ended }
        if self.broke.load(Relaxed) || self.item.status() == AVPlayerItemStatus::Failed {
            return PlayerState::Failed(self.item.error().map_or_else(String::new, |e| e.localized_description().to_string()));
        }
        let waits = self.player.time_control_status() == AVPlayerTimeControlStatus::WaitingToPlayAtSpecifiedRate;
        if waits || self.item.status() == AVPlayerItemStatus::Unknown { PlayerState::Loading }
        else if self.is_playing() { PlayerState::Playing }
        else { PlayerState::Ready }
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        let center = NSNotificationCenter::default_center();
        for observer in &self.observers { center.remove_observer(observer) }
    }
}

/// Raises `flag` when `what` happens to `item`.
///
/// # Safety
/// `what` is one of Apple's notification names.
unsafe fn watch(item: &AVPlayerItem, what: *const AnyObject, flag: Arc<AtomicBool>, news: News) -> Option<Retained<AnyObject>> {
    let block = RcBlock::new(move |_: NonNull<NSNotification>| {
        flag.store(true, Relaxed);
        news();
    });
    // SAFETY: the caller's promise, a live item, and a block that only holds things any thread may use.
    unsafe {
        let name = NSString::retain_ptr(what)?;
        Some(NSNotificationCenter::default_center().add_observer_for_name(Some(&name), Some(item.as_any_object()), None, &block))
    }
}

/// `None` while Apple doesn't know.
fn secs(t: CMTime) -> Option<f64> {
    (t.is_valid() && t.timescale > 0).then(|| t.value as f64 / f64::from(t.timescale))
}
