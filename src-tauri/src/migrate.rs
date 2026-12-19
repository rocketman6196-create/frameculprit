//! FrameCulprit has had two names before.
//!
//! **FrameSense** (before the first public release): the first start under a later name carries the settings and
//! the session history over from the old name's folders, and removes what the old name left registered in
//! Windows. Everything is copied, never moved: the old folders stay as they were, as a backup, until the user
//! deletes them. See [`run`].
//!
//! **Hitchwise** (1.0.0 to 1.0.3): that rename kept the identifier `com.hitchwise.app`, so the settings, the
//! history and the logs are where they were and nothing is copied. Only what carried the name in Windows is handed
//! over. See [`from_hitchwise`]; the installer hook removes the installed Hitchwise itself.
//!
//! Both run before the log file, the settings and the database are opened, so they report what they did instead
//! of logging it.

use std::path::{Path, PathBuf};

use frameculprit_core::store::Store;

/// The old name's folder under `%APPDATA%` and `%LOCALAPPDATA%`.
const OLD_IDENTIFIER: &str = "com.framesense.app";
const OLD_DATABASE: &str = "framesense.db";
/// The old name's start-up entry in the registry.
const OLD_RUN_VALUE: &str = "FrameSense";
/// Trace sessions a crashed copy under the old name may have left running.
const OLD_TRACE_SESSIONS: [&str; 2] = ["FrameSense", "FrameSense-Net"];
/// Held by a running copy under the old name.
const OLD_MUTEX: &str = "Local\\FrameSense.SingleInstance";
/// Written into the new settings folder once the move is done, so it never runs twice.
const DONE: &str = "moved-from-framesense.txt";

/// Trace sessions a crashed copy under the name Hitchwise may have left running. No such copy runs now: it would
/// hold the single-instance lock, which kept its name.
const HITCHWISE_TRACE_SESSIONS: [&str; 2] = ["Hitchwise", "Hitchwise-Net"];
/// Written into the settings folder at the first start as FrameCulprit, so the note about the name shows once.
const RENAMED: &str = "renamed-from-hitchwise.txt";

/// Hands over what Hitchwise left registered in Windows, and says so once. Call before [`run`], which may create
/// the settings this looks for. Cheap enough for every start: once handed over, there is nothing to find.
pub fn from_hitchwise(identifier: &str) -> Report {
    let mut lines = Vec::new();
    // Release builds only, so a development build never touches what an installed copy registered.
    if !cfg!(debug_assertions)
        && crate::win::autostart::rename_from(
            frameculprit_core::startup::FORMER_VALUE_NAME,
            frameculprit_core::startup::VALUE_NAME,
        )
    {
        lines.push("handed the start-up entry over from the name Hitchwise".into());
    }
    for session in HITCHWISE_TRACE_SESSIONS {
        if crate::win::etw::stop_session(session) {
            lines.push(format!("stopped a trace session left running as {session}"));
        }
    }
    let was_hitchwise = std::env::var_os("APPDATA")
        .is_some_and(|roaming| first_start_after_rename(&PathBuf::from(roaming).join(identifier)));
    let notice = was_hitchwise
        .then(|| "Hitchwise is now called FrameCulprit. Nothing else changed: your settings, game profiles and session history are all here.".into());
    Report { lines, notice }
}

/// Whether this is the first start as FrameCulprit of a copy that was set up as Hitchwise: its settings are there
/// and the marker isn't. Writes the marker either way, so a new install never gets the note later.
fn first_start_after_rename(config: &Path) -> bool {
    let marker = config.join(RENAMED);
    if marker.exists() {
        return false;
    }
    let had_settings = config.join("settings.json").is_file();
    let _ = std::fs::create_dir_all(config);
    let _ = std::fs::write(
        &marker,
        "FrameCulprit was called Hitchwise until version 1.1.0. This folder kept its name so nothing had to move.\n",
    );
    had_settings
}

/// What the move did, for the log and for one note in the window.
pub struct Report {
    pub lines: Vec<String>,
    pub notice: Option<String>,
}

/// Runs the move if it's needed. `identifier` and `database` are the current names.
pub fn run(identifier: &str, database: &str) -> Option<Report> {
    let roaming = PathBuf::from(std::env::var_os("APPDATA")?);
    let local = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    // A copy under the old name is still running and may be writing these files: try again next time.
    if crate::win::instance::is_held(OLD_MUTEX) {
        return Some(Report {
            lines: vec!["a copy under the old name is running; nothing moved yet".into()],
            notice: None,
        });
    }
    let mut report = copy(
        &Folders { config: roaming.join(OLD_IDENTIFIER), data: local.join(OLD_IDENTIFIER), database: OLD_DATABASE },
        &Folders { config: roaming.join(identifier), data: local.join(identifier), database },
    )?;
    // The old name's start-up entry would start a program that is no longer there. Release builds only, so a
    // development build never touches what an installed copy registered.
    if !cfg!(debug_assertions) {
        crate::win::autostart::remove(OLD_RUN_VALUE);
        report.lines.push("removed the old start-up entry".into());
    }
    for session in OLD_TRACE_SESSIONS {
        if crate::win::etw::stop_session(session) {
            report.lines.push(format!("stopped a trace session left running as {session}"));
        }
    }
    Some(report)
}

struct Folders<'a> {
    config: PathBuf,
    data: PathBuf,
    database: &'a str,
}

/// Copies the settings folder's files and the history database. `None` when there's nothing to move or it was
/// already done.
fn copy(old: &Folders, new: &Folders) -> Option<Report> {
    let done = new.config.join(DONE);
    if done.exists() || new.config.join("settings.json").exists() || new.data.join(new.database).exists() {
        return None;
    }
    if !old.config.is_dir() && !old.data.join(old.database).is_file() {
        return None;
    }
    let mut lines = Vec::new();
    let mut failed = false;

    // Settings, the tuning crash marker and the "put back after the game" files: plain files, no subfolders.
    if let Ok(entries) = std::fs::read_dir(&old.config) {
        if let Err(e) = std::fs::create_dir_all(&new.config) {
            lines.push(format!("couldn't create {}: {e}", new.config.display()));
            failed = true;
        }
        for entry in entries.filter_map(Result::ok) {
            let from = entry.path();
            let name = entry.file_name();
            if !from.is_file() || name.to_string_lossy().ends_with(".tmp") {
                continue;
            }
            match std::fs::copy(&from, new.config.join(&name)) {
                Ok(_) => {
                    lines.push(format!("copied {}", name.to_string_lossy()));
                    if name == "settings.json" {
                        new_look(&new.config.join(&name), &mut lines);
                    }
                }
                Err(e) => {
                    lines.push(format!("couldn't copy {}: {e}", name.to_string_lossy()));
                    failed = true;
                }
            }
        }
    }

    // The database is exported, not copied as a file: recent sessions sit in its write-ahead log, which a copy of
    // the main file alone would leave behind.
    let old_db = old.data.join(old.database);
    if old_db.is_file() {
        match copy_database(&old_db, &new.data, new.database) {
            Ok(()) => lines.push("copied the session history and game profiles".into()),
            Err(e) => {
                lines.push(format!("couldn't copy the session history: {e}"));
                failed = true;
            }
        }
    }

    if failed {
        // No marker, so the next start tries again. Whatever was copied is found then and left alone.
        return Some(Report {
            lines,
            notice: Some("Some of your settings or history from FrameSense couldn't be carried over. They are still in the old folders; the log says what went wrong.".into()),
        });
    }
    let _ = std::fs::write(
        &done,
        "FrameCulprit used to be called FrameSense. Your settings and history were copied from the old folders, which were left as they are.\n",
    );
    Some(Report {
        lines,
        notice: Some(
            "FrameSense is now FrameCulprit. Your settings, game profiles and session history were carried over."
                .into(),
        ),
    })
}

/// The new name came with a new look. The copied settings start with its accent colour, unless the user had
/// picked one of their own.
fn new_look(settings: &Path, lines: &mut Vec<String>) {
    let Ok(json) = std::fs::read_to_string(settings) else { return };
    let Some(changed) = frameculprit_core::settings::with_new_look(&json) else { return };
    match std::fs::write(settings, changed) {
        Ok(()) => lines.push("the accent colour starts as the new look's (Settings can change it back)".into()),
        Err(e) => lines.push(format!("couldn't update the accent colour: {e}")),
    }
}

fn copy_database(from: &Path, to_dir: &Path, name: &str) -> Result<(), String> {
    std::fs::create_dir_all(to_dir).map_err(|e| e.to_string())?;
    let part = to_dir.join(format!("{name}.part"));
    let _ = std::fs::remove_file(&part);
    Store::export(from, &part).map_err(|e| e.to_string())?;
    std::fs::rename(&part, to_dir.join(name)).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("frameculprit-migrate-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn folders<'a>(root: &Path, which: &str, database: &'a str) -> Folders<'a> {
        Folders { config: root.join(which).join("config"), data: root.join(which).join("data"), database }
    }

    #[test]
    fn unit_settings_and_history_are_copied_once_and_the_old_ones_stay() {
        let root = temp("copies");
        let old = folders(&root, "old", "old.db");
        let new = folders(&root, "new", "new.db");
        std::fs::create_dir_all(&old.config).unwrap();
        std::fs::create_dir_all(&old.data).unwrap();
        std::fs::write(old.config.join("settings.json"), r#"{"tempUnit":"f"}"#).unwrap();
        std::fs::write(old.config.join("settings.json.tmp"), "half written").unwrap();
        std::fs::create_dir_all(old.config.join("a-folder")).unwrap();
        drop(Store::open(&old.data.join("old.db")).unwrap());

        let report = copy(&old, &new).expect("there was something to move");
        assert!(report.notice.unwrap().contains("carried over"));
        assert_eq!(std::fs::read_to_string(new.config.join("settings.json")).unwrap(), r#"{"tempUnit":"f"}"#);
        assert!(!new.config.join("settings.json.tmp").exists(), "temporary files aren't carried over");
        assert!(Store::open(&new.data.join("new.db")).is_ok(), "the copy is a database that opens");
        assert!(!new.data.join("new.db.part").exists());
        assert!(old.config.join("settings.json").exists() && old.data.join("old.db").exists(), "nothing is removed");

        assert!(copy(&old, &new).is_none(), "it runs once");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn unit_copied_settings_get_the_new_accent_and_the_old_file_is_untouched() {
        let root = temp("look");
        let old = folders(&root, "old", "old.db");
        let new = folders(&root, "new", "new.db");
        std::fs::create_dir_all(&old.config).unwrap();
        let before = r##"{"tempUnit":"f","accent":"#3EC6FF"}"##;
        std::fs::write(old.config.join("settings.json"), before).unwrap();

        copy(&old, &new).expect("there was something to move");
        let moved = frameculprit_core::settings::Settings::from_json(
            &std::fs::read_to_string(new.config.join("settings.json")).unwrap(),
        );
        assert_eq!(moved.accent, frameculprit_core::settings::default_accent());
        assert_eq!(moved.temp_unit, frameculprit_core::settings::TempUnit::F);
        assert_eq!(std::fs::read_to_string(old.config.join("settings.json")).unwrap(), before);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn unit_the_note_about_the_new_name_shows_once_and_only_to_those_who_had_hitchwise() {
        let root = temp("renamed");
        let fresh = root.join("fresh");
        assert!(!first_start_after_rename(&fresh), "a new install was never Hitchwise");
        std::fs::write(fresh.join("settings.json"), "{}").unwrap();
        assert!(!first_start_after_rename(&fresh), "and isn't told later, once it has settings");

        let existing = root.join("existing");
        std::fs::create_dir_all(&existing).unwrap();
        std::fs::write(existing.join("settings.json"), "{}").unwrap();
        assert!(first_start_after_rename(&existing));
        assert!(!first_start_after_rename(&existing), "once");
        assert_eq!(std::fs::read_to_string(existing.join("settings.json")).unwrap(), "{}", "settings are left alone");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn unit_nothing_happens_without_old_data_or_over_existing_data() {
        let root = temp("nothing");
        let old = folders(&root, "old", "old.db");
        let new = folders(&root, "new", "new.db");
        assert!(copy(&old, &new).is_none(), "a first install has nothing to move");

        std::fs::create_dir_all(&old.config).unwrap();
        std::fs::write(old.config.join("settings.json"), "{}").unwrap();
        std::fs::create_dir_all(&new.config).unwrap();
        std::fs::write(new.config.join("settings.json"), r#"{"tempUnit":"c"}"#).unwrap();
        assert!(copy(&old, &new).is_none(), "settings under the new name are never overwritten");
        assert_eq!(std::fs::read_to_string(new.config.join("settings.json")).unwrap(), r#"{"tempUnit":"c"}"#);
        let _ = std::fs::remove_dir_all(root);
    }
}
