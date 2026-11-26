use serde::Serialize;
use tauri::{AppHandle, Emitter};

use crate::launcher_settings::NoticeMessage;

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct LoadingTextPayload<'a> {
    title: &'a str,
    subtitle: &'a str,
    show_open_mods_folder_button: bool,
    show_repair_button: bool,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct LoadingTextWithParamsPayload<'a> {
    title: &'a str,
    subtitle: &'a str,
    params: Vec<String>,
    show_open_mods_folder_button: bool,
    show_repair_button: bool,
}

#[derive(Serialize, Clone)]
struct ProgressPayload {
    progress: u8,
}

#[derive(Serialize, Clone)]
struct SettingsUpdatePayload {
    success: bool,
    latest_launcher_version: Option<String>,
    minimum_launcher_version: Option<String>,
    notice: Option<NoticeMessage>,
}

pub fn emit_loading_text(
    app: &AppHandle,
    title: &str,
    subtitle: &str,
    show_open_mods_folder_button: bool,
    show_repair_button: bool,
) {
    let _ = app.emit(
        "set-loading-text",
        LoadingTextPayload {
            title,
            subtitle,
            show_open_mods_folder_button,
            show_repair_button,
        },
    );
}

pub fn emit_loading_text_with_params(
    app: &AppHandle,
    title: &str,
    subtitle: &str,
    params: Vec<String>,
    show_open_mods_folder_button: bool,
    show_repair_button: bool,
) {
    let _ = app.emit(
        "set-loading-text-with-params",
        LoadingTextWithParamsPayload {
            title,
            subtitle,
            params,
            show_open_mods_folder_button,
            show_repair_button,
        },
    );
}

pub fn emit_progress(app: &AppHandle, progress: u8) {
    let clamped = progress.min(100);
    let _ = app.emit("set-progress-bar", ProgressPayload { progress: clamped });
}

pub fn emit_start_timer(app: &AppHandle) {
    let _ = app.emit("start-timer", ());
}

pub fn emit_stop_timer(app: &AppHandle) {
    let _ = app.emit("stop-timer", ());
}

pub fn emit_startup_failed(app: &AppHandle) {
    let _ = app.emit("startup-failed", ());
}

pub fn emit_repair_failed(app: &AppHandle) {
    let _ = app.emit("repair-failed", ());
}

pub fn emit_settings_update(
    app: &AppHandle,
    success: bool,
    latest_launcher_version: Option<String>,
    minimum_launcher_version: Option<String>,
    notice: Option<NoticeMessage>,
) {
    let _ = app.emit(
        "settings-update",
        SettingsUpdatePayload {
            success,
            latest_launcher_version,
            minimum_launcher_version,
            notice,
        },
    );
}
