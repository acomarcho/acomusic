//! Keeps songs on the server, one after the other. They are there without YouTube, but not without the server.

use crate::{App, core::{self, Song}};
use rune::AppHandle;

#[derive(Default)]
pub struct Saver {
    todo: Vec<Song>,
    running: bool,
    pub now: Option<(String, f32)>,
    pub full: bool,
    pub refused: Vec<String>,
}

impl Saver {
    pub fn follow(&mut self, todo: Vec<Song>, handle: &AppHandle<App>) {
        if todo.is_empty() { self.now = None }
        self.todo = todo;
        if !self.running { self.next(handle) }
    }

    fn next(&mut self, handle: &AppHandle<App>) {
        self.running = !self.todo.is_empty();
        let Some(song) = self.todo.first().cloned() else { return };
        let handle = handle.clone();
        core::save(&song.clone(), move |got| {
            let again = handle.clone();
            handle.update(move |s, _| {
                match got {
                    Ok(piece) => s.saving(&song.id, piece.have as f32 / piece.bytes.max(1) as f32),
                    Err(t) => s.not_saved(&song, t),
                }
                s.saver.next(&again);
            });
        });
    }
}
