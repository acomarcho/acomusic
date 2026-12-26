//! Apple's own player on a playlist link from `playlist.rs`. Rune's can't play playlists on a Mac: it looks for an
//! audio track before playing, and Apple only lists one later.

use crate::platform::{News, Player};
use rune::PlayerState;
use rune_objc::av_foundation::{AVPlayer, AVPlayerItem, AVPlayerItemDidPlayToEndTimeNotification, AVPlayerItemFailedToPlayToEndTimeNotification, AVPlayerItemStatus, AVPlayerTimeControlStatus};
use rune_objc::core_media::{CMTime, CMTimeFlags};
use rune_objc::foundation::{NSNotification, NSNotificationCenter, NSURL};
use rune_objc::{AnyObject, BOOL, NSString, RcBlock, Retained};
use std::{ptr::NonNull, sync::{Arc, atomic::{AtomicBool, AtomicU64, Ordering::Relaxed}}};

/// Lives on the main thread, like everything in `App`.
pub struct Apple {
    player: Retained<AVPlayer>,
    item: Retained<AVPlayerItem>,
    ended: Arc<AtomicBool>,
    broke: Arc<AtomicBool>,
    observers: [Retained<AnyObject>; 2],
    /// Where the latest jump goes. Until it lands, Apple still tells the old time.
    target: f64,
    jumps: u64,
    landed: Arc<AtomicU64>,
    news: News,
}

impl Apple {
    pub fn new(link: &str, news: News) -> Option<Apple> {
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
            Some(Apple { player, item, ended, broke, observers, target: 0.0, jumps: 0, landed: Arc::default(), news })
        }
    }
}

impl Player for Apple {
    fn play(&mut self) { self.player.play() }
    fn pause(&mut self) { self.player.pause() }
    fn set_volume(&mut self, volume: f32) { self.player.set_volume(volume) }
    fn is_playing(&self) -> bool { self.player.rate() > 0.0 }

    fn seek(&mut self, secs: f64) {
        self.jumps += 1;
        self.target = secs;
        let jump = self.jumps;
        let (landed, news) = (self.landed.clone(), self.news.clone());
        let done = RcBlock::new(move |_: BOOL| {
            landed.fetch_max(jump, Relaxed);
            news();
        });
        let to = CMTime { value: (secs * 1000.0) as i64, timescale: 1000, flags: CMTimeFlags::Valid, epoch: 0 };
        // SAFETY: Apple copies the block, which only holds things any thread may use.
        unsafe { self.player.seek_to_time_with_tolerance_completion_handler(to, CMTime::ZERO, CMTime::ZERO, &done) }
    }

    fn time(&self) -> f64 {
        if self.landed.load(Relaxed) < self.jumps { return self.target }
        secs(self.player.current_time()).unwrap_or(0.0)
    }

    fn duration(&self) -> Option<f64> { secs(self.item.duration()) }

    fn state(&self) -> PlayerState {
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

impl Drop for Apple {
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
