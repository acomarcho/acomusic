//! Android's side of playback: tells `Sound.kt` what is playing, and does what its buttons ask.

use crate::{App, core::{self, Change}};
use rune::AppHandle;
use rune_core::android_ffi::{JNIEnv, jclass, jint, jlong, jstring};
use std::sync::{Condvar, Mutex};

static APP: Mutex<Option<AppHandle<App>>> = Mutex::new(None);
/// The latest news for `Sound.kt`, until it takes it.
static NOW: Mutex<Option<String>> = Mutex::new(None);
static NEWS: Condvar = Condvar::new();

pub fn attach(handle: AppHandle<App>) {
    *APP.lock().unwrap() = Some(handle);
}

pub fn tell(s: &App) {
    let Some(song) = s.song() else { return };
    let ms = |secs: f64| (secs * 1000.0) as u64;
    let p = &s.playback;
    let art = if s.library.saved.contains(&song.id) { format!("file://{}", core::cover_file(&song.id).display()) } else { song.art.clone() };
    *NOW.lock().unwrap() = Some(format!(
        "{}\n{}\n{}\n{}\n{}\n{}\n{}",
        p.is_on(), p.is_loading(), ms(p.time()), ms(p.duration()), song.title, song.artist, art,
    ));
    NEWS.notify_one();
}

/// How many songs are still to come for offline, and what `Saving.kt` knows of that.
static LEFT: Mutex<(usize, usize)> = Mutex::new((0, 0));
static LEFT_NEWS: Condvar = Condvar::new();

pub fn tell_saving(left: usize) {
    LEFT.lock().unwrap().0 = left;
    LEFT_NEWS.notify_one();
}

#[unsafe(no_mangle)]
extern "system" fn Java_dev_acomusic_app_Saving_next(_: *mut JNIEnv, _: jclass) -> jint {
    let mut left = LEFT_NEWS.wait_while(LEFT.lock().unwrap(), |(now, told)| now == told).unwrap();
    left.1 = left.0;
    left.0 as jint
}

#[unsafe(no_mangle)]
extern "system" fn Java_dev_acomusic_app_Sound_next(env: *mut JNIEnv, _: jclass) -> jstring {
    let mut now = NEWS.wait_while(NOW.lock().unwrap(), |now| now.is_none()).unwrap();
    let text: Vec<u16> = now.take().unwrap_or_default().encode_utf16().collect();
    // SAFETY: Java passes its own live `env`, and `text` outlives the call that copies it.
    unsafe { (**env).NewString.unwrap()(env, text.as_ptr(), text.len() as i32) }
}

#[unsafe(no_mangle)]
extern "system" fn Java_dev_acomusic_app_Sound_press(_: *mut JNIEnv, _: jclass, what: jint, ms: jlong) {
    let Some(app) = APP.lock().unwrap().clone() else { return };
    app.update(move |s, _| {
        match what {
            1 if !s.playback.is_on() => s.toggle(),
            2 if s.playback.is_on() => s.toggle(),
            3 => s.change(Change::Next),
            4 => s.previous(),
            5 => s.seek(ms as f64 / 1000.0),
            _ => {}
        }
        s.follow_sound();
    });
}
