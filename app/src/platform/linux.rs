//! Linux. Its player is GStreamer, and many systems come without the part of it that knows YouTube's files (AAC). Ours
//! needs nothing but a sound server.

use super::{Habits, Platform};

pub struct Linux;

impl Platform for Linux {
    fn habits(&self) -> Habits { Habits { reads_youtube: false, ..Habits::default() } }
}
