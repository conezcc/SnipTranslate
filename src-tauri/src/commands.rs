use sniptranslate_core::settings::{AppSettings, LanguageInfo};
use sniptranslate_core::{prompts, settings};
use tauri::{AppHandle, State};

use crate::host::Host;
use crate::platform::{self, SnipSource};
use crate::text;

#[tauri::command]
pub fn load_settings(host: State<Host>) -> AppSettings {
    (*host.settings()).clone()
}

#[tauri::command]
pub fn save_settings(
    app: AppHandle,
    host: State<Host>,
    settings: AppSettings,
) -> Result<(), String> {
    host.save_settings(&app, settings)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn default_system_prompt() -> String {
    prompts::default_system_prompt().to_string()
}

#[tauri::command]
pub fn load_api_key(host: State<Host>) -> String {
    host.api_key()
}

#[tauri::command]
pub fn save_api_key(host: State<Host>, key: String) -> Result<(), String> {
    host.save_api_key(&key).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn installed_fonts() -> Vec<String> {
    tauri::async_runtime::spawn_blocking(text::installed_families)
        .await
        .unwrap_or_default()
}

#[tauri::command]
pub fn language_catalog() -> &'static [LanguageInfo] {
    settings::language_catalog()
}

#[tauri::command]
pub fn snip_sources() -> &'static [SnipSource] {
    platform::SNIP_SOURCES
}
