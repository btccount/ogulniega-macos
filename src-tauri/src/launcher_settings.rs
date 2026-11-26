use std::fs;
use std::sync::Mutex;

use once_cell::sync::Lazy;
use serde::{Deserialize, Deserializer, Serialize};
use sysinfo::System;

use crate::profile_layout;

pub const LAUNCHER_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct NoticeMessage {
    #[serde(default)]
    pub en: String,
    #[serde(default)]
    pub pl: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct VersionCondition {
    pub only: Option<u32>,
    pub min: Option<u32>,
    pub max: Option<u32>,
}

impl VersionCondition {
    pub fn matches(&self, patch: u32) -> bool {
        if let Some(only) = self.only {
            return patch == only;
        }
        if let Some(min) = self.min {
            if patch < min {
                return false;
            }
        }
        if let Some(max) = self.max {
            if patch > max {
                return false;
            }
        }
        true
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerNoticeEntry {
    #[serde(default)]
    pub version_condition: Vec<VersionCondition>,
    pub message: NoticeMessage,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VersionInfo {
    pub name: String,
    #[serde(alias = "minecraftVersion")]
    pub minecraft_version: String,
    #[serde(default, alias = "fabricVersion")]
    pub fabric_version: String,
    #[serde(default, alias = "jvmArgs")]
    pub jvm_args: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionFrontendDto {
    pub name: String,
    pub minecraft_version: String,
    pub fabric_version: String,
    pub jvm_args: Vec<String>,
}

impl From<&VersionInfo> for VersionFrontendDto {
    fn from(v: &VersionInfo) -> Self {
        Self {
            name: v.name.clone(),
            minecraft_version: v.minecraft_version.clone(),
            fabric_version: v.fabric_version.clone(),
            jvm_args: v.jvm_args.clone(),
        }
    }
}

fn deserialize_string_or_vec<'de, D>(deserializer: D) -> Result<Vec<String>, D::Error>
where
    D: Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum StringOrVec {
        One(String),
        Many(Vec<String>),
        Null,
    }
    match Option::<StringOrVec>::deserialize(deserializer)? {
        Some(StringOrVec::One(s)) if !s.is_empty() => Ok(vec![s]),
        Some(StringOrVec::One(_)) => Ok(Vec::new()),
        Some(StringOrVec::Many(v)) => Ok(v),
        Some(StringOrVec::Null) | None => Ok(Vec::new()),
    }
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LauncherSettings {
    #[serde(default)]
    pub window_width: u32,
    #[serde(default)]
    pub window_height: u32,
    #[serde(default)]
    pub pre_launch_command: String,
    #[serde(default)]
    pub jvm_arguments: String,
    #[serde(default = "default_true")]
    pub prefer_discrete_gpu: bool,
    #[serde(default = "default_allocated_memory")]
    pub allocated_memory: u64,
    #[serde(default)]
    pub selected_version: String,
    #[serde(default, deserialize_with = "deserialize_string_or_vec")]
    pub best_performance_version: Vec<String>,
    #[serde(default, deserialize_with = "deserialize_string_or_vec")]
    pub upcoming_version: Vec<String>,
    #[serde(default, deserialize_with = "deserialize_string_or_vec")]
    pub outdated_version: Vec<String>,
    #[serde(default)]
    pub versions: Vec<VersionInfo>,
    #[serde(default)]
    pub latest_launcher_version: Option<String>,
    #[serde(default)]
    pub minimum_launcher_version: Option<String>,
    #[serde(skip)]
    pub server_notice: Option<NoticeMessage>,
}

impl Default for LauncherSettings {
    fn default() -> Self {
        Self {
            window_width: 0,
            window_height: 0,
            pre_launch_command: String::new(),
            jvm_arguments: String::new(),
            prefer_discrete_gpu: true,
            allocated_memory: default_allocated_memory(),
            selected_version: String::new(),
            best_performance_version: Vec::new(),
            upcoming_version: Vec::new(),
            outdated_version: Vec::new(),
            versions: Vec::new(),
            latest_launcher_version: None,
            minimum_launcher_version: None,
            server_notice: None,
        }
    }
}

pub fn get_system_maximum_ram_mb() -> u64 {
    let mut sys = System::new();
    sys.refresh_memory();
    let total_mb = sys.total_memory() / (1024 * 1024);
    if total_mb > 2048 {
        total_mb - 1024
    } else {
        total_mb.max(512)
    }
}

pub fn default_allocated_memory() -> u64 {
    let max_ram = get_system_maximum_ram_mb();
    let half = (max_ram / 2 / 512) * 512;
    half.clamp(2048.min(max_ram), 6144.min(max_ram)).max(512)
}

pub fn current_patch_version() -> u32 {
    LAUNCHER_VERSION
        .split('.')
        .last()
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(15)
}

pub static LAUNCHER_SETTINGS: Lazy<Mutex<LauncherSettings>> =
    Lazy::new(|| Mutex::new(load_settings_from_disk()));

pub fn load_settings_from_disk() -> LauncherSettings {
    let Some(path) = profile_layout::launcher_json_path() else {
        return LauncherSettings::default();
    };
    let Ok(raw) = fs::read_to_string(&path) else {
        return LauncherSettings::default();
    };
    let mut settings: LauncherSettings = serde_json::from_str(&raw).unwrap_or_default();
    let max_ram = get_system_maximum_ram_mb();
    if settings.allocated_memory < 512 {
        settings.allocated_memory = default_allocated_memory();
    } else if settings.allocated_memory > max_ram {
        settings.allocated_memory = max_ram;
    }
    settings
}

pub fn save_settings_to_disk(settings: &LauncherSettings) -> Result<(), String> {
    let path = profile_layout::launcher_json_path()
        .ok_or_else(|| "Could not resolve application data directory".to_string())?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Could not create launcher directory: {e}"))?;
    }
    let json = serde_json::to_string_pretty(settings)
        .map_err(|e| format!("Could not serialize launcher settings: {e}"))?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, &json).map_err(|e| format!("Could not write launcher.json: {e}"))?;
    fs::rename(&tmp, &path).map_err(|e| format!("Could not save launcher.json: {e}"))?;
    Ok(())
}

pub fn save_current_settings() -> Result<(), String> {
    let guard = LAUNCHER_SETTINGS
        .lock()
        .map_err(|_| "Could not lock LAUNCHER_SETTINGS".to_string())?;
    save_settings_to_disk(&guard)
}
