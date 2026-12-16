mod claude;
mod commands;
mod host;
mod overlay;
mod pin;
mod platform;
mod render;
mod session;
#[cfg(all(test, windows))]
mod snapshots;
mod text;
mod tray;
mod ui_text;

use tauri::{Manager, RunEvent};
use tauri_plugin_autostart::MacosLauncher;

pub fn run() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let request = match pin::PinRequest::parse(&args) {
        Ok(request) => request,
        Err(error) => {
            eprintln!("{error}\n{}", ui_text::USAGE);
            std::process::exit(2);
        }
    };
    // Without a pin to show, the process stays resident; one resident instance runs per user.
    let resident = request.is_none();
    let mut builder = tauri::Builder::default();
    if resident {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, _, _| {
            host::open_settings(app)
        }));
    }
    let app = builder
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            None,
        ))
        .plugin(tauri_plugin_clipboard_manager::init())
        .invoke_handler(tauri::generate_handler![
            commands::load_settings,
            commands::save_settings,
            commands::default_system_prompt,
            commands::load_api_key,
            commands::save_api_key,
            commands::installed_fonts,
            commands::language_catalog,
            commands::snip_sources,
        ])
        .on_menu_event(pin::on_menu_event)
        .setup(move |app| {
            let handle = app.handle();
            app.manage(host::Host::new(handle, resident)?);
            // Loading the installed fonts and creating the GPU device take a moment; the first pin should not wait
            // for either.
            std::thread::spawn(|| drop(text::fonts()));
            let app_handle = handle.clone();
            std::thread::spawn(move || {
                render::warm_up();
                if resident {
                    let app = app_handle.clone();
                    let _ = app_handle.run_on_main_thread(move || pin::prepare(&app));
                }
            });
            match request {
                Some(request) => pin::open(handle, request)?,
                None => {
                    tray::create(handle)?;
                    app.state::<host::Host>().watch_snips(handle);
                }
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building the application");
    app.run(move |_, event| {
        if let RunEvent::ExitRequested {
            code: None, api, ..
        } = event
            && resident
        {
            api.prevent_exit();
        }
    });
}
