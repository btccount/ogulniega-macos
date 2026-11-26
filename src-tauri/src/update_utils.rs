use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use futures_util::stream::{self, StreamExt};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha512};
use tauri::AppHandle;
use zip::ZipArchive;

use crate::emit_message_utils;
use crate::file_utils::{
    self, sha512_file, strip_disabled_suffix, validate_relative_mod_filename, VersionCacheFile,
    VersionCacheModEntry,
};
use crate::profile_layout;
use crate::tasks::fetch_launcher_json_task::build_http_client;

const CLIENT_VERSION_BASES: &[&str] = &[
    "https://ogulniega.com/files/client_versions/",
    "https://cdn.jsdelivr.net/gh/xMelonekMaX/ogulniega-distribution@main/client_versions/",
];

const DEFAULT_CONFIG_URLS: &[&str] = &[
    "https://ogulniega.com/files/default_config.zip",
    "https://cdn.jsdelivr.net/gh/xMelonekMaX/ogulniega-distribution@main/default_config.zip",
];

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ClientModEntry {
    pub id: String,
    pub sha512: String,
    pub name: String,
    pub url: String,
    #[serde(default)]
    pub fallback_url: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
pub struct ClientVersionManifest {
    #[serde(default)]
    pub java_url: Option<String>,
    #[serde(default)]
    pub java_linux_url: Option<String>,
    #[serde(default)]
    pub loader_url: Option<String>,
    #[serde(default)]
    pub mods: Vec<ClientModEntry>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModInstallFile {
    #[allow(dead_code)]
    pub project_id: String,
    #[allow(dead_code)]
    pub project_slug: Option<String>,
    #[allow(dead_code)]
    pub version_id: String,
    #[allow(dead_code)]
    pub name: String,
    #[allow(dead_code)]
    pub version_number: Option<String>,
    pub download_url: String,
    pub filename: String,
    #[allow(dead_code)]
    pub expected_hash_algorithm: String,
    pub expected_hash: String,
    #[allow(dead_code)]
    pub is_dependency: bool,
}

async fn download_to_file_verified(
    client: &reqwest::Client,
    urls: &[&str],
    dest_temp: &Path,
    expected_sha512: Option<&str>,
) -> Result<String, String> {
    if let Some(parent) = dest_temp.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Could not create temp dir: {e}"))?;
    }

    let mut last_err = String::from("No download URL available");
    for url in urls {
        if url.is_empty() {
            continue;
        }
        match client.get(*url).send().await {
            Ok(resp) if resp.status().is_success() => {
                let mut file = File::create(dest_temp)
                    .map_err(|e| format!("Could not create temp file: {e}"))?;
                let mut hasher = Sha512::new();
                let mut stream = resp.bytes_stream();
                let mut stream_err = None;

                while let Some(chunk) = stream.next().await {
                    match chunk {
                        Ok(bytes) => {
                            hasher.update(&bytes);
                            if let Err(e) = file.write_all(&bytes) {
                                stream_err = Some(format!("Write error: {e}"));
                                break;
                            }
                        }
                        Err(e) => {
                            stream_err = Some(format!("Stream error: {e}"));
                            break;
                        }
                    }
                }
                let _ = file.flush();
                drop(file);

                if let Some(e) = stream_err {
                    let _ = fs::remove_file(dest_temp);
                    last_err = e;
                    continue;
                }

                let actual_hash = hex::encode(hasher.finalize());
                if let Some(expected) = expected_sha512 {
                    if !expected.is_empty() && !actual_hash.eq_ignore_ascii_case(expected) {
                        let _ = fs::remove_file(dest_temp);
                        last_err = format!("Pobrany plik nie przeszedł weryfikacji SHA-512 ({url})");
                        continue;
                    }
                }
                return Ok(actual_hash);
            }
            Ok(resp) => {
                last_err = format!("HTTP {} for {url}", resp.status());
            }
            Err(e) => {
                last_err = format!("Network error for {url}: {e}");
            }
        }
    }
    Err(last_err)
}

pub async fn fetch_client_version_manifest(
    version: &str,
) -> Result<ClientVersionManifest, String> {
    let client = build_http_client(20)?;
    let mut last_err = String::from("No manifest URLs");
    for base in CLIENT_VERSION_BASES {
        let url = format!("{base}{version}.json");
        match client.get(&url).send().await {
            Ok(resp) if resp.status().is_success() => {
                return resp
                    .json::<ClientVersionManifest>()
                    .await
                    .map_err(|e| format!("updateInfoParsingFailed: {e}"));
            }
            Ok(resp) => {
                last_err = format!("HTTP {} from {url}", resp.status());
            }
            Err(e) => {
                last_err = format!("Network error from {url}: {e}");
            }
        }
    }
    Err(last_err)
}

pub async fn ensure_default_config(app: &AppHandle, profile_dir: &Path) {
    let options_txt = profile_dir.join("options.txt");
    if options_txt.exists() {
        return;
    }

    emit_message_utils::emit_loading_text(
        app,
        "updatingGame",
        "downloadingDefaultSettings",
        false,
        false,
    );

    let Ok(client) = build_http_client(20) else {
        return;
    };
    let temp_dir = profile_dir.join("settings_temp");
    let zip_path = temp_dir.join("default_config.zip");

    if download_to_file_verified(&client, DEFAULT_CONFIG_URLS, &zip_path, None)
        .await
        .is_err()
    {
        let _ = fs::remove_dir_all(&temp_dir);
        return;
    }

    emit_message_utils::emit_loading_text(
        app,
        "updatingGame",
        "extractingDefaultSettings",
        false,
        false,
    );

    if let Ok(file) = File::open(&zip_path) {
        if let Ok(mut archive) = ZipArchive::new(file) {
            for i in 0..archive.len() {
                let Ok(mut entry) = archive.by_index(i) else {
                    continue;
                };
                let Some(rel_path) = entry.enclosed_name().map(|p| p.to_path_buf()) else {
                    continue;
                };
                let dest = profile_dir.join(&rel_path);
                if entry.is_dir() {
                    let _ = fs::create_dir_all(&dest);
                } else if !dest.exists() {
                    if let Some(parent) = dest.parent() {
                        let _ = fs::create_dir_all(parent);
                    }
                    if let Ok(mut out) = File::create(&dest) {
                        let _ = io::copy(&mut entry, &mut out);
                    }
                }
            }
        }
    }
    let _ = fs::remove_dir_all(&temp_dir);
}

pub async fn sync_preinstalled_mods(
    app: &AppHandle,
    version: &str,
) -> Result<Option<ClientVersionManifest>, String> {
    emit_message_utils::emit_loading_text(
        app,
        "updatingGame",
        "downloadingUpdateInformation",
        false,
        false,
    );
    emit_message_utils::emit_progress(app, 5);

    let preinstalled_dir = profile_layout::version_preinstalled_mods_dir(version)
        .ok_or_else(|| "appDataPathNotFound".to_string())?;
    fs::create_dir_all(&preinstalled_dir).map_err(|_| {
        emit_message_utils::emit_loading_text_with_params(
            app,
            "updateGameFailed",
            "unableToCreateDirectory",
            vec![preinstalled_dir.to_string_lossy().into_owned()],
            false,
            true,
        );
        "unableToCreateDirectory".to_string()
    })?;

    let manifest = match fetch_client_version_manifest(version).await {
        Ok(m) => m,
        Err(err) => {
            // Check offline fallback: if we already have cached preinstalled mods, proceed offline
            if let Ok(Some(cache)) = file_utils::read_version_cache(version) {
                if !cache.mods.is_empty() {
                    eprintln!("[update_mods] version manifest unavailable, offline mode: {err}");
                    return Ok(None);
                }
            }
            emit_message_utils::emit_loading_text(
                app,
                "updateGameFailed",
                "updateInfoFailed",
                false,
                true,
            );
            return Err(err);
        }
    };

    // Preserve disabled state by mod id or base filename from previous version cache
    let existing_cache = file_utils::read_version_cache(version).ok().flatten();
    let mut cached_ids: HashSet<String> = HashSet::new();
    let mut disabled_ids: HashSet<String> = HashSet::new();
    let mut disabled_names: HashSet<String> = HashSet::new();
    if let Some(cache) = existing_cache {
        for entry in cache.mods {
            if !entry.id.is_empty() {
                cached_ids.insert(entry.id.clone());
            }
            if !entry.enabled {
                if !entry.id.is_empty() {
                    disabled_ids.insert(entry.id);
                }
                disabled_names.insert(strip_disabled_suffix(&entry.filename).to_string());
            }
        }
    }

    // Also inspect disk for any manually `.disabled` preinstalled mods
    if let Ok(entries) = fs::read_dir(&preinstalled_dir) {
        for entry in entries.flatten() {
            if let Some(fname) = entry.file_name().to_str() {
                if let Some(base) = fname.strip_suffix(".disabled") {
                    disabled_names.insert(base.to_string());
                }
            }
        }
    }

    emit_message_utils::emit_loading_text(app, "updatingGame", "checkingFileIntegrity", false, false);

    // Determine which mods need downloading
    let mut to_download: Vec<(ClientModEntry, bool)> = Vec::new();
    let mut expected_bases: HashSet<String> = HashSet::new();
    let mut final_cache_entries: Vec<VersionCacheModEntry> = Vec::with_capacity(manifest.mods.len());

    for m in &manifest.mods {
        let base_name = strip_disabled_suffix(&m.name).to_string();
        if validate_relative_mod_filename(&base_name).is_err() {
            continue;
        }
        expected_bases.insert(base_name.clone());

        // On macOS, BorderlessFullscreen (fullscreenfix) forces exclusive SDL3 display capture
        // and overrides Window.updateWindowMouseGrab, causing 40s SDL_SyncWindow hangs and
        // broken mouse input. Disable it by default on first install (users can still toggle it).
        #[cfg(target_os = "macos")]
        let macos_default_disabled = !cached_ids.contains(&m.id)
            && (m.id.eq_ignore_ascii_case("fullscreenfix")
                || base_name.to_ascii_lowercase().starts_with("borderlessfullscreen"));
        #[cfg(not(target_os = "macos"))]
        let macos_default_disabled = false;

        let is_enabled = !macos_default_disabled
            && !disabled_ids.contains(&m.id)
            && !disabled_names.contains(&base_name);
        let target_filename = if is_enabled {
            base_name.clone()
        } else {
            format!("{base_name}.disabled")
        };

        let enabled_path = preinstalled_dir.join(&base_name);
        let disabled_path = preinstalled_dir.join(format!("{base_name}.disabled"));
        let target_path = preinstalled_dir.join(&target_filename);

        let mut verified_existing = false;
        for candidate in [&target_path, &enabled_path, &disabled_path] {
            if candidate.exists() {
                if let Ok(hash) = sha512_file(candidate) {
                    if m.sha512.is_empty() || hash.eq_ignore_ascii_case(&m.sha512) {
                        if candidate != &target_path {
                            let _ = fs::rename(candidate, &target_path);
                        }
                        verified_existing = true;
                        break;
                    }
                }
            }
        }

        if !verified_existing {
            to_download.push((m.clone(), is_enabled));
        }

        final_cache_entries.push(VersionCacheModEntry {
            id: m.id.clone(),
            filename: base_name,
            sha512: m.sha512.clone(),
            name: m.name.clone(),
            enabled: is_enabled,
        });
    }

    // Clean up obsolete preinstalled mods
    if let Ok(entries) = fs::read_dir(&preinstalled_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            if let Some(fname) = path.file_name().and_then(|n| n.to_str()) {
                if fname.ends_with(".jar") || fname.ends_with(".jar.disabled") {
                    let base = strip_disabled_suffix(fname);
                    if !expected_bases.contains(base) {
                        let _ = fs::remove_file(&path);
                    }
                }
            }
        }
    }

    let total = to_download.len();
    if total > 0 {
        let client = build_http_client(60)?;
        let temp_dir = profile_layout::ogulniega_root()
            .ok_or_else(|| "appDataPathNotFound".to_string())?
            .join("mod_temp");
        fs::create_dir_all(&temp_dir).map_err(|e| format!("unableToCreateDirectory: {e}"))?;

        emit_message_utils::emit_loading_text_with_params(
            app,
            "updatingGame",
            "downloadingModsProgress",
            vec!["0".to_string(), total.to_string()],
            false,
            false,
        );

        let completed = Arc::new(AtomicUsize::new(0));
        let results: Vec<Result<(), String>> = stream::iter(to_download.into_iter().enumerate())
            .map(|(idx, (mod_entry, is_enabled))| {
                let client = client.clone();
                let preinstalled_dir = preinstalled_dir.clone();
                let temp_dir = temp_dir.clone();
                let app = app.clone();
                let completed = Arc::clone(&completed);

                async move {
                    let base_name = strip_disabled_suffix(&mod_entry.name);
                    let final_name = if is_enabled {
                        base_name.to_string()
                    } else {
                        format!("{base_name}.disabled")
                    };
                    let temp_path = temp_dir.join(format!("{idx}_{base_name}.part"));
                    let dest_path = preinstalled_dir.join(&final_name);

                    let mut urls: Vec<&str> = vec![mod_entry.url.as_str()];
                    if let Some(ref fb) = mod_entry.fallback_url {
                        urls.push(fb.as_str());
                    }

                    let expected = if mod_entry.sha512.is_empty() {
                        None
                    } else {
                        Some(mod_entry.sha512.as_str())
                    };
                    download_to_file_verified(&client, &urls, &temp_path, expected).await?;

                    // Remove any opposite enabled/disabled copy before moving into place
                    let alt_path = if is_enabled {
                        preinstalled_dir.join(format!("{base_name}.disabled"))
                    } else {
                        preinstalled_dir.join(base_name)
                    };
                    let _ = fs::remove_file(&alt_path);

                    if fs::rename(&temp_path, &dest_path).is_err() {
                        fs::copy(&temp_path, &dest_path)
                            .map_err(|e| format!("fileRenameFailed: {e}"))?;
                        let _ = fs::remove_file(&temp_path);
                    }

                    let done = completed.fetch_add(1, Ordering::SeqCst) + 1;
                    let pct = 10 + ((done * 35) / total).min(35) as u8;
                    emit_message_utils::emit_progress(&app, pct);
                    emit_message_utils::emit_loading_text_with_params(
                        &app,
                        "updatingGame",
                        "downloadingModsProgress",
                        vec![done.to_string(), total.to_string()],
                        false,
                        false,
                    );
                    Ok(())
                }
            })
            .buffer_unordered(6)
            .collect()
            .await;

        let _ = fs::remove_dir_all(&temp_dir);

        for res in results {
            if let Err(e) = res {
                emit_message_utils::emit_loading_text(
                    app,
                    "updateGameFailed",
                    "modDownloadFailed",
                    false,
                    true,
                );
                return Err(e);
            }
        }
    }

    // Deduplicate final cache entries by filename
    let mut unique: HashMap<String, VersionCacheModEntry> = HashMap::new();
    for entry in final_cache_entries {
        unique.insert(entry.filename.clone(), entry);
    }
    let cache = VersionCacheFile {
        mods: unique.into_values().collect(),
    };
    file_utils::write_version_cache(version, &cache)?;

    emit_message_utils::emit_progress(app, 45);
    Ok(Some(manifest))
}

pub async fn install_mod_files(
    app: &AppHandle,
    selected_version: &str,
    files: Vec<ModInstallFile>,
) -> Result<(), String> {
    if selected_version.is_empty() {
        return Err("Nie wybrano wersji".to_string());
    }
    if files.is_empty() {
        return Err("Brak modów do pobrania".to_string());
    }
    profile_layout::validate_version_name(selected_version)?;

    let user_mods_dir = profile_layout::version_user_mods_dir(selected_version)
        .ok_or_else(|| "appDataPathNotFound".to_string())?;
    fs::create_dir_all(&user_mods_dir)
        .map_err(|e| format!("Nie udało się utworzyć folderu mods: {e}"))?;

    let temp_dir = profile_layout::ogulniega_root()
        .ok_or_else(|| "appDataPathNotFound".to_string())?
        .join("mod_temp");
    fs::create_dir_all(&temp_dir).map_err(|e| format!("Could not create mod_temp: {e}"))?;

    let client = build_http_client(60)?;
    let total = files.len();

    emit_message_utils::emit_progress(app, 0);
    emit_message_utils::emit_loading_text_with_params(
        app,
        "downloadingMods",
        "downloadingModsProgress",
        vec!["0".to_string(), total.to_string()],
        false,
        false,
    );

    for (idx, file) in files.iter().enumerate() {
        let clean_name = validate_relative_mod_filename(&file.filename)
            .map_err(|_| format!("Niepoprawna nazwa pliku moda: {}", file.filename))?;
        let temp_path: PathBuf = temp_dir.join(format!("install_{idx}.part"));
        let dest_path = user_mods_dir.join(&clean_name);

        let expected = if file.expected_hash.is_empty() {
            None
        } else {
            Some(file.expected_hash.as_str())
        };

        if let Err(e) =
            download_to_file_verified(&client, &[file.download_url.as_str()], &temp_path, expected)
                .await
        {
            let _ = fs::remove_dir_all(&temp_dir);
            emit_message_utils::emit_loading_text(
                app,
                "modInstallFailed",
                "modDownloadFailed",
                false,
                false,
            );
            return Err(format!("Błąd podczas pobierania moda: {e}"));
        }

        if let Some(parent) = dest_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if fs::rename(&temp_path, &dest_path).is_err() {
            fs::copy(&temp_path, &dest_path).map_err(|e| format!("fileRenameFailed: {e}"))?;
            let _ = fs::remove_file(&temp_path);
        }

        let done = idx + 1;
        let pct = ((done * 100) / total).min(100) as u8;
        emit_message_utils::emit_progress(app, pct);
        emit_message_utils::emit_loading_text_with_params(
            app,
            "downloadingMods",
            "downloadingModsProgress",
            vec![done.to_string(), total.to_string()],
            false,
            false,
        );
    }

    let _ = fs::remove_dir_all(&temp_dir);
    Ok(())
}
