// Without this Windows opens a console next to the window. Test builds keep it, for their output.
#![cfg_attr(all(windows, not(feature = "dev")), windows_subsystem = "windows")]

fn main() {
    acomusic::start();
}
