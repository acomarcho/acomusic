use super::{Icon, Menu};
use crate::App;
use rune::{AppHandle, Tray, TrayEvent, TrayIcon, TrayItem, TraySpec};

pub fn put(app: &AppHandle<App>, picture: fn(u32) -> Vec<u8>, press: fn(&mut App), menu_opens: fn(&mut App), menu: Menu) -> Option<Box<dyn Icon>> {
    let icon = [18, 20, 24, 28, 32, 36, 40, 48].into_iter().fold(TrayIcon::rgba(16, 16, picture(16)), |i, px| i.with_rgba(px, px, picture(px)));
    let mut items: Vec<TrayItem> = menu.iter().map(|(words, _)| TrayItem::action(*words, *words)).collect();
    // The last one ends the app.
    items.insert(items.len() - 1, TrayItem::Separator);
    let spec = TraySpec::new("dev.acomusic.app", "acomusic", icon.point_size(18.0, 18.0).template(true)).tooltip("acomusic").menu(items);
    let app = app.clone();
    // When there is no icon, the Dock or a second start still brings the window back.
    let tray = Tray::new(spec, move |e| match e {
        TrayEvent::Activate { .. } => app.update(move |s, _| press(s)),
        TrayEvent::Menu(id) => app.update(move |s, tx| for (_, act) in menu.iter().filter(|(words, _)| id == *words) { act(s, tx) }),
        TrayEvent::MenuOpened => app.update(move |s, _| menu_opens(s)),
        _ => {}
    });
    Some(Box::new(tray.ok()?))
}

impl Icon for Tray {
    fn rect(&self) -> Option<[i32; 4]> { Tray::rect(self) }
    fn highlight(&self, on: bool) { self.set_highlighted(on) }
}
