//! Android: tells `Sound.kt` what is playing and does what its buttons ask, and hands `Speaker.kt` the sound of our own
//! player. Rune's player has habits here that need care.

mod folders;

use super::{Habits, Platform, Playing};
use crate::{App, local::Disk, remote::Ask, tuned::Run};
use rune::AppHandle;
use rune_core::android_ffi::{JNIEnv, jboolean, jclass, jint, jlong, jobject, jstring};
use std::sync::{Arc, Condvar, Mutex, atomic::{AtomicU32, Ordering::Relaxed}};

static APP: Mutex<Option<AppHandle<App>>> = Mutex::new(None);
/// The latest news for `Sound.kt`, until it takes it.
static NOW: Mutex<Option<String>> = Mutex::new(None);
static NEWS: Condvar = Condvar::new();

pub struct Android;

impl Platform for Android {
    fn attach(&self, app: rune::App<App>, handle: &AppHandle<App>) -> rune::App<App> {
        *APP.lock().unwrap() = Some(handle.clone());
        app.media_keys()
    }

    fn has_volume(&self) -> bool { false }

    /// Rune's player fills its buffer in bursts, about every 0.12 s, and its position goes in such steps too. Right after
    /// a step it is right, which is when it is furthest ahead.
    fn habits(&self) -> Habits {
        Habits { looks: 36, wobble: 0.2, close: 0.015, slow_volume: true, hangs: true, stops_when_hidden: true, ..Habits::default() }
    }

    fn lag(&self) -> f64 { f64::from(LAG.load(Relaxed)) / 1000.0 }

    fn speak(&self, run: Arc<Run>) {
        RUNS.lock().unwrap().push(run);
        RUN_NEWS.notify_one();
    }

    fn disk(&self) -> &'static dyn Disk { &folders::Folders }

    fn show_playing(&self, now: &Playing) {
        let ms = |secs: f64| (secs * 1000.0) as u64;
        // Each has a line of its own.
        let [title, artist, album] = [&now.song.title, &now.song.artist, &now.song.album].map(|text| text.replace('\n', " "));
        *NOW.lock().unwrap() = Some(format!(
            "{}\n{}\n{}\n{}\n{}\n{}\n{}\n{title}\n{artist}\n{album}",
            now.on, now.pace(), ms(now.at), ms(now.length), now.next, now.repeat as u8, now.cover,
        ));
        NEWS.notify_one();
    }

    fn show_saving(&self, left: usize) {
        LEFT.lock().unwrap().0 = left;
        LEFT_NEWS.notify_one();
    }
}

/// Sound that waits for `Speaker.kt` to play it.
static RUNS: Mutex<Vec<Arc<Run>>> = Mutex::new(vec![]);
static RUN_NEWS: Condvar = Condvar::new();
/// Milliseconds between what Rune's player tells as its position and what is heard.
static LAG: AtomicU32 = AtomicU32::new(0);

/// Waits for the next sound to play and hands it over. `Speaker.kt` gives it back to `fill`, and at last to `close`.
#[unsafe(no_mangle)]
extern "system" fn Java_dev_acomusic_app_Speaker_next(_: *mut JNIEnv, _: jclass) -> jlong {
    let mut runs = RUN_NEWS.wait_while(RUNS.lock().unwrap(), |runs| runs.is_empty()).unwrap();
    Arc::into_raw(runs.remove(0)) as jlong
}

#[unsafe(no_mangle)]
extern "system" fn Java_dev_acomusic_app_Speaker_lag(_: *mut JNIEnv, _: jclass, ms: jint) { LAG.store(ms.max(0) as u32, Relaxed) }

#[unsafe(no_mangle)]
extern "system" fn Java_dev_acomusic_app_Speaker_rate(_: *mut JNIEnv, _: jclass, run: jlong) -> jint {
    // SAFETY: from `next`, and not closed yet.
    unsafe { &*(run as *const Run) }.rate as jint
}

/// Puts the next `frames` of sound in `to`, a direct buffer. False when all of it was heard.
#[unsafe(no_mangle)]
extern "system" fn Java_dev_acomusic_app_Speaker_fill(env: *mut JNIEnv, _: jclass, run: jlong, to: jobject, frames: jint, heard: jlong) -> jboolean {
    // SAFETY: `run` is from `next` and not closed yet. Slot 230 of Java's table, which Rune leaves without a name, is
    // `GetDirectBufferAddress`. Only the calling thread has the buffer, it has room for `frames`, and any bytes are floats.
    unsafe {
        let address: extern "system" fn(*mut JNIEnv, jobject) -> *mut acomusic_stretch::Frame = std::mem::transmute((**env)._pad_229_232[1]);
        let to = std::slice::from_raw_parts_mut(address(env, to), frames as usize);
        (*(run as *const Run)).fill(to, heard as u64) as jboolean
    }
}

#[unsafe(no_mangle)]
extern "system" fn Java_dev_acomusic_app_Speaker_close(_: *mut JNIEnv, _: jclass, run: jlong, broke: jboolean) {
    // SAFETY: from `next`, and this is the only call that takes it back.
    let run = unsafe { Arc::from_raw(run as *const Run) };
    if broke != 0 { run.fail() }
}

/// How many songs are still to come for offline, and what `Saving.kt` knows of that.
static LEFT: Mutex<(usize, usize)> = Mutex::new((0, 0));
static LEFT_NEWS: Condvar = Condvar::new();

#[unsafe(no_mangle)]
extern "system" fn Java_dev_acomusic_app_Saving_next(_: *mut JNIEnv, _: jclass) -> jint {
    let mut left = LEFT_NEWS.wait_while(LEFT.lock().unwrap(), |(now, told)| now == told).unwrap();
    left.1 = left.0;
    left.0 as jint
}

#[unsafe(no_mangle)]
extern "system" fn Java_dev_acomusic_app_Sound_next(env: *mut JNIEnv, _: jclass) -> jstring {
    let mut now = NEWS.wait_while(NOW.lock().unwrap(), |now| now.is_none()).unwrap();
    string(env, &now.take().unwrap_or_default())
}

/// These words for Java.
fn string(env: *mut JNIEnv, words: &str) -> jstring {
    let text: Vec<u16> = words.encode_utf16().collect();
    // SAFETY: Java passes its own live `env`, and `text` outlives the call that copies it.
    unsafe { (**env).NewString.unwrap()(env, text.as_ptr(), text.len() as i32) }
}

#[unsafe(no_mangle)]
extern "system" fn Java_dev_acomusic_app_Sound_press(_: *mut JNIEnv, _: jclass, what: jint, ms: jlong) {
    let Some(app) = APP.lock().unwrap().clone() else { return };
    app.update(move |s, _| {
        s.obey(match what {
            1 => Ask::Play,
            2 => Ask::Pause,
            3 => Ask::Next,
            4 => Ask::Previous,
            5 => Ask::To(ms as f64 / 1000.0),
            6 => Ask::TurnRepeat,
            _ => { s.follow_sound(); return }
        });
    });
}
