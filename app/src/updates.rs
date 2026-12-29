//! New versions of the app. It looks for one by itself, but gets and installs one only when someone asks for that. How a
//! system puts it in place is up to `Platform::updates`.

use crate::{App, Page, core::{self, Piece, Trouble, Update}, platform, player};
use rune::{AppHandle, Tx};
use std::{io, thread::sleep, time::{Duration, Instant}};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const RELEASES: &str = "https://github.com/acomarcho/acomusic/releases";
/// So long after a look that worked there is another one. Without a network it is the next tick.
const AGAIN: Duration = Duration::from_secs(6 * 3600);
const TICK: Duration = Duration::from_secs(600);
/// So often a piece may fail to come. A press goes on from there.
const TRIES: usize = 3;

/// A newer version, and how far along it is.
#[derive(Clone)]
pub struct Newer { pub update: Update, pub step: Step }

#[derive(Clone, PartialEq, Debug)]
pub enum Step {
    /// It waits for someone to ask for it.
    Found,
    /// This part of the download is here, from 0 to 1.
    Coming(f32),
    Placing,
    /// In place. The next start is the new version.
    Ready,
    /// Why it didn't come.
    Failed(String),
    /// Only the page of the release helps: no download fits, or this installation can't be changed.
    Page,
}

#[derive(Default)]
pub struct Updates {
    pub newer: Option<Newer>,
    /// When the last look worked.
    pub looked: Option<Instant>,
}

/// Where new versions come from. Test builds can have a folder instead.
#[derive(Clone, Copy)]
struct Source {
    newer: fn(kind: &str) -> Result<Option<Update>, Trouble>,
    /// The next piece of the download.
    get: fn(&Update, kind: &str) -> Result<Piece, Trouble>,
}

const GITHUB: Source = Source { newer: |kind| core::newer(RELEASES, VERSION, kind), get: |update, kind| core::get_update(RELEASES, update, kind) };

fn source() -> Source {
    #[cfg(any(feature = "dev", feature = "drive"))]
    if folder::there() { return folder::FOLDER }
    GITHUB
}

#[cfg(any(feature = "dev", feature = "drive"))]
mod folder;

/// Looks for a new version now, and again every few hours for as long as the app runs.
pub fn watch(handle: AppHandle<App>) {
    // Tests and pictures don't ask GitHub.
    #[cfg(feature = "dev")]
    if rune::is_headless() && !folder::there() { return }
    std::thread::spawn(move || loop {
        handle.update_if(|s, _| {
            s.look_for_update();
            false
        });
        sleep(TICK);
    });
}

/// Gets all of it, and puts it in place.
fn get(how: &dyn platform::Updates, update: &Update, tell: impl Fn(Step)) -> Step {
    let Some(kind) = how.kind() else { return Step::Page };
    let mut tries = 0;
    let file = loop {
        match (source().get)(update, kind) {
            Ok(piece) if piece.have == piece.bytes => break piece.file,
            Ok(piece) => {
                tries = 0;
                tell(Step::Coming(piece.have as f32 / piece.bytes as f32));
            }
            Err(t) if t.refused || t.full || tries == TRIES => return Step::Failed(t.why),
            Err(_) => {
                sleep(player::wait(tries));
                tries += 1;
            }
        }
    };
    tell(Step::Placing);
    settle(how.install(&file))
}

fn settle(installed: io::Result<()>) -> Step {
    match installed {
        Ok(()) => Step::Ready,
        // Someone said no.
        Err(e) if e.kind() == io::ErrorKind::Interrupted => Step::Found,
        Err(e) => {
            eprintln!("acomusic: the update can't be installed: {e}");
            Step::Page
        }
    }
}

impl Updates {
    /// One comes, or is in place and waits for the next start. Until then there is no use in another.
    fn busy(&self) -> bool { self.newer.as_ref().is_some_and(|x| matches!(x.step, Step::Coming(_) | Step::Placing | Step::Ready)) }
}

impl App {
    /// Unless there was a look not long ago, or nobody wants that.
    fn look_for_update(&self) {
        // A look removes the downloads of other versions than the newest, also one that is still coming.
        if !self.library.updates || self.updates.busy() || self.updates.looked.is_some_and(|at| at.elapsed() < AGAIN) { return }
        let (how, handle) = (self.system.updates(), self.handle.clone());
        std::thread::spawn(move || {
            if let Ok(found) = (source().newer)(how.kind().unwrap_or("")) { handle.update(move |s, _| s.found_update(found)) }
        });
    }

    pub fn found_update(&mut self, found: Option<Update>) {
        self.updates.looked = Some(Instant::now());
        // One on its way or in place stays, also when its release was taken back since.
        if self.updates.busy() { return }
        let Some(update) = found else { return self.updates.newer = None };
        if self.updates.newer.as_ref().is_some_and(|x| x.update.version == update.version) { return }
        if update.news { self.say_and_lead(format!("Version {} is available", update.version), Page::Settings) }
        let step = if update.sha256.is_empty() { Step::Page } else { Step::Found };
        self.updates.newer = Some(Newer { update, step });
    }

    /// A press on the row in the settings: the next step.
    pub fn press_update(&mut self, tx: &mut Tx) {
        let how = self.system.updates();
        let Some(newer) = &mut self.updates.newer else { return };
        match newer.step {
            Step::Found | Step::Failed(_) => {
                newer.step = Step::Coming(0.0);
                let (update, handle) = (newer.update.clone(), self.handle.clone());
                std::thread::spawn(move || {
                    let tell = |step: Step| handle.update(move |s, _| if let Some(newer) = &mut s.updates.newer { newer.step = step });
                    tell(get(how, &update, tell));
                });
            }
            Step::Coming(_) | Step::Placing => {}
            Step::Ready => how.restart(tx),
            Step::Page => { let _ = tx.open_url(&format!("{}/tag/v{}", RELEASES, newer.update.version)); }
        }
    }
}

#[cfg(all(test, feature = "dev"))]
mod tests;
