use std::fs;
use std::path::Path;

use tauri::AppHandle;

use crate::emit_message_utils;
use crate::profile_layout;

const TEMP_CACHE_ENTRIES: &[&str] = &[
    ".fabric",
    ".mixin.out",
    ".optifine",
    ".cache",
    ".replay_cache",
    ".bobby",
    ".voxy",
    "logs",
    "crash-reports",
    "downloads",
    "debug",
    "server-resource-packs",
    "Distant_Horizons_server_data",
];

fn remove_path_if_exists(path: &Path) -> Result<(), String> {
    if !path.exists() {
        return Ok(());
    }
    if path.is_dir() {
        fs::remove_dir_all(path).map_err(|e| format!("{}: {e}", path.display()))
    } else {
        fs::remove_file(path).map_err(|e| format!("{}: {e}", path.display()))
    }
}

#[derive(Debug, Clone)]
pub struct RepairOptions {
    pub selected_version: String,
    pub reinstall_java: bool,
    pub reinstall_minecraft: bool,
    pub reinstall_mods: bool,
    pub reset_settings: bool,
    pub remove_temporary_files: bool,
    pub disable_resource_packs: bool,
}

pub async fn repair_game(app: &AppHandle, opts: RepairOptions) -> Result<(), String> {
    emit_message_utils::emit_loading_text(app, "repairingGame", "pleaseWait", false, false);
    emit_message_utils::emit_progress(app, 5);

    let Some(client_dir) = profile_layout::client_dir() else {
        emit_message_utils::emit_loading_text(
            app,
            "repairGameFailed",
            "appDataPathNotFound",
            false,
            false,
        );
        emit_message_utils::emit_repair_failed(app);
        return Err("appDataPathNotFound".to_string());
    };
    let Some(profile_dir) = profile_layout::legacy_profile_dir() else {
        emit_message_utils::emit_loading_text(
            app,
            "repairGameFailed",
            "appDataPathNotFound",
            false,
            false,
        );
        emit_message_utils::emit_repair_failed(app);
        return Err("appDataPathNotFound".to_string());
    };

    // 1. Reinstall Java
    if opts.reinstall_java {
        let jvm_dir = client_dir.join("jvm");
        let java_dir = profile_layout::ogulniega_root().map(|r| r.join("java"));
        if let Err(e) = remove_path_if_exists(&jvm_dir) {
            emit_message_utils::emit_loading_text(
                app,
                "repairGameFailed",
                "javaFilesInUse",
                false,
                false,
            );
            emit_message_utils::emit_repair_failed(app);
            return Err(e);
        }
        if let Some(jdir) = java_dir {
            let _ = remove_path_if_exists(&jdir);
        }
    }
    emit_message_utils::emit_progress(app, 20);

    // 2. Reinstall Minecraft
    if opts.reinstall_minecraft {
        for sub in ["versions", "libraries", "assets", "bin"] {
            let p = client_dir.join(sub);
            if let Err(e) = remove_path_if_exists(&p) {
                eprintln!("[repair] Could not remove Minecraft files: {e}");
                emit_message_utils::emit_loading_text(
                    app,
                    "repairGameFailed",
                    "minecraftFilesInUse",
                    false,
                    false,
                );
                emit_message_utils::emit_repair_failed(app);
                return Err(e);
            }
        }
    }
    emit_message_utils::emit_progress(app, 40);

    // 3. Reinstall Built-in Mods
    if opts.reinstall_mods {
        if let Some(preinstalled) =
            profile_layout::version_preinstalled_mods_dir(&opts.selected_version)
        {
            if let Err(e) = remove_path_if_exists(&preinstalled) {
                emit_message_utils::emit_loading_text(
                    app,
                    "repairGameFailed",
                    "modsInUse",
                    false,
                    false,
                );
                emit_message_utils::emit_repair_failed(app);
                return Err(e);
            }
        }
        if let Some(cache_file) = profile_layout::version_cache_path(&opts.selected_version) {
            let _ = remove_path_if_exists(&cache_file);
        }
    }
    emit_message_utils::emit_progress(app, 55);

    // 4. Reset Settings (preserve config/ViaFabricPlus)
    if opts.reset_settings {
        for fname in ["options.txt", "optionsof.txt", "customfov.txt"] {
            if let Err(e) = remove_path_if_exists(&profile_dir.join(fname)) {
                emit_message_utils::emit_loading_text(
                    app,
                    "repairGameFailed",
                    "settingsInUse",
                    false,
                    false,
                );
                emit_message_utils::emit_repair_failed(app);
                return Err(e);
            }
        }
        let config_dir = profile_dir.join("config");
        if config_dir.exists() {
            if let Ok(entries) = fs::read_dir(&config_dir) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.file_name().and_then(|n| n.to_str()) == Some("ViaFabricPlus") {
                        continue;
                    }
                    if let Err(e) = remove_path_if_exists(&path) {
                        emit_message_utils::emit_loading_text(
                            app,
                            "repairGameFailed",
                            "settingsInUse",
                            false,
                            false,
                        );
                        emit_message_utils::emit_repair_failed(app);
                        return Err(e);
                    }
                }
            }
        }
    }
    emit_message_utils::emit_progress(app, 70);

    // 5. Remove Temporary Files
    if opts.remove_temporary_files {
        for entry in TEMP_CACHE_ENTRIES {
            if let Err(e) = remove_path_if_exists(&profile_dir.join(entry)) {
                emit_message_utils::emit_loading_text(
                    app,
                    "repairGameFailed",
                    "profileCacheFoldersInUse",
                    false,
                    false,
                );
                emit_message_utils::emit_repair_failed(app);
                return Err(e);
            }
        }
        if let Some(root) = profile_layout::ogulniega_root() {
            for tmp in [
                "java_temp",
                "minecraft_temp",
                "ffmpeg_temp",
                "settings_temp",
                "mod_temp",
            ] {
                let _ = remove_path_if_exists(&root.join(tmp));
            }
        }
    }
    emit_message_utils::emit_progress(app, 85);

    // 6. Disable Resource Packs
    if opts.disable_resource_packs {
        let options_txt = profile_dir.join("options.txt");
        if options_txt.exists() {
            match fs::read_to_string(&options_txt) {
                Ok(content) => {
                    let updated: String = content
                        .lines()
                        .map(|line| {
                            if line.starts_with("resourcePacks:") {
                                "resourcePacks:[]"
                            } else {
                                line
                            }
                        })
                        .collect::<Vec<_>>()
                        .join("\n")
                        + "\n";
                    if let Err(e) = fs::write(&options_txt, updated) {
                        emit_message_utils::emit_loading_text(
                            app,
                            "repairGameFailed",
                            "optionsTxtRepairFailed",
                            false,
                            false,
                        );
                        emit_message_utils::emit_repair_failed(app);
                        return Err(e.to_string());
                    }
                }
                Err(e) => {
                    emit_message_utils::emit_loading_text(
                        app,
                        "repairGameFailed",
                        "optionsTxtRepairFailed",
                        false,
                        false,
                    );
                    emit_message_utils::emit_repair_failed(app);
                    return Err(e.to_string());
                }
            }
        }
    }

    emit_message_utils::emit_progress(app, 100);
    Ok(())
}

pub async fn disable_user_mods_and_repair(
    app: &AppHandle,
    selected_version: &str,
) -> Result<(), String> {
    if let Some(user_mods_dir) = profile_layout::version_user_mods_dir(selected_version) {
        disable_jars_recursive(&user_mods_dir, &user_mods_dir);
    }

    repair_game(
        app,
        RepairOptions {
            selected_version: selected_version.to_string(),
            reinstall_java: false,
            reinstall_minecraft: false,
            reinstall_mods: true,
            reset_settings: false,
            remove_temporary_files: true,
            disable_resource_packs: false,
        },
    )
    .await
}

fn disable_jars_recursive(base: &Path, dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if path.is_dir() {
            if dir == base && name == "preinstalled" {
                continue;
            }
            disable_jars_recursive(base, &path);
        } else if path.is_file() && name.ends_with(".jar") {
            let disabled = path.with_file_name(format!("{name}.disabled"));
            let _ = fs::rename(&path, &disabled);
        }
    }
}
