use std::{panic, path::Path, process::Command};

use tauri::{AppHandle, Manager, Runtime, WebviewWindow, plugin::TauriPlugin};
use tauri_plugin_log::{RotationStrategy, Target, TargetKind, TimezoneStrategy};

const LOG_FILE: &str = "neha-meter";
const MAX_LOG_BYTES: u128 = 5 * 1024 * 1024;
const KEPT_LOG_FILES: usize = 5;

pub fn plugin<R: Runtime>() -> TauriPlugin<R> {
    tauri_plugin_log::Builder::new()
        .clear_targets()
        .targets([
            Target::new(TargetKind::Stdout),
            Target::new(TargetKind::LogDir {
                file_name: Some(LOG_FILE.to_owned()),
            }),
        ])
        .level(log::LevelFilter::Debug)
        .max_file_size(MAX_LOG_BYTES)
        .rotation_strategy(RotationStrategy::KeepSome(KEPT_LOG_FILES))
        .timezone_strategy(TimezoneStrategy::UseLocal)
        .build()
}

// A release build has no console on Windows, so the log file is the only place a
// panic can be seen.
pub fn install_panic_hook() {
    let previous = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        log::error!("panic: {info}");
        previous(info);
    }));
}

pub fn log_startup(app: &tauri::App) {
    let package = app.package_info();
    log::info!(
        "{} {} ({}) starting on {} {} ({} build)",
        package.name,
        package.version,
        env!("NEHA_BUILD_COMMIT"),
        std::env::consts::OS,
        std::env::consts::ARCH,
        if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        }
    );
    match tauri::webview_version() {
        Ok(version) => log::info!("webview version: {version}"),
        Err(error) => log::warn!("webview version is not available: {error}"),
    }
    match app.path().app_log_dir() {
        Ok(dir) => log::info!("log directory: {}", dir.display()),
        Err(error) => log::warn!("log directory is not available: {error}"),
    }
    for window in app.webview_windows().values() {
        log_window(window);
    }
}

pub fn log_window(window: &WebviewWindow) {
    let monitor = window.current_monitor().ok().flatten().map(|monitor| {
        format!(
            "{} {}x{} @{}",
            monitor.name().map_or("unnamed", String::as_str),
            monitor.size().width,
            monitor.size().height,
            monitor.scale_factor()
        )
    });
    log::info!(
        "window {}: position={:?} size={:?} scale={:?} visible={:?} always_on_top={:?} monitor={:?}",
        window.label(),
        window.outer_position().ok().map(|p| (p.x, p.y)),
        window.inner_size().ok().map(|s| (s.width, s.height)),
        window.scale_factor().ok(),
        window.is_visible().ok(),
        window.is_always_on_top().ok(),
        monitor
    );
}

pub fn open_log_dir(app: &AppHandle) {
    let dir = match app.path().app_log_dir() {
        Ok(dir) => dir,
        Err(error) => {
            log::warn!("log directory is not available: {error}");
            return;
        }
    };
    open_dir(&dir);
}

/// Shows `dir` in the file manager of the system.
pub fn open_dir(dir: &Path) {
    let opener = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    if let Err(error) = Command::new(opener).arg(dir).spawn() {
        log::warn!("opening {} with {opener} failed: {error}", dir.display());
    }
}

pub fn command_result<T>(command: &str, result: Result<T, String>) -> Result<T, String> {
    if let Err(error) = &result {
        log::error!("{command} failed: {error}");
    }
    result
}

pub fn warn_on_error<T>(action: &str, result: tauri::Result<T>) {
    if let Err(error) = result {
        log::warn!("{action} failed: {error}");
    }
}
