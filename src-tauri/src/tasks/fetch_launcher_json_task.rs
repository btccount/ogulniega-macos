use std::time::Duration;

use serde::{Deserialize, Deserializer};
use tauri::AppHandle;

use crate::emit_message_utils;
use crate::launcher_settings::{
    self, current_patch_version, NoticeMessage, ServerNoticeEntry, VersionInfo, LAUNCHER_SETTINGS,
    LAUNCHER_VERSION,
};

const LAUNCHER_JSON_URLS: &[&str] = &[
    "https://ogulniega.com/files/launcher.json",
    "https://cdn.jsdelivr.net/gh/xMelonekMaX/ogulniega-distribution@main/launcher.json",
];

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

#[derive(Debug, Deserialize)]
struct RemoteLauncherJson {
    #[serde(default)]
    selected_version: Option<String>,
    #[serde(default)]
    versions: Vec<VersionInfo>,
    #[serde(default, deserialize_with = "deserialize_string_or_vec")]
    best_performance_version: Vec<String>,
    #[serde(default, deserialize_with = "deserialize_string_or_vec")]
    upcoming_version: Vec<String>,
    #[serde(default, deserialize_with = "deserialize_string_or_vec")]
    outdated_version: Vec<String>,
    #[serde(default)]
    latest_launcher_version: Option<String>,
    #[serde(default)]
    minimum_launcher_version: Option<String>,
    #[serde(default)]
    notices: Vec<ServerNoticeEntry>,
}

pub fn build_http_client(timeout_secs: u64) -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent(format!("ogulniega/launcher/{LAUNCHER_VERSION} (ogulniega.com)"))
        .timeout(Duration::from_secs(timeout_secs))
        .build()
        .map_err(|e| format!("Failed to build HTTP client: {e}"))
}

fn select_matching_notice(notices: &[ServerNoticeEntry]) -> Option<NoticeMessage> {
    let patch = current_patch_version();
    for entry in notices {
        if entry.version_condition.is_empty()
            || entry.version_condition.iter().any(|c| c.matches(patch))
        {
            return Some(entry.message.clone());
        }
    }
    None
}

pub async fn fetch_launcher_json_data(app: AppHandle) {
    let client = match build_http_client(15) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("[fetch_launcher_json] {e}");
            emit_offline_fallback(&app);
            return;
        }
    };

    let mut fetched: Option<RemoteLauncherJson> = None;
    for url in LAUNCHER_JSON_URLS {
        match client.get(*url).send().await {
            Ok(resp) if resp.status().is_success() => match resp.json::<RemoteLauncherJson>().await {
                Ok(parsed) if !parsed.versions.is_empty() => {
                    fetched = Some(parsed);
                    break;
                }
                Ok(_) => {
                    eprintln!("[fetch_launcher_json] Empty versions list from {url}");
                }
                Err(e) => {
                    eprintln!("[fetch_launcher_json] Parse error from {url}: {e}");
                }
            },
            Ok(resp) => {
                eprintln!("[fetch_launcher_json] HTTP {} from {url}", resp.status());
            }
            Err(e) => {
                eprintln!("[fetch_launcher_json] Network error from {url}: {e}");
            }
        }
    }

    let Some(remote) = fetched else {
        emit_offline_fallback(&app);
        return;
    };

    let notice = select_matching_notice(&remote.notices);
    let latest_ver = remote.latest_launcher_version.clone();
    let min_ver = remote.minimum_launcher_version.clone();

    if let Ok(mut settings) = LAUNCHER_SETTINGS.lock() {
        settings.versions = remote.versions;
        settings.best_performance_version = remote.best_performance_version;
        settings.upcoming_version = remote.upcoming_version;
        settings.outdated_version = remote.outdated_version;
        settings.latest_launcher_version = latest_ver.clone();
        settings.minimum_launcher_version = min_ver.clone();
        settings.server_notice = notice.clone();

        let current_valid = !settings.selected_version.is_empty()
            && settings
                .versions
                .iter()
                .any(|v| v.name == settings.selected_version);

        if !current_valid {
            if let Some(ref default_ver) = remote.selected_version {
                if settings.versions.iter().any(|v| &v.name == default_ver) {
                    settings.selected_version = default_ver.clone();
                } else if let Some(first) = settings.versions.first() {
                    settings.selected_version = first.name.clone();
                }
            } else if let Some(first) = settings.versions.first() {
                settings.selected_version = first.name.clone();
            }
        }

        if let Err(e) = launcher_settings::save_settings_to_disk(&settings) {
            eprintln!("[fetch_launcher_json] Save error: {e}");
        }
    }

    emit_message_utils::emit_settings_update(&app, true, latest_ver, min_ver, notice);
}

fn emit_offline_fallback(app: &AppHandle) {
    let (has_cached, latest, min, notice) = match LAUNCHER_SETTINGS.lock() {
        Ok(s) => (
            !s.versions.is_empty(),
            s.latest_launcher_version.clone(),
            s.minimum_launcher_version.clone(),
            s.server_notice.clone(),
        ),
        Err(_) => (false, None, None, None),
    };
    emit_message_utils::emit_settings_update(app, has_cached, latest, min, notice);
}
