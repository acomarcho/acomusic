use super::*;
use crate::{core, scenes, tests::Alone};
use rune::{Env, Runtime};
use std::fs;

const WINDOW: (f32, f32) = (1080.0, 760.0);

fn settle(rt: &mut Runtime<App>) { for _ in 0..60 { rt.frame(1.0 / 60.0); } }

/// A scene as it looks once everything is in place, with this much room taken by the system: top, right, bottom, left.
fn scene(name: &str, size: (f32, f32), safe: [f32; 4]) -> (Runtime<App>, Alone) {
    let (mut s, one) = crate::tests::app(size);
    scenes::ALL.iter().find(|(n, _)| *n == name).unwrap().1(&mut s);
    let mut rt = Runtime::new(s, root, size, Env::new(true, 2.0));
    rt.set_safe_area(safe);
    settle(&mut rt);
    (rt, one)
}

fn press(rt: &mut Runtime<App>, key: &str) { presses(rt, key, 1) }

/// Quick presses that all wait for the same frame, as after a stall.
fn presses(rt: &mut Runtime<App>, key: &str, times: usize) {
    let [x, y, w, h] = rt.elements().iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}")).rect;
    let (x, y) = (x + w / 2.0, y + h / 2.0);
    rt.pointer_move(x, y);
    for _ in 0..times {
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
    }
    settle(rt);
}

fn albums(s: &App) -> Vec<(String, usize)> { s.library.albums.iter().map(|a| (a.title.clone(), a.songs.len())).collect() }

/// While `work` runs, nothing can be saved.
#[cfg(unix)]
fn unsaved(work: impl FnOnce()) {
    use std::os::unix::fs::PermissionsExt;
    let folder = core::cover_file("x").parent().unwrap().parent().unwrap().to_path_buf();
    let may = |mode| fs::set_permissions(&folder, fs::Permissions::from_mode(mode)).unwrap();
    may(0o555);
    work();
    may(0o755);
}

/// Windows folders have no such switch, but a file held open for one alone can't be replaced.
#[cfg(windows)]
fn unsaved(work: impl FnOnce()) {
    use std::os::windows::fs::OpenOptionsExt;
    let library = core::cover_file("x").parent().unwrap().parent().unwrap().join("library.json");
    let _held = fs::File::options().read(true).share_mode(0).open(library).unwrap();
    work();
}

#[test]
fn a_new_album_for_a_song_closes_the_sheet() {
    for times in [1, 2] {
        let (mut rt, _one) = scene("add", WINDOW, [0.0; 4]);
        let before = albums(&rt.state);
        presses(&mut rt, "pick-new", times);
        let after = albums(&rt.state);
        assert_eq!(after[..before.len()], before);
        assert!(after.len() == before.len() + 1 && after.last().unwrap().1 == 1, "{times} presses: {after:?}");
        assert!(rt.state.sheet == Sheet::None);
    }
}

#[test]
fn an_album_that_couldnt_be_saved_opens_no_other() {
    let (mut rt, _one) = scene("library", WINDOW, [0.0; 4]);
    let before = albums(&rt.state);
    unsaved(|| press(&mut rt, "album-new"));
    assert!(rt.state.notice.is_some());
    assert!(rt.state.page == Page::Library);
    assert_eq!(albums(&rt.state), before);
}

/// A camera or a bar at the side takes room, and the tiles get smaller instead of fewer.
#[test]
fn four_albums_stand_in_a_row_beside_a_camera() {
    for (size, right, left) in [((892.0, 412.0), 0.0, 0.0), ((892.0, 412.0), 48.0, 24.0), ((932.0, 430.0), 48.0, 24.0), ((800.0, 360.0), 0.0, 24.0)] {
        for page in ["offline-library", "export"] {
            let (mut rt, _one) = scene(page, size, [0.0, right, 0.0, left]);
            // Three would fit in a row at the old size too.
            while rt.state.library.albums.len() < 4 { rt.state.change(Change::CreateAlbum("One more".into())) }
            settle(&mut rt);
            let tiles: Vec<_> = rt.elements().into_iter().filter(|e| e.key.as_deref().is_some_and(|k| k == "offline" || k.starts_with("album-"))).map(|e| e.rect).collect();
            let top = tiles.iter().map(|r| r[1]).fold(f32::MAX, f32::min);
            let row = tiles.iter().filter(|r| r[1] == top).count();
            assert_eq!(row, tiles.len().min(4), "{page} at {size:?} with {right} and {left} taken: {tiles:?}");
        }
    }
}

#[test]
fn a_screen_reader_hears_which_albums_are_ticked() {
    let (rt, _one) = scene("export", WINDOW, [0.0; 4]);
    let picked = &rt.state.picked;
    let tree = rt.accessibility_tree();
    let mut seen = 0;
    for a in &rt.state.library.albums {
        let key = format!("album-{}", a.id);
        let (_, tile) = tree.nodes.iter().find(|(_, n)| n.author_id() == Some(&key)).unwrap();
        assert_eq!(format!("{:?}", tile.toggled()), format!("Some({})", if picked.contains(&a.id) { "True" } else { "False" }), "{}", a.title);
        seen += 1;
    }
    assert!(!picked.is_empty() && picked.len() < seen, "the scene needs both kinds");
}
