mod pin;

pub use pin::*;

use std::path::Path;
use std::process::Command;

use security_framework::passwords::{
    delete_generic_password, get_generic_password, set_generic_password,
};
use sniptranslate_core::geometry::Rect;
use sniptranslate_core::pixels::Pixels;
use sniptranslate_core::settings::FontSettings;

use super::{SnipEvent, SnipSource};

/// Screenshot sources besides the command line; none yet on macOS.
pub const SNIP_SOURCES: &[SnipSource] = &[];

pub struct SnipWatcher;

pub fn watch_snips(_id: &str, _report: impl Fn(SnipEvent) + Send + 'static) -> Option<SnipWatcher> {
    None
}

const SERVICE: &str = "SnipTranslate";
const ACCOUNT: &str = "claude-api-key";

pub fn default_fonts() -> FontSettings {
    let chain = |fonts: &[&str]| fonts.iter().map(|f| f.to_string()).collect();
    FontSettings {
        native: chain(&["PingFang SC"]),
        first: chain(&["Helvetica Neue"]),
        second: chain(&["Hiragino Sans"]),
        other: chain(&["Helvetica Neue", "PingFang SC"]),
    }
}

/// Captures the rectangle with the system screencapture tool; the rectangle is in points and the image comes back at
/// the display's pixel density.
pub fn capture(rect: Rect) -> Result<Pixels, String> {
    let file = std::env::temp_dir().join(format!("sniptranslate-{}.png", std::process::id()));
    let region = format!("-R{},{},{},{}", rect.x, rect.y, rect.width, rect.height);
    let _ = Command::new("/usr/sbin/screencapture")
        .args(["-x", "-t", "png", &region])
        .arg(&file)
        .status();
    let image = std::fs::read(&file).map_err(|e| e.to_string());
    let _ = std::fs::remove_file(&file);
    Pixels::decode(&image?).map_err(|e| e.to_string())
}

/// The API key stored in the login keychain, empty when there is none.
pub fn load_api_key(_directory: &Path) -> String {
    get_generic_password(SERVICE, ACCOUNT)
        .ok()
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .unwrap_or_default()
}

/// Stores the API key in the login keychain; an empty key deletes it.
pub fn save_api_key(_directory: &Path, key: &str) -> std::io::Result<()> {
    let result = if key.is_empty() {
        delete_generic_password(SERVICE, ACCOUNT)
    } else {
        set_generic_password(SERVICE, ACCOUNT, key.as_bytes())
    };
    result.map_err(std::io::Error::other)
}
