use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;

use portablemc::{base, fabric, moj};
use tauri::AppHandle;

use crate::emit_message_utils;
use crate::file_utils;
use crate::launcher_settings::{VersionInfo, LAUNCHER_SETTINGS, LAUNCHER_VERSION};
use crate::profile_layout;
use crate::update_utils;

struct InstallProgressHandler {
    app: AppHandle,
    downloading_jvm: bool,
    last_pct: u8,
}

impl InstallProgressHandler {
    fn new(app: AppHandle) -> Self {
        Self {
            app,
            downloading_jvm: false,
            last_pct: 45,
        }
    }

    fn emit_pct(&mut self, pct: u8) {
        let clamped = pct.clamp(45, 95);
        if clamped != self.last_pct {
            self.last_pct = clamped;
            emit_message_utils::emit_progress(&self.app, clamped);
        }
    }
}

impl base::Handler for InstallProgressHandler {
    fn on_event(&mut self, event: base::Event) {
        match event {
            base::Event::LoadHierarchy { .. }
            | base::Event::LoadClient
            | base::Event::LoadLibraries
            | base::Event::LoadAssets { .. } => {
                emit_message_utils::emit_loading_text(
                    &self.app,
                    "updatingGame",
                    "downloadingMinecraft",
                    false,
                    false,
                );
            }
            base::Event::LoadJvm { .. } => {
                self.downloading_jvm = true;
                emit_message_utils::emit_loading_text(
                    &self.app,
                    "updatingGame",
                    "downloadingJavaAndMinecraft",
                    false,
                    false,
                );
            }
            base::Event::LoadedJvm { file, version, .. } => {
                eprintln!(
                    "[install] Loaded JVM {} at {}",
                    version.unwrap_or("?"),
                    file.display()
                );
            }
            base::Event::DownloadResources { .. } => {
                let subtitle = if self.downloading_jvm {
                    "downloadingJavaAndMinecraft"
                } else {
                    "downloadingMinecraft"
                };
                emit_message_utils::emit_loading_text(
                    &self.app,
                    "updatingGame",
                    subtitle,
                    false,
                    false,
                );
            }
            base::Event::DownloadProgress {
                count,
                total_count,
                size,
                total_size,
            } => {
                let frac = if total_size > 0 {
                    (size as f64 / total_size as f64).clamp(0.0, 1.0)
                } else if total_count > 0 {
                    (count as f64 / total_count as f64).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let pct = 45 + (frac * 50.0).round() as u8;
                self.emit_pct(pct);
            }
            base::Event::DownloadedResources => {
                self.emit_pct(95);
            }
            _ => {}
        }
    }
}

impl moj::Handler for InstallProgressHandler {
    fn on_event(&mut self, event: moj::Event) {
        if let moj::Event::Base(base_ev) = event {
            base::Handler::on_event(self, base_ev);
        }
    }
}

impl fabric::Handler for InstallProgressHandler {
    fn on_event(&mut self, event: fabric::Event) {
        if let fabric::Event::Mojang(moj_ev) = event {
            moj::Handler::on_event(self, moj_ev);
        }
    }
}

fn configure_base_installer(
    base: &mut base::Installer,
    client_dir: &PathBuf,
    profile_dir: &PathBuf,
) {
    base.set_main_dir(client_dir);
    // Keep Minecraft working directory (mods, saves, options.txt, logs) in legacy-profile
    base.set_mc_dir(profile_dir);
    // Always use Mojang-managed native macOS JRE (mac-os-arm64 / mac-os) to avoid
    // system /usr/bin/java stub dialogs and version mismatches.
    base.set_jvm_policy(base::JvmPolicy::Mojang);
    base.set_launcher_name("Ogulniega Minecraft");
    base.set_launcher_version(LAUNCHER_VERSION);
}

fn install_minecraft_blocking(
    app: AppHandle,
    version_info: VersionInfo,
    client_dir: PathBuf,
    profile_dir: PathBuf,
    window_width: u32,
    window_height: u32,
) -> Result<base::Game, String> {
    let mc_ver = version_info.minecraft_version.clone();
    let fabric_ver = version_info.fabric_version.clone();

    let mut handler = InstallProgressHandler::new(app.clone());

    // Online install attempt
    let online_res = if !fabric_ver.is_empty() {
        let mut installer = fabric::Installer::new(
            fabric::Loader::Fabric,
            fabric::GameVersion::Name(mc_ver.clone()),
            fabric::LoaderVersion::Name(fabric_ver.clone()),
        );
        configure_base_installer(installer.mojang_mut().base_mut(), &client_dir, &profile_dir);
        if window_width > 0 && window_height > 0 {
            installer.mojang_mut().set_resolution(
                window_width.min(u16::MAX as u32) as u16,
                window_height.min(u16::MAX as u32) as u16,
            );
        }
        installer.install(&mut handler).map_err(|e| e.to_string())
    } else {
        let mut installer = moj::Installer::new(mc_ver.clone());
        configure_base_installer(installer.base_mut(), &client_dir, &profile_dir);
        if window_width > 0 && window_height > 0 {
            installer.set_resolution(
                window_width.min(u16::MAX as u32) as u16,
                window_height.min(u16::MAX as u32) as u16,
            );
        }
        installer.install(&mut handler).map_err(|e| e.to_string())
    };

    match online_res {
        Ok(game) => Ok(game),
        Err(online_err) => {
            eprintln!("[install_blocking] online attempt failed: {online_err}");
            // Offline/local fallback using already-downloaded metadata
            let local_version = if !fabric_ver.is_empty() {
                format!("fabric-{mc_ver}-{fabric_ver}")
            } else {
                mc_ver.clone()
            };
            let version_dir = client_dir.join("versions").join(&local_version);
            if !version_dir.exists() {
                return Err(online_err);
            }

            eprintln!(
                "[install_blocking] Keeping local Minecraft metadata: {local_version}"
            );
            let mut local_installer = moj::Installer::new(local_version);
            local_installer.add_fetch_exclude(moj::FetchExclude::All);
            configure_base_installer(local_installer.base_mut(), &client_dir, &profile_dir);
            if window_width > 0 && window_height > 0 {
                local_installer.set_resolution(
                    window_width.min(u16::MAX as u32) as u16,
                    window_height.min(u16::MAX as u32) as u16,
                );
            }
            local_installer
                .install(&mut handler)
                .map_err(|local_err| {
                    eprintln!("[install_blocking] local attempt failed: {local_err}");
                    format!("online: {online_err}; local: {local_err}")
                })
        }
    }
}

#[cfg(target_os = "macos")]
fn sanitize_macos_options(profile_dir: &Path) {
    let options_path = profile_dir.join("options.txt");
    let Ok(content) = fs::read_to_string(&options_path) else {
        return;
    };
    if !content.contains("exclusiveFullscreen:true") {
        return;
    }
    let updated: String = content
        .lines()
        .map(|line| {
            if line.trim() == "exclusiveFullscreen:true" {
                "exclusiveFullscreen:false"
            } else {
                line
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    let _ = fs::write(&options_path, updated);
    eprintln!("[macos] Forced exclusiveFullscreen:false in options.txt to prevent SDL3 mouse/sync bug");
}

fn prepare_jvm_args(
    game: &mut base::Game,
    allocated_memory_mb: u64,
    version_jvm_args: &[String],
    user_jvm_args: &str,
) {
    // Strip any default -Xmx / -Xms supplied by Mojang metadata so user's RAM slider takes precedence
    game.jvm_args
        .retain(|arg| !arg.starts_with("-Xmx") && !arg.starts_with("-Xms"));

    let xmx = allocated_memory_mb.max(512);
    let xms = xmx.min(1024).max(512);

    let mut extra: Vec<String> = Vec::new();

    // macOS requires -XstartOnFirstThread for GLFW/LWJGL on the AppKit main thread
    #[cfg(target_os = "macos")]
    {
        if !game.jvm_args.iter().any(|a| a == "-XstartOnFirstThread") {
            extra.push("-XstartOnFirstThread".to_string());
        }
    }

    extra.push(format!("-Xms{xms}M"));
    extra.push(format!("-Xmx{xmx}M"));

    // Standard Ogulniega G1GC tuning flags
    for flag in [
        "-XX:+UnlockExperimentalVMOptions",
        "-XX:G1NewSizePercent=20",
        "-XX:G1ReservePercent=20",
        "-XX:MaxGCPauseMillis=50",
        "-XX:G1HeapRegionSize=32M",
    ] {
        if !game.jvm_args.iter().any(|a| a == flag) {
            extra.push(flag.to_string());
        }
    }

    // Version-specific JVM args from launcher.json (e.g., -Dfabric.addMods=mods/26.3-sodium)
    for arg in version_jvm_args {
        if !arg.is_empty() && !game.jvm_args.iter().any(|a| a == arg) {
            extra.push(arg.clone());
        }
    }

    // User custom JVM arguments
    let trimmed = user_jvm_args.trim();
    if !trimmed.is_empty() {
        let parsed = shell_words::split(trimmed)
            .unwrap_or_else(|_| trimmed.split_whitespace().map(String::from).collect());
        extra.extend(parsed);
    }

    extra.append(&mut game.jvm_args);
    game.jvm_args = extra;
}

fn build_launch_command(game: &base::Game, pre_launch_command: &str) -> Result<Command, String> {
    let trimmed = pre_launch_command.trim();
    let mut cmd = if trimmed.is_empty() {
        game.command()
    } else {
        let parts = shell_words::split(trimmed)
            .map_err(|e| format!("Invalid pre-launch command: {e}"))?;
        if parts.is_empty() {
            game.command()
        } else {
            let mut c = Command::new(&parts[0]);
            c.current_dir(&game.mc_dir);
            if parts.len() > 1 {
                c.args(&parts[1..]);
            }
            c.arg(&game.jvm_file)
                .args(&game.jvm_args)
                .arg(&game.main_class)
                .args(&game.game_args);
            c
        }
    };

    // Unset _JAVA_OPTIONS so external global flags cannot override heap/GC settings
    cmd.env_remove("_JAVA_OPTIONS");
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    Ok(cmd)
}

pub async fn run_game(app: AppHandle, selected_version: String) -> Result<(), String> {
    emit_message_utils::emit_progress(&app, 0);

    // 1. Read version & settings snapshot
    let (
        version_info,
        allocated_memory,
        window_width,
        window_height,
        pre_launch_command,
        jvm_arguments,
    ) = {
        let guard = LAUNCHER_SETTINGS
            .lock()
            .map_err(|_| "Could not lock LAUNCHER_SETTINGS".to_string())?;
        let Some(ver) = guard
            .versions
            .iter()
            .find(|v| v.name == selected_version)
            .cloned()
        else {
            emit_message_utils::emit_loading_text(
                &app,
                "runGameFailed",
                "noVersionInformation",
                false,
                false,
            );
            emit_message_utils::emit_startup_failed(&app);
            return Err("noVersionInformation".to_string());
        };
        (
            ver,
            guard.allocated_memory,
            guard.window_width,
            guard.window_height,
            guard.pre_launch_command.clone(),
            guard.jvm_arguments.clone(),
        )
    };

    // 2. Prepare legacy profile & directories
    let profile_dir = match profile_layout::prepare_legacy_profile(&selected_version) {
        Ok(p) => p,
        Err(detail) => {
            eprintln!("[run_game] Could not prepare legacy profile: {detail}");
            emit_message_utils::emit_loading_text_with_params(
                &app,
                "runGameFailed",
                "profilePreparationFailed",
                vec![detail.clone()],
                false,
                true,
            );
            emit_message_utils::emit_startup_failed(&app);
            return Err(detail);
        }
    };

    let client_dir = match profile_layout::client_dir() {
        Some(c) => c,
        None => {
            emit_message_utils::emit_loading_text(
                &app,
                "runGameFailed",
                "appDataPathNotFound",
                false,
                false,
            );
            emit_message_utils::emit_startup_failed(&app);
            return Err("appDataPathNotFound".to_string());
        }
    };

    // 3. Reject direct .jar files placed directly in mods/ (instead of mods/<version>/)
    if file_utils::has_direct_jar_files_in_mods_root() {
        emit_message_utils::emit_loading_text(
            &app,
            "runGameFailed",
            "jarFilesInDirectModsFolder",
            true,
            false,
        );
        emit_message_utils::emit_startup_failed(&app);
        return Err("jarFilesInDirectModsFolder".to_string());
    }

    // 4. Download default_config.zip if options.txt is missing
    update_utils::ensure_default_config(&app, &profile_dir).await;

    // 4b. On macOS, exclusive fullscreen in SDL3 (MC 26.3+) causes a 40s SDL_SyncWindow
    // timeout and breaks mouse input/capture. Keep fullscreen in native macOS borderless mode.
    #[cfg(target_os = "macos")]
    sanitize_macos_options(&profile_dir);

    // 5. Sync built-in Ogulniega mods for selected version
    if let Err(err) = update_utils::sync_preinstalled_mods(&app, &selected_version).await {
        emit_message_utils::emit_startup_failed(&app);
        return Err(err);
    }

    // 6. Install Minecraft + Fabric + Mojang macOS JVM on a dedicated OS thread
    // (portablemc creates its own current_thread Tokio runtime internally, so it MUST NOT
    // execute on a Tokio worker or spawn_blocking thread.)
    let (tx, rx) = tokio::sync::oneshot::channel();
    let app_clone = app.clone();
    let version_info_clone = version_info.clone();
    let client_dir_clone = client_dir.clone();
    let profile_dir_clone = profile_dir.clone();

    thread::Builder::new()
        .name("pmc-install".to_string())
        .spawn(move || {
            let res = install_minecraft_blocking(
                app_clone,
                version_info_clone,
                client_dir_clone,
                profile_dir_clone,
                window_width,
                window_height,
            );
            let _ = tx.send(res);
        })
        .map_err(|e| format!("Failed to spawn install thread: {e}"))?;

    let mut game = match rx.await {
        Ok(Ok(g)) => g,
        Ok(Err(e)) => {
            eprintln!("[run_game] portablemc install error: {e}");
            emit_message_utils::emit_loading_text(
                &app,
                "runGameFailed",
                "minecraftDownloadFailed",
                false,
                true,
            );
            emit_message_utils::emit_startup_failed(&app);
            return Err(e);
        }
        Err(_) => {
            emit_message_utils::emit_loading_text(
                &app,
                "runGameFailed",
                "minecraftDownloadFailed",
                false,
                true,
            );
            emit_message_utils::emit_startup_failed(&app);
            return Err("Install thread terminated unexpectedly".to_string());
        }
    };

    // 7. Apply JVM arguments (RAM, G1GC, -XstartOnFirstThread, -Dfabric.addMods, user args)
    prepare_jvm_args(
        &mut game,
        allocated_memory,
        &version_info.jvm_args,
        &jvm_arguments,
    );

    emit_message_utils::emit_progress(&app, 100);
    emit_message_utils::emit_loading_text(&app, "launchingGame", "pleaseWait", false, false);
    emit_message_utils::emit_start_timer(&app);

    let mut cmd = match build_launch_command(&game, &pre_launch_command) {
        Ok(c) => c,
        Err(e) => {
            emit_message_utils::emit_stop_timer(&app);
            emit_message_utils::emit_loading_text(
                &app,
                "runGameFailed",
                "unableToBuildRunCommand",
                false,
                false,
            );
            emit_message_utils::emit_startup_failed(&app);
            return Err(e);
        }
    };

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("[run_game] Java spawn error: {e}");
            emit_message_utils::emit_stop_timer(&app);
            emit_message_utils::emit_loading_text(
                &app,
                "runGameFailed",
                "launchingJavaProcessError",
                false,
                true,
            );
            emit_message_utils::emit_startup_failed(&app);
            return Err(e.to_string());
        }
    };

    // 8. Watch stdout/stderr until game window initializes ("Backend library:") or exits early
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let (ready_tx, ready_rx) = mpsc::channel::<bool>();

    if let Some(out) = stdout {
        let ready_tx = ready_tx.clone();
        let _ = thread::Builder::new()
            .name("mc-stdout".to_string())
            .spawn(move || {
                let reader = BufReader::new(out);
                let mut signaled = false;
                for line in reader.lines().map_while(Result::ok) {
                    if !signaled
                        && (line.contains("<log4j:Message><![CDATA[Backend library:")
                            || line.contains("Backend library:")
                            || line.contains("OpenAL initialized"))
                    {
                        let _ = ready_tx.send(true);
                        signaled = true;
                    }
                }
            });
    }

    if let Some(err_stream) = stderr {
        let ready_tx = ready_tx.clone();
        let _ = thread::Builder::new()
            .name("mc-stderr".to_string())
            .spawn(move || {
                let reader = BufReader::new(err_stream);
                let mut signaled = false;
                for line in reader.lines().map_while(Result::ok) {
                    eprintln!("[mc stderr] {line}");
                    if !signaled
                        && (line.contains("Backend library:")
                            || line.contains("OpenAL initialized"))
                    {
                        let _ = ready_tx.send(true);
                        signaled = true;
                    }
                }
            });
    }

    // Monitor child process on a background OS thread until either game is ready or exits early
    let (done_tx, done_rx) = tokio::sync::oneshot::channel::<Result<(), i32>>();
    let _ = thread::Builder::new()
        .name("mc-monitor".to_string())
        .spawn(move || {
            loop {
                if let Ok(true) = ready_rx.try_recv() {
                    let _ = done_tx.send(Ok(()));
                    // Keep reaping child cleanly in background once it eventually exits
                    let _ = child.wait();
                    return;
                }
                match child.try_wait() {
                    Ok(Some(status)) => {
                        if status.success() {
                            let _ = done_tx.send(Ok(()));
                        } else {
                            let _ = done_tx.send(Err(status.code().unwrap_or(1)));
                        }
                        return;
                    }
                    Ok(None) => {
                        thread::sleep(std::time::Duration::from_millis(120));
                    }
                    Err(_) => {
                        let _ = done_tx.send(Err(1));
                        return;
                    }
                }
            }
        });

    match done_rx.await {
        Ok(Ok(())) => {
            emit_message_utils::emit_stop_timer(&app);
            Ok(())
        }
        Ok(Err(code)) => {
            eprintln!("[run_game] Minecraft exited early with code {code}");
            emit_message_utils::emit_stop_timer(&app);
            emit_message_utils::emit_loading_text(
                &app,
                "runGameFailed",
                "javaProcessError",
                false,
                true,
            );
            emit_message_utils::emit_startup_failed(&app);
            Err(format!("Game exited with code {code}"))
        }
        Err(_) => {
            emit_message_utils::emit_stop_timer(&app);
            emit_message_utils::emit_loading_text(
                &app,
                "runGameFailed",
                "launchingGameError",
                false,
                true,
            );
            emit_message_utils::emit_startup_failed(&app);
            Err("Monitor thread failed".to_string())
        }
    }
}
