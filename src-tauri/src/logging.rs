//! Log files and crash files, both in `%LOCALAPPDATA%\com.hitchwise.app\logs`.
//! Release builds abort on panic, so the panic hook writes a crash file first; "Copy diagnostics" includes the
//! newest one. Nothing is ever sent anywhere: users attach these to bug reports themselves.

use std::path::PathBuf;

use frameculprit_core::diagnostics;
use tauri::Runtime;
use tauri::plugin::TauriPlugin;
use tauri_plugin_log::{RotationStrategy, Target, TargetKind, TimezoneStrategy};

/// The app identifier, which names its folders. `tauri.conf.json` holds the same value; a test keeps them equal.
/// It kept the name the app had until 1.1.0 (Hitchwise), so the settings, history and logs never had to move.
pub(crate) const IDENTIFIER: &str = "com.hitchwise.app";
const CRASH_PREFIX: &str = "crash-";

/// Where Tauri's log plugin writes (its `LogDir` on Windows), worked out without an `AppHandle` so the panic hook
/// can use it from the first line of `run`.
pub fn dir() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(IDENTIFIER).join("logs"))
}

pub fn plugin<R: Runtime>() -> TauriPlugin<R> {
    let mut targets = vec![Target::new(TargetKind::LogDir { file_name: Some("frameculprit".into()) })];
    if cfg!(debug_assertions) {
        targets.push(Target::new(TargetKind::Stdout));
    }
    tauri_plugin_log::Builder::new()
        .clear_targets()
        .targets(targets)
        .level(if cfg!(debug_assertions) { log::LevelFilter::Debug } else { log::LevelFilter::Info })
        // Libraries log every request and window message at debug level.
        .level_for("tao", log::LevelFilter::Warn)
        .level_for("wry", log::LevelFilter::Warn)
        .level_for("reqwest", log::LevelFilter::Warn)
        .level_for("hyper_util", log::LevelFilter::Warn)
        .level_for("rustls", log::LevelFilter::Warn)
        .max_file_size(1_000_000)
        .rotation_strategy(RotationStrategy::KeepSome(5))
        .timezone_strategy(TimezoneStrategy::UseLocal)
        .build()
}

/// Writes a crash file for any panic on any thread, then lets the default hook run (and the process abort).
pub fn install_panic_hook() {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let message = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| (*s).to_owned())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "(no message)".into());
        let location = info.location().map_or("unknown".into(), |l| format!("{}:{}", l.file(), l.line()));
        let thread = std::thread::current().name().unwrap_or("unnamed").to_owned();
        let backtrace = std::backtrace::Backtrace::force_capture().to_string();
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let stamp = diagnostics::file_timestamp(now);
        let text =
            diagnostics::crash_report(env!("CARGO_PKG_VERSION"), &stamp, &thread, &message, &location, &backtrace);
        log::error!("panic on thread {thread} at {location}: {message}");
        if let Some(dir) = dir() {
            let _ = std::fs::create_dir_all(&dir);
            let _ = std::fs::write(dir.join(format!("{CRASH_PREFIX}{stamp}.txt")), text);
        }
        default(info);
    }));
}

/// The newest crash file: its name and contents (backtrace cut short for the clipboard).
pub fn latest_crash() -> Option<(String, String)> {
    let dir = dir()?;
    let newest = std::fs::read_dir(&dir)
        .ok()?
        .filter_map(Result::ok)
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with(CRASH_PREFIX) && n.ends_with(".txt"))
        // Names carry a sortable UTC timestamp.
        .max()?;
    let text = std::fs::read_to_string(dir.join(&newest)).ok()?;
    let short: String = text.lines().take(40).collect::<Vec<_>>().join("\n");
    Some((newest, short))
}

/// Opens the logs folder in Explorer.
pub fn open_dir() -> Result<(), String> {
    let dir = dir().ok_or("The logs folder couldn't be found.")?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    crate::win::shell_launch::launch(&dir.to_string_lossy(), "")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unit_the_identifier_is_the_one_in_the_tauri_config() {
        let config: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        assert_eq!(config["identifier"], IDENTIFIER);
    }
}
