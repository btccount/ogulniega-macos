use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::SystemTime;

use chrono::{DateTime, Local};
use sysinfo::System;

use crate::file_utils::{self, ModStatus};
use crate::launcher_settings::{
    get_system_maximum_ram_mb, LAUNCHER_SETTINGS, LAUNCHER_VERSION,
};
use crate::profile_layout;

fn format_mtime(path: &Path) -> String {
    let Ok(meta) = fs::metadata(path) else {
        return "unknown".to_string();
    };
    let Ok(mtime) = meta.modified() else {
        return "unknown".to_string();
    };
    let dt: DateTime<Local> = mtime.into();
    dt.format("%Y-%m-%d %H:%M:%S").to_string()
}

fn newest_file_matching<F>(dir: &Path, pred: F) -> Option<PathBuf>
where
    F: Fn(&str) -> bool,
{
    let entries = fs::read_dir(dir).ok()?;
    let mut best: Option<(SystemTime, PathBuf)> = None;
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !pred(name) {
            continue;
        }
        let mtime = fs::metadata(&path)
            .and_then(|m| m.modified())
            .unwrap_or(SystemTime::UNIX_EPOCH);
        if best.as_ref().map(|(t, _)| mtime > *t).unwrap_or(true) {
            best = Some((mtime, path));
        }
    }
    best.map(|(_, p)| p)
}

pub fn copy_logs_to_clipboard() -> Result<(), String> {
    let (allocated_memory, prefer_discrete_gpu, selected_version) = {
        let guard = LAUNCHER_SETTINGS
            .lock()
            .map_err(|_| "Nie udało się zablokować LAUNCHER_SETTINGS".to_string())?;
        (
            guard.allocated_memory,
            guard.prefer_discrete_gpu,
            guard.selected_version.clone(),
        )
    };

    let profile_dir = profile_layout::legacy_profile_dir()
        .ok_or_else(|| "Nie udało się pobrać folderu danych aplikacji".to_string())?;

    let os_desc = System::long_os_version().unwrap_or_else(|| "macOS".to_string());
    let arch = std::env::consts::ARCH;
    let max_ram = get_system_maximum_ram_mb();

    let mut report = String::new();
    report.push_str(&format!("System: {os_desc} ({arch})\n"));
    report.push_str(&format!("Launcher version: {LAUNCHER_VERSION} (macOS)\n"));
    report.push_str(&format!(
        "Allocated memory: {allocated_memory} / {max_ram} MB\n"
    ));
    report.push_str(&format!("Prefer discrete GPU: {prefer_discrete_gpu}\n"));
    report.push_str(&format!("Selected version: {selected_version}\n"));

    if !selected_version.is_empty() {
        match file_utils::get_mods_list(&selected_version) {
            Ok(Some((builtin, user))) => {
                let disabled_builtin: Vec<String> = builtin
                    .iter()
                    .filter(|m| m.status != ModStatus::Enabled)
                    .map(|m| format!("{} ({:?})", m.filename, m.status))
                    .collect();
                report.push_str(&format!(
                    "Built-in mods: {} total ({} disabled/missing)\n",
                    builtin.len(),
                    disabled_builtin.len()
                ));
                if !disabled_builtin.is_empty() {
                    report.push_str(&format!("  Changed built-in: {}\n", disabled_builtin.join(", ")));
                }
                if user.is_empty() {
                    report.push_str("User mods: 0\n");
                } else {
                    report.push_str(&format!("User mods: {} files\n", user.len()));
                    for m in &user {
                        report.push_str(&format!("  - {} ({:?})\n", m.filename, m.status));
                    }
                }
            }
            Ok(None) => {
                report.push_str("User mods: 0\n");
            }
            Err(_) => {
                report.push_str("Could not list mods\n");
            }
        }
    }

    report.push('\n');

    // latest.log
    let latest_log = profile_dir.join("logs").join("latest.log");
    if latest_log.exists() {
        let mtime = format_mtime(&latest_log);
        report.push_str(&format!("_ _ _ latest.log (modified {mtime}) _ _ _\n"));
        match fs::read_to_string(&latest_log) {
            Ok(content) => {
                // Keep tail if massive (> 200 KB)
                let slice = if content.len() > 200_000 {
                    &content[content.floor_char_boundary(content.len() - 200_000)..]
                } else {
                    &content
                };
                report.push_str(slice);
                report.push('\n');
            }
            Err(e) => report.push_str(&format!("Could not read latest.log: {e}\n")),
        }
    } else {
        report.push_str("Missing latest.log file\n");
    }

    report.push('\n');

    // Latest crash report
    let crash_dir = profile_dir.join("crash-reports");
    if let Some(crash_path) = newest_file_matching(&crash_dir, |n| n.ends_with(".txt")) {
        let fname = crash_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("unknown_crash.txt");
        let mtime = format_mtime(&crash_path);
        report.push_str(&format!("_ _ _ {fname} (modified {mtime}) _ _ _\n"));
        if let Ok(content) = fs::read_to_string(&crash_path) {
            report.push_str(&content);
            report.push('\n');
        }
    } else {
        report.push_str("No crash reports found\n");
    }

    report.push('\n');

    // Latest hs_err_pid*.log
    if let Some(hs_err) = newest_file_matching(&profile_dir, |n| {
        n.starts_with("hs_err_pid") && n.ends_with(".log")
    }) {
        let fname = hs_err
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("hs_err_pid.log");
        let mtime = format_mtime(&hs_err);
        report.push_str(&format!("_ _ _ {fname} (modified {mtime}) _ _ _\n"));
        if let Ok(content) = fs::read_to_string(&hs_err) {
            let preview: String = content.lines().take(150).collect::<Vec<_>>().join("\n");
            report.push_str(&preview);
            report.push('\n');
        }
    } else {
        report.push_str("No hs_err_pid*.log found\n");
    }

    copy_string_to_macos_clipboard(&report)
}

fn copy_string_to_macos_clipboard(text: &str) -> Result<(), String> {
    let mut child = Command::new("pbcopy")
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Could not launch pbcopy: {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(text.as_bytes())
            .map_err(|e| format!("Could not write to pbcopy: {e}"))?;
    }
    let status = child
        .wait()
        .map_err(|e| format!("pbcopy failed: {e}"))?;
    if !status.success() {
        return Err("pbcopy exited with non-zero status".to_string());
    }
    Ok(())
}
