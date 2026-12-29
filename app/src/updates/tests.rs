use super::*;
use crate::tests::stocked_on;
use crate::platform::{System, Updates};
use std::{path::Path, sync::Mutex};

fn update(version: &str, news: bool) -> Option<Update> { Some(Update { version: version.into(), sha256: "aa".into(), news }) }

fn step(s: &App) -> &Step { &s.updates.newer.as_ref().unwrap().step }

#[test]
fn a_new_version_is_told_once_and_the_message_leads_to_it() {
    let (mut s, _one) = stocked_on(System::default());
    s.found_update(None);
    assert!(s.updates.newer.is_none() && s.notice.is_none() && s.updates.looked.is_some());
    s.open = true;
    s.found_update(update("9.0.0", true));
    assert_eq!(s.notice.as_ref().unwrap().0, "Version 9.0.0 is available");
    s.press_notice();
    assert!(s.notice.is_none() && !s.open && s.page == Page::Settings);
    // Other messages only go away.
    s.go(Page::Library);
    s.say("nothing new".into());
    s.press_notice();
    assert!(s.page == Page::Library);
    // Told on an earlier day.
    s.found_update(update("9.1.0", false));
    assert!(s.notice.is_none() && s.updates.newer.as_ref().unwrap().update.version == "9.1.0");
}

#[test]
fn another_look_never_disturbs_one_on_its_way() {
    let (mut s, _one) = stocked_on(System::default());
    s.found_update(update("9.0.0", false));
    for at in [Step::Coming(0.5), Step::Placing, Step::Ready] {
        s.updates.newer.as_mut().unwrap().step = at.clone();
        for version in ["9.0.0", "9.1.0"] {
            s.found_update(update(version, true));
            assert_eq!(*step(&s), at);
        }
        // Its release was taken back.
        s.found_update(None);
        assert_eq!(*step(&s), at);
    }
    s.updates.newer.as_mut().unwrap().step = Step::Failed("can't reach GitHub".into());
    s.found_update(update("9.1.0", false));
    assert_eq!(*step(&s), Step::Found);
    s.found_update(None);
    assert!(s.updates.newer.is_none());
    // Nothing fits this system.
    s.found_update(Some(Update { version: "9.2.0".into(), ..Update::default() }));
    assert_eq!(*step(&s), Step::Page);
}

/// Says this about each file it is given.
struct Installer(Mutex<Vec<io::Result<()>>>);

impl Updates for Installer {
    fn kind(&self) -> Option<&'static str> { Some("test.zip") }
    fn install(&self, _: &Path) -> io::Result<()> { self.0.lock().unwrap().remove(0) }
}

#[test]
fn what_the_system_says_decides_what_comes_next() {
    let how = Installer(Mutex::new(vec![Ok(()), Err(io::ErrorKind::Interrupted.into()), Err(io::ErrorKind::PermissionDenied.into())]));
    for want in [Step::Ready, Step::Found, Step::Page] { assert_eq!(settle(how.install(Path::new("x"))), want) }
    assert_eq!(get(&crate::platform::Untouched, &update("9.0.0", false).unwrap(), |_| {}), Step::Page);
}

/// Asks the real GitHub and downloads a release, so only by hand: `cargo test --lib -- --ignored github`.
#[test]
#[ignore]
fn github_has_the_newest_release_and_gives_all_of_it() {
    let (_s, _one) = stocked_on(System::default());
    // SAFETY: only one test has an app at a time, and the next one sets it again.
    unsafe { std::env::remove_var("ACOMUSIC_OFFLINE") };
    let kind = "windows-setup.exe";
    let update = core::newer(RELEASES, "0.0.1", kind).unwrap().unwrap();
    assert_eq!(core::newer(RELEASES, &update.version, kind).unwrap(), None);
    let mut pieces = 0;
    let file = loop {
        let piece = core::get_update(RELEASES, &update, kind).unwrap();
        pieces += 1;
        if piece.have == piece.bytes { break piece }
    };
    println!("{} in {pieces} pieces, {} bytes", update.version, file.bytes);
    assert_eq!(std::fs::metadata(file.file).unwrap().len(), file.bytes);
}
