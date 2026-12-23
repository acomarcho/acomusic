//! Drives the player through play, pause, seek and end-of-track, logging the position it reports.
//! `Pulse --media SRC --selftest LOG [--close-at SECS]`

use rune::{Player, PlayerState};
use std::fs::File;
use std::io::Write;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Step { Load, Play, Paused, Seeking, PlayOut, Done }

pub struct SelfTest {
    log: File,
    began: Instant,
    step: Step,
    since: Instant,
    last_line: Instant,
    close_at: Option<f64>,
}

/// What the app must do for the test.
#[derive(PartialEq)]
pub enum Ask { Nothing, CloseWindow, Quit }

impl SelfTest {
    pub fn new(path: &str, close_at: Option<f64>) -> Self {
        let now = Instant::now();
        let log = File::create(path).expect("create the self-test log");
        Self { log, began: now, step: Step::Load, since: now, last_line: now, close_at }
    }

    pub fn note(&mut self, what: &str) {
        writeln!(self.log, "{:>7.2}s  {what}", self.began.elapsed().as_secs_f64()).ok();
    }

    fn go(&mut self, step: Step, what: &str) {
        (self.step, self.since) = (step, Instant::now());
        self.note(&format!("-- {what}"));
    }

    /// `from` names the caller, which shows what still runs once the window is closed.
    pub fn tick(&mut self, p: &Player, from: &str) -> Ask {
        let (pos, dur, state) = (p.time(), p.duration(), p.state());
        if self.last_line.elapsed() >= Duration::from_millis(500) {
            self.last_line = Instant::now();
            let dur = dur.map_or("?".into(), |d| format!("{d:.2}"));
            self.note(&format!("pos {pos:>7.3} / {dur}  {state:?}  [{from}]"));
        }
        if let PlayerState::Failed(why) = &state {
            self.note(&format!("FAILED {why}"));
            return Ask::Quit;
        }
        if self.close_at.is_some_and(|at| pos >= at) {
            self.close_at = None;
            self.note("-- closing the window");
            return Ask::CloseWindow;
        }
        let waited = self.since.elapsed();
        match self.step {
            Step::Load if dur.is_some() => {
                p.play();
                self.go(Step::Play, "loaded; play");
            }
            Step::Play if pos >= 3.0 => {
                p.pause();
                self.go(Step::Paused, "pause; the position must hold still");
            }
            Step::Paused if waited > Duration::from_millis(1600) => {
                let to = dur.unwrap_or(0.0) - 5.0;
                p.seek(to);
                self.go(Step::Seeking, &format!("seek to {to:.2} while paused"));
            }
            Step::Seeking if !p.is_seeking() && waited > Duration::from_millis(600) => {
                p.play();
                self.go(Step::PlayOut, &format!("seek landed at {pos:.3}; play to the end"));
            }
            Step::PlayOut if state == PlayerState::Ended => {
                self.go(Step::Done, &format!("ENDED at {pos:.3}, seen by {from}"));
            }
            Step::Done if waited > Duration::from_millis(1000) => return Ask::Quit,
            _ if waited > Duration::from_secs(20) => {
                self.note(&format!("STUCK in {:?}", self.step));
                return Ask::Quit;
            }
            _ => {}
        }
        Ask::Nothing
    }
}
