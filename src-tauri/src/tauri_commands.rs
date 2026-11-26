use std::fs;
use std::process::Command;

use serde::Serialize;
use tauri::AppHandle;

use crate::file_utils::{self, ModListItem, ModToggleEntry, ModToggleResult};
use crate::launcher_settings::{
    self, get_system_maximum_ram_mb, NoticeMessage, VersionFrontendDto, LAUNCHER_SETTINGS,
};
use crate::profile_layout;
use crate::repair_utils::{self, RepairOptions};
use crate::tasks::{copy_logs_task, fetch_launcher_json_task, install_and_run_game_task};
use crate::update_utils::{self, ModInstallFile};

#[derive(Serialize)]
pub struct LauncherUpdateMeta {
    pub latest_launcher_version: Option<String>,
    pub minimum_launcher_version: Option<String>,
}

#[tauri::command]
pub async fn fetch_launcher_json_data(app: AppHandle) {
    fetch_launcher_json_task::fetch_launcher_json_data(app).await;
}

#[tauri::command]
pub fn get_launcher_update_meta() -> LauncherUpdateMeta {
    match LAUNCHER_SETTINGS.lock() {
        Ok(s) => LauncherUpdateMeta {
            latest_launcher_version: s.latest_launcher_version.clone(),
            minimum_launcher_version: s.minimum_launcher_version.clone(),
        },
        Err(_) => LauncherUpdateMeta {
            latest_launcher_version: None,
            minimum_launcher_version: None,
        },
    }
}

#[tauri::command]
pub fn get_maximum_ram() -> u64 {
    get_system_maximum_ram_mb()
}

#[tauri::command]
pub fn get_pre_launch_command() -> String {
    LAUNCHER_SETTINGS
        .lock()
        .map(|s| s.pre_launch_command.clone())
        .unwrap_or_default()
}

#[tauri::command]
pub fn get_jvm_arguments() -> String {
    LAUNCHER_SETTINGS
        .lock()
        .map(|s| s.jvm_arguments.clone())
        .unwrap_or_default()
}

#[tauri::command]
pub fn get_ram_value() -> u64 {
    LAUNCHER_SETTINGS
        .lock()
        .map(|s| s.allocated_memory)
        .unwrap_or_else(|_| launcher_settings::default_allocated_memory())
}

#[tauri::command]
pub fn get_selected_version() -> String {
    LAUNCHER_SETTINGS
        .lock()
        .map(|s| s.selected_version.clone())
        .unwrap_or_default()
}

#[tauri::command]
pub fn get_versions() -> Vec<VersionFrontendDto> {
    LAUNCHER_SETTINGS
        .lock()
        .map(|s| s.versions.iter().map(VersionFrontendDto::from).collect())
        .unwrap_or_default()
}

#[tauri::command]
pub fn get_best_performance_versions() -> Vec<String> {
    LAUNCHER_SETTINGS
        .lock()
        .map(|s| s.best_performance_version.clone())
        .unwrap_or_default()
}

#[tauri::command]
pub fn get_upcoming_versions() -> Vec<String> {
    LAUNCHER_SETTINGS
        .lock()
        .map(|s| s.upcoming_version.clone())
        .unwrap_or_default()
}

#[tauri::command]
pub fn get_outdated_versions() -> Vec<String> {
    LAUNCHER_SETTINGS
        .lock()
        .map(|s| s.outdated_version.clone())
        .unwrap_or_default()
}

#[tauri::command]
pub fn get_window_width() -> u32 {
    LAUNCHER_SETTINGS
        .lock()
        .map(|s| s.window_width)
        .unwrap_or(0)
}

#[tauri::command]
pub fn get_window_height() -> u32 {
    LAUNCHER_SETTINGS
        .lock()
        .map(|s| s.window_height)
        .unwrap_or(0)
}

#[tauri::command]
pub fn get_prefer_discrete_gpu() -> bool {
    LAUNCHER_SETTINGS
        .lock()
        .map(|s| s.prefer_discrete_gpu)
        .unwrap_or(true)
}

#[tauri::command]
pub fn get_server_notice() -> Option<NoticeMessage> {
    LAUNCHER_SETTINGS
        .lock()
        .ok()
        .and_then(|s| s.server_notice.clone())
}

#[tauri::command]
pub fn update_settings(
    allocated_memory: u64,
    selected_version: String,
    pre_launch_command: String,
    jvm_arguments: String,
    prefer_discrete_gpu: bool,
) -> Result<(), String> {
    let max_ram = get_system_maximum_ram_mb();
    {
        let mut guard = LAUNCHER_SETTINGS
            .lock()
            .map_err(|_| "Could not lock LAUNCHER_SETTINGS".to_string())?;
        guard.allocated_memory = allocated_memory.clamp(512, max_ram);
        guard.selected_version = selected_version;
        guard.pre_launch_command = pre_launch_command;
        guard.jvm_arguments = jvm_arguments;
        guard.prefer_discrete_gpu = prefer_discrete_gpu;
        launcher_settings::save_settings_to_disk(&guard)?;
    }
    Ok(())
}

#[tauri::command]
pub fn save_launcher_settings() -> Result<(), String> {
    launcher_settings::save_current_settings()
}

#[tauri::command]
pub fn update_resolution(window_width: u32, window_height: u32) -> Result<(), String> {
    let mut guard = LAUNCHER_SETTINGS
        .lock()
        .map_err(|_| "Could not lock LAUNCHER_SETTINGS".to_string())?;
    guard.window_width = window_width;
    guard.window_height = window_height;
    launcher_settings::save_settings_to_disk(&guard)
}

#[tauri::command]
pub fn reset_resolution() -> Result<(), String> {
    update_resolution(0, 0)
}

#[tauri::command]
pub async fn run_game(app: AppHandle, selected_version: String) -> Result<(), String> {
    install_and_run_game_task::run_game(app, selected_version).await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn repair_game(
    app: AppHandle,
    selected_version: String,
    reinstall_java: bool,
    reinstall_minecraft: bool,
    reinstall_mods: bool,
    reset_settings: bool,
    remove_temporary_files: bool,
    disable_resource_packs: bool,
) -> Result<(), String> {
    repair_utils::repair_game(
        &app,
        RepairOptions {
            selected_version,
            reinstall_java,
            reinstall_minecraft,
            reinstall_mods,
            reset_settings,
            remove_temporary_files,
            disable_resource_packs,
        },
    )
    .await
}

#[tauri::command]
pub async fn disable_user_mods_and_repair(
    app: AppHandle,
    selected_version: String,
) -> Result<(), String> {
    repair_utils::disable_user_mods_and_repair(&app, &selected_version).await
}

fn reveal_folder_in_finder(path: &std::path::Path) -> Result<(), String> {
    fs::create_dir_all(path).map_err(|e| format!("Could not create directory: {e}"))?;
    Command::new("open")
        .arg(path)
        .spawn()
        .map_err(|e| format!("Could not open Finder: {e}"))?;
    Ok(())
}

#[tauri::command]
pub fn open_mods_folder() -> Result<(), String> {
    let dir = profile_layout::mods_root_dir()
        .ok_or_else(|| "Nie znaleziono folderu profilu".to_string())?;
    reveal_folder_in_finder(&dir)
}

#[tauri::command]
pub fn open_selected_version_mods_folder() -> Result<(), String> {
    let selected = get_selected_version();
    if selected.is_empty() {
        return open_mods_folder();
    }
    let dir = profile_layout::version_user_mods_dir(&selected)
        .ok_or_else(|| "Nie znaleziono folderu profilu".to_string())?;
    reveal_folder_in_finder(&dir)
}

#[tauri::command]
pub fn copy_logs() -> Result<(), String> {
    copy_logs_task::copy_logs_to_clipboard()
}

#[tauri::command]
pub fn get_mods_list(
    selected_version: String,
) -> Result<Option<(Vec<ModListItem>, Vec<ModListItem>)>, String> {
    file_utils::get_mods_list(&selected_version)
}

#[tauri::command]
pub fn set_mod_enabled(
    selected_version: String,
    filename: String,
    enabled: bool,
    is_builtin: bool,
) -> Result<ModToggleResult, String> {
    file_utils::set_mod_enabled(&selected_version, &filename, enabled, is_builtin)
}

#[tauri::command]
pub fn set_mods_enabled(
    selected_version: String,
    mods: Vec<ModToggleEntry>,
    is_builtin: bool,
) -> Result<Vec<ModToggleResult>, String> {
    file_utils::set_mods_enabled(&selected_version, mods, is_builtin)
}

#[tauri::command]
pub fn remove_mod(
    selected_version: String,
    filename: String,
    is_builtin: bool,
) -> Result<(), String> {
    file_utils::remove_mod(&selected_version, &filename, is_builtin)
}

#[tauri::command]
pub async fn fetch_modrinth(path: String, query: Option<String>) -> Result<(u16, String), String> {
    if !path.starts_with("/v2/") {
        return Err("Invalid Modrinth API path".to_string());
    }
    let mut url = format!("https://api.modrinth.com{path}");
    if let Some(q) = query {
        if !q.is_empty() {
            url.push('?');
            url.push_str(&q);
        }
    }

    let client = fetch_launcher_json_task::build_http_client(20)?;
    let resp = client
        .get(&url)
        .send()
        .await
        .map_err(|e| format!("Nie udało się połączyć z serwerem w wyznaczonym czasie: {e}"))?;

    let status = resp.status().as_u16();
    let body = resp.text().await.unwrap_or_default();
    Ok((status, body))
}

#[tauri::command]
pub async fn install_mod_files(
    app: AppHandle,
    selected_version: String,
    files: Vec<ModInstallFile>,
) -> Result<(), String> {
    update_utils::install_mod_files(&app, &selected_version, files).await
}
