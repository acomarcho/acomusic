//! Folders on Android. Files there have no paths that an app may use, only ids that another app opens for it, and only
//! Java can ask. So `Folders.kt` does the work: it takes what is to be done from here, and brings the answers.

use crate::{App, local::{CANT_OPEN, Disk, Entry}};
use rune::Tx;
use rune_core::android_ffi::{JNIEnv, jclass, jint, jstring};
use std::{collections::{HashMap, VecDeque}, fs::File, io, os::fd::FromRawFd, sync::{Condvar, Mutex, mpsc}};

/// Between the parts of an entry, and between entries. The same ones are in `Folders.kt`.
const PART: char = '\u{1}';
const END: char = '\u{2}';

type Answer = (Option<File>, Option<String>);

#[derive(Default)]
struct Desk { last: i32, jobs: VecDeque<String>, waiting: Option<HashMap<i32, mpsc::Sender<Answer>>> }

static DESK: Mutex<Desk> = Mutex::new(Desk { last: 0, jobs: VecDeque::new(), waiting: None });
static JOBS: Condvar = Condvar::new();

/// Has `Folders.kt` do something. The answer comes later.
pub fn ask(what: &str, place: &str, key: &str) -> mpsc::Receiver<Answer> {
    let (tell, told) = mpsc::channel();
    let mut desk = DESK.lock().unwrap();
    desk.last += 1;
    let id = desk.last;
    desk.jobs.push_back(format!("{id}{PART}{what}{PART}{place}{PART}{key}"));
    desk.waiting.get_or_insert_default().insert(id, tell);
    JOBS.notify_one();
    told
}

pub struct Folders;

impl Disk for Folders {
    fn pick(&self, _: &mut App, _: &mut Tx) { ask("pick", "", ""); }

    fn list(&self, place: &str) -> io::Result<Vec<Entry>> {
        let words = ask("list", place, "").recv().ok().and_then(|(_, words)| words).ok_or(io::ErrorKind::NotFound)?;
        Ok(words.split_terminator(END).filter_map(|line| {
            let mut parts = line.split(PART);
            let mut next = || parts.next();
            Some(Entry { key: next()?.into(), name: next()?.into(), bytes: next()?.parse().ok()?, changed: next()?.parse().ok()? })
        }).collect())
    }

    fn open(&self, place: &str, key: &str) -> io::Result<File> {
        ask("open", place, key).recv().ok().and_then(|(file, _)| file).ok_or_else(|| io::ErrorKind::NotFound.into())
    }

    fn forget(&self, place: &str) { ask("forget", place, ""); }
}

/// The words of a Java string. `None` for null.
fn words(env: *mut JNIEnv, from: jstring) -> Option<String> {
    if from.is_null() { return None }
    // SAFETY: Java passes its own live `env` and string, and the letters are given back before anything else happens.
    unsafe {
        let len = (**env).GetStringLength.unwrap()(env, from) as usize;
        let letters = (**env).GetStringChars.unwrap()(env, from, std::ptr::null_mut());
        if letters.is_null() { return None }
        let text = String::from_utf16_lossy(std::slice::from_raw_parts(letters, len));
        (**env).ReleaseStringChars.unwrap()(env, from, letters);
        Some(text)
    }
}

#[unsafe(no_mangle)]
extern "system" fn Java_dev_acomusic_app_Folders_next(env: *mut JNIEnv, _: jclass) -> jstring {
    let job = JOBS.wait_while(DESK.lock().unwrap(), |desk| desk.jobs.is_empty()).unwrap().jobs.pop_front().unwrap_or_default();
    super::string(env, &job)
}

#[unsafe(no_mangle)]
extern "system" fn Java_dev_acomusic_app_Folders_answer(env: *mut JNIEnv, _: jclass, id: jint, file: jint, text: jstring) {
    // SAFETY: Java let go of it, so it is ours to close.
    let file = (file >= 0).then(|| unsafe { File::from_raw_fd(file) });
    let to = DESK.lock().unwrap().waiting.as_mut().and_then(|all| all.remove(&id));
    // For a few things nobody waits.
    if let Some(to) = to { to.send((file, words(env, text))).ok(); }
}

#[unsafe(no_mangle)]
extern "system" fn Java_dev_acomusic_app_Folders_chose(env: *mut JNIEnv, _: jclass, place: jstring, name: jstring) {
    let chosen = words(env, place).zip(words(env, name));
    let Some(app) = super::APP.lock().unwrap().clone() else { return };
    app.update(move |s, _| match chosen {
        Some((place, name)) => s.add_folder(&place, &name),
        None => s.say(CANT_OPEN.into()),
    });
}
