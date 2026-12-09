//! Feeds the Xbox Game Bar widget: once a second while a game runs (every 5 s otherwise), writes
//! `frameculprit.json` into the widget package's LocalState folder, if the widget is installed. Atomic: a temporary
//! file is renamed over the old one, so the widget never reads half a file.

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use frameculprit_core::model::Snapshot;
use frameculprit_core::settings::TempUnit;
use frameculprit_core::widget::{FEED_FILE, WidgetFeed, is_widget_package};

const RESCAN: Duration = Duration::from_secs(30);
const IDLE_EVERY: u32 = 5;

#[derive(Default)]
struct Inner {
    /// The widget's LocalState folder, `None` while it isn't installed.
    dir: Option<PathBuf>,
    scanned: Option<Instant>,
    ticks: u32,
}

#[derive(Default)]
pub struct WidgetFeedWriter {
    inner: Mutex<Inner>,
}

impl WidgetFeedWriter {
    /// Whether the Game Bar widget is installed (as of the last scan).
    pub fn installed(&self) -> bool {
        self.inner.lock().is_ok_and(|i| i.dir.is_some())
    }

    pub fn publish(&self, s: &Snapshot, unit: TempUnit) {
        let Ok(mut i) = self.inner.lock() else { return };
        if i.scanned.is_none_or(|t| t.elapsed() >= RESCAN) {
            i.dir = find_local_state();
            i.scanned = Some(Instant::now());
        }
        i.ticks = i.ticks.wrapping_add(1);
        let Some(dir) = i.dir.clone() else { return };
        if s.game.is_none() && i.ticks % IDLE_EVERY != 0 {
            return;
        }
        drop(i);
        let Ok(json) = serde_json::to_vec(&WidgetFeed::from_snapshot(s, unit)) else { return };
        let tmp = dir.join(format!("{FEED_FILE}.tmp"));
        if std::fs::write(&tmp, json).is_ok() && std::fs::rename(&tmp, dir.join(FEED_FILE)).is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
    }
}

/// `%LOCALAPPDATA%\Packages\<widget family name>\LocalState`, if the widget is installed for this user.
fn find_local_state() -> Option<PathBuf> {
    let packages = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Packages");
    std::fs::read_dir(packages)
        .ok()?
        .filter_map(Result::ok)
        .find(|e| is_widget_package(&e.file_name().to_string_lossy()))
        .map(|e| e.path().join("LocalState"))
        .filter(|p| p.is_dir())
}
