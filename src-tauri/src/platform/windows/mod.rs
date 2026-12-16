mod capture;
mod pin;
mod secret;
pub mod snipaste;

pub use capture::capture;
pub use notify::RecommendedWatcher as SnipWatcher;
pub use pin::*;
pub use secret::{load_api_key, save_api_key};

use sniptranslate_core::settings::FontSettings;

use super::{SnipEvent, SnipSource};

pub const SNIP_SOURCES: &[SnipSource] = &[SnipSource {
    id: snipaste::ID,
    name: "Snipaste",
    command: snipaste::COMMAND,
}];

/// Starts reporting the snips of a source until the watcher is dropped.
pub fn watch_snips(id: &str, report: impl Fn(SnipEvent) + Send + 'static) -> Option<SnipWatcher> {
    match id {
        snipaste::ID => snipaste::watch(report).ok(),
        _ => None,
    }
}

pub fn default_fonts() -> FontSettings {
    let chain = |fonts: &[&str]| fonts.iter().map(|f| f.to_string()).collect();
    FontSettings {
        native: chain(&["Microsoft YaHei"]),
        first: chain(&["Segoe UI"]),
        second: chain(&["Yu Gothic UI"]),
        other: chain(&["Segoe UI", "Microsoft YaHei"]),
    }
}
