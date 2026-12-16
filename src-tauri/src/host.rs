use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock};

use sniptranslate_core::settings::{self, AppSettings};
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

use crate::platform::{self, SnipWatcher};
use crate::{pin, ui_text};

const SETTINGS_WINDOW: &str = "settings";

/// The application state shared by pins and the settings window.
pub struct Host {
    pub directory: PathBuf,
    resident: bool,
    settings: RwLock<Arc<AppSettings>>,
    snip_watchers: Mutex<HashMap<&'static str, SnipWatcher>>,
}

impl Host {
    /// Loads the settings from `SNIPTRANSLATE_HOME`, or from the platform's application data directory.
    pub fn new(app: &AppHandle, resident: bool) -> tauri::Result<Host> {
        let directory = match std::env::var_os("SNIPTRANSLATE_HOME") {
            Some(home) => PathBuf::from(home),
            None => app.path().config_dir()?.join(ui_text::APP_NAME),
        };
        let settings = settings::load(&directory.join("settings.json"), platform::default_fonts());
        Ok(Host {
            directory,
            resident,
            settings: RwLock::new(Arc::new(settings)),
            snip_watchers: Mutex::default(),
        })
    }

    pub fn settings(&self) -> Arc<AppSettings> {
        self.settings
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Saves the settings; pins use them from their next request on.
    pub fn save_settings(&self, app: &AppHandle, settings: AppSettings) -> std::io::Result<()> {
        settings::save(&self.directory.join("settings.json"), &settings)?;
        *self.settings.write().unwrap_or_else(|e| e.into_inner()) = Arc::new(settings);
        self.watch_snips(app);
        Ok(())
    }

    pub fn api_key(&self) -> String {
        platform::load_api_key(&self.directory)
    }

    pub fn save_api_key(&self, key: &str) -> std::io::Result<()> {
        platform::save_api_key(&self.directory, key)
    }

    /// Starts the screenshot sources that are switched on and stops the others. Only the resident instance watches.
    pub fn watch_snips(&self, app: &AppHandle) {
        if !self.resident {
            return;
        }
        let settings = self.settings();
        let mut watchers = self.snip_watchers.lock().unwrap_or_else(|e| e.into_inner());
        for source in platform::SNIP_SOURCES {
            if !settings.is_snip_source_enabled(source.id) {
                watchers.remove(source.id);
            } else if !watchers.contains_key(source.id) {
                let app = app.clone();
                let watcher = platform::watch_snips(source.id, move |event| {
                    let handle = app.clone();
                    let _ = app.run_on_main_thread(move || pin::on_snip(&handle, event));
                });
                if let Some(watcher) = watcher {
                    watchers.insert(source.id, watcher);
                }
            }
        }
    }
}

/// Shows the settings window, opening it if needed.
pub fn open_settings(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(SETTINGS_WINDOW) {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
        return;
    }
    let _ = WebviewWindowBuilder::new(app, SETTINGS_WINDOW, WebviewUrl::App("index.html".into()))
        .title(ui_text::SETTINGS_TITLE)
        .inner_size(760.0, 620.0)
        .min_inner_size(560.0, 440.0)
        .center()
        .build();
}
