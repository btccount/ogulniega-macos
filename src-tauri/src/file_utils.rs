use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};

use base64::Engine;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha512};
use zip::ZipArchive;

use crate::profile_layout;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VersionCacheModEntry {
    pub id: String,
    pub filename: String,
    pub sha512: String,
    pub name: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct VersionCacheFile {
    #[serde(default)]
    pub mods: Vec<VersionCacheModEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ModStatus {
    Enabled,
    Disabled,
    Missing,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModListItem {
    pub filename: String,
    pub name: Option<String>,
    pub id: Option<String>,
    pub icon: Option<String>,
    pub status: ModStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModToggleResult {
    pub filename: String,
    pub status: ModStatus,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ModToggleEntry {
    pub filename: String,
    pub enabled: bool,
}

pub fn sha512_file(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha512::new();
    let mut buf = [0u8; 65536];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

pub fn read_version_cache(version: &str) -> Result<Option<VersionCacheFile>, String> {
    let path = profile_layout::version_cache_path(version)
        .ok_or_else(|| "Nie znaleziono folderu profilu".to_string())?;
    if !path.exists() {
        return Ok(None);
    }
    let raw = fs::read_to_string(&path)
        .map_err(|e| format!("Nie udało się odczytać cache'a modów: {e}"))?;
    let parsed: VersionCacheFile = serde_json::from_str(&raw)
        .map_err(|e| format!("Nie udało się sparsować cache'a modów: {e}"))?;
    Ok(Some(parsed))
}

pub fn write_version_cache(version: &str, cache: &VersionCacheFile) -> Result<(), String> {
    let path = profile_layout::version_cache_path(version)
        .ok_or_else(|| "Nie znaleziono folderu profilu".to_string())?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Nie udało się zapisać cache'a modów: {e}"))?;
    }
    let raw = serde_json::to_string_pretty(cache)
        .map_err(|e| format!("Nie udało się zapisać cache'a modów: {e}"))?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, raw).map_err(|e| format!("Nie udało się zapisać cache'a modów: {e}"))?;
    fs::rename(&tmp, &path).map_err(|e| format!("Nie udało się zapisać cache'a modów: {e}"))?;
    Ok(())
}

pub fn validate_relative_mod_filename(filename: &str) -> Result<PathBuf, String> {
    if filename.is_empty() || filename.starts_with('/') || filename.starts_with('\\') {
        return Err("Nieprawidłowa nazwa pliku moda".to_string());
    }
    let p = Path::new(filename);
    let mut clean = PathBuf::new();
    for comp in p.components() {
        match comp {
            Component::Normal(seg) => clean.push(seg),
            _ => return Err("Nieprawidłowa nazwa pliku moda".to_string()),
        }
    }
    if clean.as_os_str().is_empty() {
        return Err("Nieprawidłowa nazwa pliku moda".to_string());
    }
    Ok(clean)
}

pub fn strip_disabled_suffix(filename: &str) -> &str {
    filename.strip_suffix(".disabled").unwrap_or(filename)
}

pub fn has_direct_jar_files_in_mods_root() -> bool {
    let Some(mods_root) = profile_layout::mods_root_dir() else {
        return false;
    };
    let Ok(entries) = fs::read_dir(&mods_root) else {
        return false;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() {
            if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                if name.ends_with(".jar") {
                    return true;
                }
            }
        }
    }
    false
}

struct FabricModMeta {
    id: Option<String>,
    name: Option<String>,
    icon: Option<String>,
}

fn read_fabric_mod_meta(jar_path: &Path) -> FabricModMeta {
    let empty = FabricModMeta {
        id: None,
        name: None,
        icon: None,
    };
    let Ok(file) = File::open(jar_path) else {
        return empty;
    };
    let Ok(mut archive) = ZipArchive::new(file) else {
        return empty;
    };

    let json_text = {
        let Ok(mut f) = archive.by_name("fabric.mod.json") else {
            return empty;
        };
        let mut s = String::new();
        if f.read_to_string(&mut s).is_err() {
            return empty;
        }
        s
    };

    let Ok(val) = serde_json::from_str::<serde_json::Value>(&json_text) else {
        return empty;
    };

    let id = val.get("id").and_then(|v| v.as_str()).map(|s| s.to_string());
    let name = val
        .get("name")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    let icon_rel = match val.get("icon") {
        Some(serde_json::Value::String(s)) => Some(s.clone()),
        Some(serde_json::Value::Object(map)) => map
            .iter()
            .filter_map(|(k, v)| Some((k.parse::<u32>().ok()?, v.as_str()?.to_string())))
            .max_by_key(|(sz, _)| *sz)
            .map(|(_, path)| path),
        _ => None,
    };

    let icon = icon_rel.and_then(|rel| {
        let trimmed = rel.trim_start_matches('/');
        let mut entry = archive.by_name(trimmed).ok()?;
        let mut bytes = Vec::new();
        if entry.size() > 2 * 1024 * 1024 {
            return None;
        }
        entry.read_to_end(&mut bytes).ok()?;
        let mime = detect_image_mime(trimmed, &bytes)?;
        let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
        Some(format!("data:{mime};base64,{b64}"))
    });

    FabricModMeta { id, name, icon }
}

fn detect_image_mime(path: &str, bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some("image/png");
    }
    if bytes.starts_with(b"\xff\xd8\xff") {
        return Some("image/jpeg");
    }
    if bytes.starts_with(b"GIF8") {
        return Some("image/gif");
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some("image/webp");
    }
    let lower = path.to_ascii_lowercase();
    if lower.ends_with(".png") {
        Some("image/png")
    } else if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        Some("image/jpeg")
    } else if lower.ends_with(".gif") {
        Some("image/gif")
    } else if lower.ends_with(".webp") {
        Some("image/webp")
    } else {
        None
    }
}

fn collect_mod_files_recursive(
    base: &Path,
    dir: &Path,
    skip_preinstalled: bool,
    out: &mut Vec<(String, PathBuf)>,
) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(fname) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if path.is_dir() {
            if skip_preinstalled && dir == base && fname == "preinstalled" {
                continue;
            }
            collect_mod_files_recursive(base, &path, skip_preinstalled, out);
        } else if path.is_file() && (fname.ends_with(".jar") || fname.ends_with(".jar.disabled")) {
            if let Ok(rel) = path.strip_prefix(base) {
                let rel_str = rel
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join("/");
                out.push((rel_str, path));
            }
        }
    }
}

pub fn get_mods_list(version: &str) -> Result<Option<(Vec<ModListItem>, Vec<ModListItem>)>, String> {
    profile_layout::validate_version_name(version)?;
    let user_dir = profile_layout::version_user_mods_dir(version)
        .ok_or_else(|| "Nie znaleziono folderu profilu".to_string())?;
    let preinstalled_dir = profile_layout::version_preinstalled_mods_dir(version)
        .ok_or_else(|| "Nie znaleziono folderu profilu".to_string())?;

    let cache = read_version_cache(version)?;
    if !preinstalled_dir.exists() && cache.is_none() {
        return Ok(None);
    }

    // 1. Built-in mods
    let mut builtin_files: Vec<(String, PathBuf)> = Vec::new();
    collect_mod_files_recursive(&preinstalled_dir, &preinstalled_dir, false, &mut builtin_files);

    let mut disk_by_base: HashMap<String, (String, PathBuf)> = HashMap::new();
    for (rel, path) in builtin_files {
        let base = strip_disabled_suffix(&rel).to_string();
        disk_by_base.insert(base, (rel, path));
    }

    let mut builtin_items: Vec<ModListItem> = Vec::new();
    let mut seen_bases: HashSet<String> = HashSet::new();

    if let Some(cache_file) = cache {
        for entry in cache_file.mods {
            let base = strip_disabled_suffix(&entry.filename).to_string();
            seen_bases.insert(base.clone());
            if let Some((actual_rel, actual_path)) = disk_by_base.get(&base) {
                let status = if actual_rel.ends_with(".disabled") {
                    ModStatus::Disabled
                } else {
                    ModStatus::Enabled
                };
                let meta = read_fabric_mod_meta(actual_path);
                builtin_items.push(ModListItem {
                    filename: actual_rel.clone(),
                    name: meta.name.or_else(|| {
                        if entry.name.is_empty() {
                            None
                        } else {
                            Some(entry.name.clone())
                        }
                    }),
                    id: meta.id.or_else(|| {
                        if entry.id.is_empty() {
                            None
                        } else {
                            Some(entry.id.clone())
                        }
                    }),
                    icon: meta.icon,
                    status,
                });
            } else {
                builtin_items.push(ModListItem {
                    filename: entry.filename.clone(),
                    name: if entry.name.is_empty() {
                        None
                    } else {
                        Some(entry.name.clone())
                    },
                    id: if entry.id.is_empty() {
                        None
                    } else {
                        Some(entry.id.clone())
                    },
                    icon: None,
                    status: ModStatus::Missing,
                });
            }
        }
    }

    // Include any preinstalled jars on disk that weren't in cache
    for (base, (actual_rel, actual_path)) in disk_by_base {
        if seen_bases.contains(&base) {
            continue;
        }
        let status = if actual_rel.ends_with(".disabled") {
            ModStatus::Disabled
        } else {
            ModStatus::Enabled
        };
        let meta = read_fabric_mod_meta(&actual_path);
        builtin_items.push(ModListItem {
            filename: actual_rel,
            name: meta.name,
            id: meta.id,
            icon: meta.icon,
            status,
        });
    }

    builtin_items.sort_by(|a, b| {
        a.name
            .as_deref()
            .unwrap_or(&a.filename)
            .to_lowercase()
            .cmp(&b.name.as_deref().unwrap_or(&b.filename).to_lowercase())
    });

    // 2. User mods
    let mut user_files: Vec<(String, PathBuf)> = Vec::new();
    if user_dir.exists() {
        collect_mod_files_recursive(&user_dir, &user_dir, true, &mut user_files);
    }

    let mut user_items: Vec<ModListItem> = user_files
        .into_iter()
        .map(|(rel, path)| {
            let status = if rel.ends_with(".disabled") {
                ModStatus::Disabled
            } else {
                ModStatus::Enabled
            };
            let meta = read_fabric_mod_meta(&path);
            ModListItem {
                filename: rel,
                name: meta.name,
                id: meta.id,
                icon: meta.icon,
                status,
            }
        })
        .collect();

    user_items.sort_by(|a, b| {
        a.name
            .as_deref()
            .unwrap_or(&a.filename)
            .to_lowercase()
            .cmp(&b.name.as_deref().unwrap_or(&b.filename).to_lowercase())
    });

    Ok(Some((builtin_items, user_items)))
}

pub fn set_mod_enabled(
    version: &str,
    filename: &str,
    enabled: bool,
    is_builtin: bool,
) -> Result<ModToggleResult, String> {
    profile_layout::validate_version_name(version)?;
    let rel_clean = validate_relative_mod_filename(filename)?;
    let base_dir = if is_builtin {
        profile_layout::version_preinstalled_mods_dir(version)
    } else {
        profile_layout::version_user_mods_dir(version)
    }
    .ok_or_else(|| "Nie znaleziono folderu profilu".to_string())?;

    let base_rel = strip_disabled_suffix(filename);
    let enabled_rel = base_rel.to_string();
    let disabled_rel = format!("{base_rel}.disabled");

    let enabled_path = base_dir.join(validate_relative_mod_filename(&enabled_rel)?);
    let disabled_path = base_dir.join(validate_relative_mod_filename(&disabled_rel)?);
    let current_path = base_dir.join(&rel_clean);

    let (target_rel, target_status) = if enabled {
        if enabled_path.exists() {
            (enabled_rel, ModStatus::Enabled)
        } else if disabled_path.exists() {
            fs::rename(&disabled_path, &enabled_path)
                .map_err(|e| format!("Nie udało się włączyć moda: {e}"))?;
            (enabled_rel, ModStatus::Enabled)
        } else if current_path.exists() {
            fs::rename(&current_path, &enabled_path)
                .map_err(|e| format!("Nie udało się włączyć moda: {e}"))?;
            (enabled_rel, ModStatus::Enabled)
        } else {
            return Err("Nie znaleziono pliku moda".to_string());
        }
    } else if disabled_path.exists() {
        (disabled_rel, ModStatus::Disabled)
    } else if enabled_path.exists() {
        fs::rename(&enabled_path, &disabled_path)
            .map_err(|e| format!("Nie udało się wyłączyć moda: {e}"))?;
        (disabled_rel, ModStatus::Disabled)
    } else if current_path.exists() {
        fs::rename(&current_path, &disabled_path)
            .map_err(|e| format!("Nie udało się wyłączyć moda: {e}"))?;
        (disabled_rel, ModStatus::Disabled)
    } else {
        return Err("Nie znaleziono pliku moda".to_string());
    };

    if is_builtin {
        if let Ok(Some(mut cache)) = read_version_cache(version) {
            for entry in &mut cache.mods {
                if strip_disabled_suffix(&entry.filename) == base_rel {
                    entry.enabled = enabled;
                }
            }
            let _ = write_version_cache(version, &cache);
        }
    }

    Ok(ModToggleResult {
        filename: target_rel,
        status: target_status,
    })
}

pub fn set_mods_enabled(
    version: &str,
    mods: Vec<ModToggleEntry>,
    is_builtin: bool,
) -> Result<Vec<ModToggleResult>, String> {
    let mut results = Vec::with_capacity(mods.len());
    for entry in mods {
        match set_mod_enabled(version, &entry.filename, entry.enabled, is_builtin) {
            Ok(res) => results.push(res),
            Err(_) => results.push(ModToggleResult {
                filename: entry.filename,
                status: ModStatus::Missing,
            }),
        }
    }
    Ok(results)
}

pub fn remove_mod(version: &str, filename: &str, is_builtin: bool) -> Result<(), String> {
    profile_layout::validate_version_name(version)?;
    let rel_clean = validate_relative_mod_filename(filename)?;
    let base_dir = if is_builtin {
        profile_layout::version_preinstalled_mods_dir(version)
    } else {
        profile_layout::version_user_mods_dir(version)
    }
    .ok_or_else(|| "Nie znaleziono folderu profilu".to_string())?;

    let target = base_dir.join(&rel_clean);
    if target.exists() {
        fs::remove_file(&target).map_err(|e| format!("Nie udało się usunąć moda: {e}"))?;
    } else {
        return Err("Nie znaleziono pliku moda".to_string());
    }
    Ok(())
}
