use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub const SHARED_DIR_ENTRIES: &[&str] = &[
    "replay_recordings",
    "flashback/replays",
    "resourcepacks",
    "saves",
    "screenshots",
    "shaderpacks",
];

pub fn ogulniega_root() -> Option<PathBuf> {
    dirs::data_dir().map(|d| d.join(".ogulniega"))
}

pub fn launcher_dir() -> Option<PathBuf> {
    ogulniega_root().map(|r| r.join("launcher"))
}

pub fn launcher_json_path() -> Option<PathBuf> {
    launcher_dir().map(|d| d.join("launcher.json"))
}

pub fn version_cache_path(version: &str) -> Option<PathBuf> {
    validate_version_name(version).ok()?;
    launcher_dir().map(|d| d.join(format!("{version}.json")))
}

pub fn client_dir() -> Option<PathBuf> {
    ogulniega_root().map(|r| r.join("client"))
}

pub fn legacy_profile_dir() -> Option<PathBuf> {
    ogulniega_root().map(|r| r.join("legacy-profile"))
}

pub fn mods_root_dir() -> Option<PathBuf> {
    legacy_profile_dir().map(|p| p.join("mods"))
}

pub fn version_user_mods_dir(version: &str) -> Option<PathBuf> {
    validate_version_name(version).ok()?;
    mods_root_dir().map(|m| m.join(version))
}

pub fn version_preinstalled_mods_dir(version: &str) -> Option<PathBuf> {
    version_user_mods_dir(version).map(|d| d.join("preinstalled"))
}

pub fn validate_version_name(version: &str) -> Result<(), String> {
    if version.is_empty()
        || version.contains('/')
        || version.contains('\\')
        || version.contains("..")
        || version == "."
    {
        return Err(format!("Invalid profile version name: {version}"));
    }
    Ok(())
}

pub fn prepare_legacy_profile(version: &str) -> Result<PathBuf, String> {
    validate_version_name(version)?;
    let root = ogulniega_root().ok_or_else(|| "appDataPathNotFound".to_string())?;
    let profile = root.join("legacy-profile");
    let shared = root.join("shared");
    let client = root.join("client");
    let launcher = root.join("launcher");

    fs::create_dir_all(&profile).map_err(|e| format!("Could not create profile dir: {e}"))?;
    fs::create_dir_all(&shared).map_err(|e| format!("Could not create shared dir: {e}"))?;
    fs::create_dir_all(&client).map_err(|e| format!("Could not create client dir: {e}"))?;
    fs::create_dir_all(&launcher).map_err(|e| format!("Could not create launcher dir: {e}"))?;

    let preinstalled = profile.join("mods").join(version).join("preinstalled");
    fs::create_dir_all(&preinstalled).map_err(|e| format!("Could not create mods dir: {e}"))?;

    // Ensure shared directories exist and are linked into legacy-profile when not already present
    for rel in SHARED_DIR_ENTRIES {
        let shared_target = shared.join(rel);
        let profile_entry = profile.join(rel);
        if let Err(e) = ensure_shared_dir_link(&shared_target, &profile_entry) {
            eprintln!("[profile] Shared dir link skipped for {rel}: {e}");
        }
    }

    Ok(profile)
}

fn ensure_shared_dir_link(shared_target: &Path, profile_entry: &Path) -> io::Result<()> {
    fs::create_dir_all(shared_target)?;
    if let Some(parent) = profile_entry.parent() {
        fs::create_dir_all(parent)?;
    }

    match fs::symlink_metadata(profile_entry) {
        Ok(meta) => {
            if meta.file_type().is_symlink() {
                return Ok(());
            }
            // Existing real directory: leave intact so we never destroy user data
            Ok(())
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            #[cfg(unix)]
            {
                std::os::unix::fs::symlink(shared_target, profile_entry)?;
            }
            Ok(())
        }
        Err(e) => Err(e),
    }
}
