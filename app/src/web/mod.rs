//! What the browser does differently. The Blood core runs on the server (`web/serve.py`), because YouTube answers
//! no other website, and a browser has neither threads nor files.

pub mod player;
pub mod saver;
pub mod words;

use js_sys::{Promise, futures::{JsFuture, spawn_local}};
use wasm_bindgen::prelude::wasm_bindgen;

#[wasm_bindgen(inline_js = r#"
export function name_page(name) { document.title = name }
export function ask_now(body) {
    try {
        const x = new XMLHttpRequest();
        x.open("POST", "/call", false);
        x.send(body);
        return x.status === 200 ? x.responseText : "";
    } catch { return ""; }
}
export async function ask_later(body) {
    try {
        const r = await fetch("/call", { method: "POST", body });
        return r.ok ? await r.text() : "";
    } catch { return ""; }
}
export function sleep(ms) { return new Promise(done => setTimeout(done, ms)); }
export function origin() { return location.origin; }
"#)]
extern "C" {
    fn ask_now(body: &str) -> String;
    fn ask_later(body: &str) -> Promise;
    fn sleep(ms: u32) -> Promise;
    fn origin() -> String;
    fn name_page(name: &str);
}

const GONE: &str = r#"{"err":"can't reach the server"}"#;

fn or_gone(reply: String) -> String { if reply.is_empty() { GONE.into() } else { reply } }

/// The core's answer, while the page stands still. For changes to the library, which take no time over there.
pub fn call(request: &str) -> String { or_gone(ask_now(request)) }

/// The core's answer once it is here, for everything that uses the network.
pub async fn fetch(request: String) -> String {
    or_gone(JsFuture::from(ask_later(&request)).await.ok().and_then(|r| r.as_string()).unwrap_or_default())
}

pub async fn wait(ms: u32) { let _ = JsFuture::from(sleep(ms)).await; }

pub fn spawn(work: impl Future<Output = ()> + 'static) { spawn_local(work) }

/// Where the server has the sound of a song.
pub fn song(id: &str) -> String { format!("{}/song/{id}", origin()) }

#[wasm_bindgen(start)]
pub fn main() {
    name_page("acomusic");
    crate::start()
}
