#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use tauri::Manager;

mod desktop;
#[cfg(target_os = "macos")]
mod dock_menu;
#[cfg(any(windows, target_os = "macos"))]
mod pet_input;
#[cfg(windows)]
mod webview_suspension;

fn main() {
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            let existing = app.clone();
            let _ = app.run_on_main_thread(move || desktop::focus_existing(&existing));
        }))
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            None,
        ));
    #[cfg(windows)]
    let builder = builder.device_event_filter(tauri::DeviceEventFilter::Always);

    builder
        .setup(desktop::setup)
        .invoke_handler(tauri::generate_handler![
            desktop::get_pet_settings,
            desktop::set_pet_preference,
            desktop::retry_pet_settings_save,
            desktop::open_pet_settings,
            desktop::open_pet_menu,
            desktop::preload_pet_menu,
            #[cfg(any(windows, target_os = "macos"))]
            desktop::pet_menu_paused,
            #[cfg(any(windows, target_os = "macos"))]
            desktop::close_pet_menu,
            #[cfg(target_os = "macos")]
            desktop::set_macos_input,
        ])
        .on_window_event(|window, event| {
            #[cfg(any(windows, target_os = "macos"))]
            if window.label() == "pet-menu" {
                desktop::on_pet_menu_window_event(window, event);
            }
            if window.label() == "main" {
                match event {
                    tauri::WindowEvent::Moved(position) => {
                        desktop::remember_position(window.app_handle(), *position);
                    }
                    tauri::WindowEvent::CloseRequested { .. } => window.app_handle().exit(0),
                    _ => {}
                }
            }
            #[cfg(any(windows, target_os = "macos"))]
            if window.label() == "settings" {
                match event {
                    tauri::WindowEvent::Focused(focused) => {
                        desktop::set_settings_focus(window.app_handle(), *focused);
                    }
                    tauri::WindowEvent::Destroyed => {
                        desktop::set_settings_focus(window.app_handle(), false);
                    }
                    _ => {}
                }
            }
        })
        .build(tauri::generate_context!())
        .expect("failed to build YIERBUBU")
        .run(|app, event| {
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen {
                has_visible_windows,
                ..
            } = &event
            {
                if !has_visible_windows || desktop::pet_needs_recovery(app) {
                    desktop::focus_existing(app);
                }
            }
            if matches!(event, tauri::RunEvent::Exit) {
                #[cfg(windows)]
                if let Some(input) = app.try_state::<pet_input::PetInput>() {
                    if let Err(error) = input.stop() {
                        eprintln!("failed to stop Windows background input: {error}");
                    }
                }
                #[cfg(target_os = "macos")]
                pet_input::macos::stop();
                desktop::flush_settings(app);
            }
        });
}
