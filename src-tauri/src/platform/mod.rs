#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "macos")]
pub use macos::*;
#[cfg(windows)]
pub use windows::*;

use serde::Serialize;
use sniptranslate_core::geometry::Rect;
use sniptranslate_core::pixels::Pixels;

/// What a snipping tool reports about a screenshot to translate.
pub enum SnipEvent {
    /// The tool took a screenshot of the rectangle and is saving it.
    Taken(Rect),
    /// The picture of the rectangle is complete.
    Saved(Rect, Pixels),
}

/// A screenshot trigger besides the command line, with its own switch in the settings. The command is what to enter
/// in the snipping tool so that it reports snips.
#[derive(Serialize)]
pub struct SnipSource {
    pub id: &'static str,
    pub name: &'static str,
    pub command: &'static str,
}
