mod emit_message_utils;
mod file_utils;
mod launcher_settings;
mod profile_layout;
mod repair_utils;
mod tasks;
mod tauri_commands;
mod update_utils;

use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.show();
                let _ = window.set_focus();
            }
        }))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_window_state::Builder::default().build())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .invoke_handler(tauri::generate_handler![
            tauri_commands::fetch_launcher_json_data,
            tauri_commands::get_launcher_update_meta,
            tauri_commands::get_maximum_ram,
            tauri_commands::get_pre_launch_command,
            tauri_commands::get_jvm_arguments,
            tauri_commands::get_ram_value,
            tauri_commands::get_selected_version,
            tauri_commands::get_versions,
            tauri_commands::get_best_performance_versions,
            tauri_commands::get_upcoming_versions,
            tauri_commands::get_outdated_versions,
            tauri_commands::get_window_width,
            tauri_commands::get_window_height,
            tauri_commands::get_prefer_discrete_gpu,
            tauri_commands::get_server_notice,
            tauri_commands::update_settings,
            tauri_commands::save_launcher_settings,
            tauri_commands::update_resolution,
            tauri_commands::reset_resolution,
            tauri_commands::run_game,
            tauri_commands::repair_game,
            tauri_commands::disable_user_mods_and_repair,
            tauri_commands::open_mods_folder,
            tauri_commands::open_selected_version_mods_folder,
            tauri_commands::copy_logs,
            tauri_commands::get_mods_list,
            tauri_commands::set_mod_enabled,
            tauri_commands::set_mods_enabled,
            tauri_commands::remove_mod,
            tauri_commands::fetch_modrinth,
            tauri_commands::install_mod_files,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Ogulniega Minecraft");
}
