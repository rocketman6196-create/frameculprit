//! User settings shared between the UI and the backend.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::games::CustomGame;

/// One colour the accent picker offers.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Accent {
    pub name: String,
    /// `#RRGGBB`, upper case.
    pub value: String,
}

/// The colours the accent picker offers; the first is the default. `data/accents.json` is the one list: the
/// window's Settings page reads the same file.
pub fn accents() -> &'static [Accent] {
    static LIST: std::sync::LazyLock<Vec<Accent>> = std::sync::LazyLock::new(|| {
        serde_json::from_str(include_str!("../data/accents.json")).expect("accents.json is a list of colours")
    });
    &LIST
}

pub fn default_accent() -> &'static str {
    &accents()[0].value
}

/// Accent colours of the look FrameCulprit had under its old name: its default, and one that is no longer offered.
const FORMER_LOOK_ACCENTS: [&str; 2] = ["#3EC6FF", "#B6F24A"];

/// For the settings file carried over from the old name: the accent starts as the new look's colour unless the
/// user had picked one of the others. Returns the rewritten file, or `None` when it stays as it is (including
/// when it can't be read, which the normal loading deals with). Every other key is kept untouched.
pub fn with_new_look(json: &str) -> Option<String> {
    let mut file: serde_json::Value = serde_json::from_str(json.trim_start_matches('\u{feff}')).ok()?;
    let accent = file.as_object_mut()?.get_mut("accent")?;
    if !FORMER_LOOK_ACCENTS.iter().any(|old| accent.as_str().is_some_and(|a| a.eq_ignore_ascii_case(old))) {
        return None;
    }
    *accent = serde_json::Value::String(default_accent().to_owned());
    serde_json::to_string_pretty(&file).ok()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum TempUnit {
    C,
    F,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum OverlayPreset {
    /// FPS, 1% and 0.1% lows, a frame-time sparkline, and CPU °, GPU °, RAM % and ping.
    Standard,
    /// FPS, 1% low and ping, as small as possible.
    EsportsMinimal,
    /// Big, readable numbers on a solid panel for viewers: FPS, 1% low, sparkline, CPU ° and GPU °.
    Streamer,
    /// Everything: frame time, loads, stutters and present mode too. Shown as "Everything"; the stored name is from
    /// before benchmarks were removed and stays so saved settings keep loading.
    BenchmarkNerd,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct OverlaySettings {
    /// Show the overlay while a game runs.
    pub enabled: bool,
    pub corner: Corner,
    pub preset: OverlayPreset,
    /// Switches between the overlay and the full panel, e.g. "Alt+F".
    pub hotkey: String,
}

impl Default for OverlaySettings {
    fn default() -> Self {
        Self {
            enabled: true,
            corner: Corner::TopLeft,
            preset: OverlayPreset::Standard,
            hotkey: crate::hotkey::DEFAULT.to_owned(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct Settings {
    pub temp_unit: TempUnit,
    /// One of [`accents`].
    pub accent: String,
    /// Never load the PawnIO kernel driver. CPU temperature and power become unavailable.
    pub disable_driver: bool,
    /// Games the user added that aren't on the built-in list.
    pub custom_games: Vec<CustomGame>,
    /// The user was added to "Performance Log Users"; it takes effect after signing out and back in.
    pub perf_log_users_requested: bool,
    /// Process names FrameCulprit never offers to close. Starts with voice chat, antivirus and audio software.
    pub protected_apps: Vec<String>,
    /// The server to ping, chosen by the user. `None` means FrameCulprit sends no network traffic at all.
    pub ping_host: Option<String>,
    /// What to call it ("Singapore"); defaults to the host.
    pub ping_label: Option<String>,
    pub overlay: OverlaySettings,
    /// Start (minimised) when the user signs in. Off by default.
    pub start_with_windows: bool,
    /// Look for a new version at start and once a day (GitHub Releases). On by default.
    pub check_updates: bool,
    /// Write a CSV with a row of sensors per second for every session. Off by default.
    pub log_sessions_csv: bool,
    pub alerts: crate::alerts::AlertSettings,
    pub clips: crate::clips::ClipSettings,
    /// Fan curves and graphics card tuning. Off until turned on.
    pub tuning: crate::tuning::TuningSettings,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            temp_unit: TempUnit::C,
            accent: default_accent().to_owned(),
            disable_driver: false,
            custom_games: Vec::new(),
            perf_log_users_requested: false,
            protected_apps: crate::apps::default_protected(),
            ping_host: None,
            ping_label: None,
            overlay: OverlaySettings::default(),
            start_with_windows: false,
            check_updates: true,
            log_sessions_csv: false,
            alerts: Default::default(),
            clips: Default::default(),
            tuning: Default::default(),
        }
    }
}

impl Settings {
    /// Repairs values a hand-edited or older settings file might contain.
    pub fn sanitized(mut self) -> Self {
        // Stored the way the list spells it, so the window can compare without minding case.
        self.accent = match accents().iter().find(|a| a.value.eq_ignore_ascii_case(&self.accent)) {
            Some(a) => a.value.clone(),
            None => default_accent().to_owned(),
        };
        // Keep only entries with a process name; default the display name to the process name.
        self.custom_games.retain(|g| !g.exe.trim().is_empty());
        for g in &mut self.custom_games {
            g.exe = g.exe.trim().to_owned();
            if !g.exe.to_ascii_lowercase().ends_with(".exe") {
                g.exe.push_str(".exe");
            }
            if g.name.trim().is_empty() {
                g.name = crate::games::display_name_from_exe(&g.exe);
            }
        }
        self.custom_games.dedup_by(|a, b| a.exe.eq_ignore_ascii_case(&b.exe));

        let mut seen = std::collections::HashSet::new();
        self.protected_apps = std::mem::take(&mut self.protected_apps)
            .into_iter()
            .map(|n| n.trim().to_owned())
            .filter(|n| !n.is_empty())
            .map(|n| if n.to_ascii_lowercase().ends_with(".exe") { n } else { format!("{n}.exe") })
            .filter(|n| seen.insert(n.to_ascii_lowercase()))
            .collect();

        self.ping_host = self.ping_host.map(|h| h.trim().to_owned()).filter(|h| crate::net::valid_host(h));
        if self.ping_host.is_none() {
            self.ping_label = None;
        }
        self.ping_label =
            self.ping_label.map(|l| l.trim().chars().take(40).collect()).filter(|l: &String| !l.is_empty());
        self.overlay.hotkey = crate::hotkey::normalize(&self.overlay.hotkey);
        self.alerts = self.alerts.sanitized();
        self.clips = self.clips.sanitized();
        self.tuning = self.tuning.sanitized();
        // Every FrameCulprit hotkey is a different combination; the clip hotkeys give way to the overlay's.
        if self.clips.save_hotkey == self.overlay.hotkey {
            self.clips.save_hotkey = "Alt+Shift+F9".into();
        }
        if self.clips.record_hotkey == self.overlay.hotkey || self.clips.record_hotkey == self.clips.save_hotkey {
            self.clips.record_hotkey = "Alt+Shift+F10".into();
        }
        self
    }

    /// Reads a settings file, falling back to defaults for anything missing or invalid.
    pub fn from_json(json: &str) -> Self {
        Self::load_json(json).settings
    }

    /// Reads a settings file and says what couldn't be kept. One value this version can't read (a hand edit, or
    /// a file from a newer version) costs only that value: everything else in the file is kept.
    pub fn load_json(json: &str) -> LoadedSettings {
        // Notepad and PowerShell 5 save UTF-8 with a byte-order mark, which JSON parsers reject.
        let json = json.trim_start_matches('\u{feff}');
        if let Ok(settings) = serde_json::from_str::<Settings>(json) {
            return LoadedSettings { settings: settings.sanitized(), dropped: Vec::new(), unreadable: false };
        }
        let unreadable = || LoadedSettings { settings: Settings::default(), dropped: Vec::new(), unreadable: true };
        let Ok(serde_json::Value::Object(file)) = serde_json::from_str::<serde_json::Value>(json) else {
            return unreadable();
        };
        let Ok(mut root) = serde_json::to_value(Settings::default()) else { return unreadable() };
        let mut dropped = Vec::new();
        let mut path = Vec::new();
        for (key, value) in file {
            path.push(Step::Key(key));
            overlay(&mut root, &mut path, value, &mut dropped);
            path.pop();
        }
        let settings = serde_json::from_value::<Settings>(root).unwrap_or_default().sanitized();
        LoadedSettings { settings, dropped, unreadable: false }
    }
}

/// What [`Settings::load_json`] made of a settings file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedSettings {
    pub settings: Settings,
    /// The values that couldn't be read and were left at their defaults, as paths like `overlay.corner` or
    /// `customGames[1]`.
    pub dropped: Vec<String>,
    /// The file isn't a JSON object at all, so every setting is a default.
    pub unreadable: bool,
}

impl LoadedSettings {
    /// A sentence for the user when something was lost, naming the backup copy of the original file.
    pub fn problem(&self, backup: &str) -> Option<String> {
        if self.unreadable {
            Some(format!(
                "The settings file couldn't be read, so every setting is back to its default. The original was kept as {backup}."
            ))
        } else if self.dropped.is_empty() {
            None
        } else {
            let shown: Vec<&str> = self.dropped.iter().take(4).map(String::as_str).collect();
            let more = self.dropped.len() - shown.len();
            let more = if more > 0 { format!(" and {more} more") } else { String::new() };
            Some(format!(
                "Some settings couldn't be read and are back to their defaults: {}{more}. The original file was kept as {backup}.",
                shown.join(", ")
            ))
        }
    }
}

enum Step {
    Key(String),
    Index(usize),
}

fn describe(path: &[Step]) -> String {
    let mut text = String::new();
    for step in path {
        match step {
            Step::Key(k) if text.is_empty() => text.push_str(k),
            Step::Key(k) => {
                text.push('.');
                text.push_str(k);
            }
            Step::Index(i) => text.push_str(&format!("[{i}]")),
        }
    }
    text
}

fn slot<'a>(root: &'a mut serde_json::Value, path: &[Step]) -> Option<&'a mut serde_json::Value> {
    let mut at = root;
    for step in path {
        at = match step {
            Step::Key(k) => at.as_object_mut()?.entry(k.clone()).or_insert(serde_json::Value::Null),
            Step::Index(i) => at.as_array_mut()?.get_mut(*i)?,
        };
    }
    Some(at)
}

fn reads(root: &serde_json::Value) -> bool {
    serde_json::from_value::<Settings>(root.clone()).is_ok()
}

/// Puts `incoming` at `path` in `root` if the settings still read with it there. If they don't, it goes one level
/// down (each key of an object, each item of a list) so that only the part that can't be read is left out.
fn overlay(root: &mut serde_json::Value, path: &mut Vec<Step>, incoming: serde_json::Value, dropped: &mut Vec<String>) {
    use serde_json::Value;
    let Some(place) = slot(root, path) else { return };
    let previous = std::mem::replace(place, incoming.clone());
    if reads(root) {
        return;
    }
    let restore = |root: &mut Value, value: Value| {
        if let Some(place) = slot(root, path) {
            *place = value;
        }
    };
    match incoming {
        Value::Object(map) if previous.is_object() => {
            restore(root, previous);
            for (key, value) in map {
                path.push(Step::Key(key));
                overlay(root, path, value, dropped);
                path.pop();
            }
        }
        Value::Array(items) => {
            restore(root, Value::Array(Vec::new()));
            if !reads(root) {
                restore(root, previous);
                dropped.push(describe(path));
                return;
            }
            for (index, item) in items.into_iter().enumerate() {
                let Some(Value::Array(list)) = slot(root, path) else { return };
                list.push(item);
                if !reads(root) {
                    if let Some(Value::Array(list)) = slot(root, path) {
                        list.pop();
                    }
                    path.push(Step::Index(index));
                    dropped.push(describe(path));
                    path.pop();
                }
            }
        }
        _ => {
            restore(root, previous);
            dropped.push(describe(path));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_through_json() {
        let s =
            Settings { temp_unit: TempUnit::F, accent: "#A78BFA".into(), disable_driver: true, ..Default::default() };
        let json = serde_json::to_string(&s).unwrap();
        assert!(json.contains(r#""tempUnit":"f""#));
        assert_eq!(Settings::from_json(&json), s);
    }

    #[test]
    fn missing_fields_take_defaults() {
        let s = Settings::from_json(r#"{"tempUnit":"f"}"#);
        assert_eq!(s.temp_unit, TempUnit::F);
        assert_eq!(s.accent, "#C8F031");
        assert!(!s.start_with_windows, "starting with Windows is opt-in");
        assert!(s.check_updates, "update checks are on unless turned off");
        assert!(!s.log_sessions_csv, "session CSV logging is opt-in");
        // Benchmarks were removed in 1.2.0: a file that still has their settings loads as if it didn't.
        let old =
            Settings::load_json(r#"{"overlay":{"hotkey":"Alt+B"},"benchmark":{"hotkey":"alt+b","durationS":60}}"#);
        assert_eq!(old.settings.overlay.hotkey, "Alt+B");
        assert!(old.dropped.is_empty() && !old.unreadable, "{:?}", old.dropped);
        assert!(!serde_json::to_string(&old.settings).unwrap().contains(r#""benchmark""#));
    }

    #[test]
    fn the_accent_list_is_usable() {
        let list = accents();
        assert_eq!(list[0].name, "Volt");
        for a in list {
            assert!(a.value.len() == 7 && a.value.starts_with('#'), "{} isn't #RRGGBB", a.value);
            assert!(
                a.value[1..].chars().all(|c| c.is_ascii_digit() || ('A'..='F').contains(&c)),
                "{} isn't upper-case hex",
                a.value
            );
            assert!(!a.name.is_empty());
        }
        let mut values: Vec<&str> = list.iter().map(|a| a.value.as_str()).collect();
        values.dedup();
        assert_eq!(values.len(), list.len());
    }

    #[test]
    fn settings_from_the_old_name_start_with_the_new_accent() {
        let moved =
            with_new_look(r##"{"tempUnit":"f","accent":"#3ec6ff","defaultMode":"pro","somethingNewer":[1]}"##).unwrap();
        let s = Settings::from_json(&moved);
        assert_eq!((s.accent.as_str(), s.temp_unit), ("#C8F031", TempUnit::F), "only the accent changes");
        assert!(moved.contains("somethingNewer"), "keys this version doesn't know are kept");
        assert!(with_new_look(r##"{"accent":"#B6F24A"}"##).is_some());
        assert_eq!(with_new_look(r##"{"accent":"#FF8A3D"}"##), None, "a colour the user picked stays");
        assert_eq!(with_new_look(r#"{"tempUnit":"f"}"#), None);
        assert_eq!(with_new_look("not json"), None);
    }

    #[test]
    fn an_old_files_view_mode_is_ignored_without_a_notice() {
        let loaded = Settings::load_json(r#"{"defaultMode":"glance","tempUnit":"f"}"#);
        assert_eq!(loaded.settings.temp_unit, TempUnit::F);
        assert_eq!(loaded.problem("x"), None);
    }

    #[test]
    fn custom_games_are_cleaned_up() {
        let s = Settings::from_json(
            r#"{"customGames":[{"exe":" MyGame ","name":""},{"exe":"","name":"x"},{"exe":"mygame.exe","name":"dup"}]}"#,
        );
        assert_eq!(s.custom_games, vec![CustomGame { exe: "MyGame.exe".into(), name: "MyGame".into() }]);
    }

    #[test]
    fn protected_apps_default_and_clean_up() {
        let s = Settings::from_json("{}");
        assert!(s.protected_apps.iter().any(|n| n == "Discord.exe"));
        let s = Settings::from_json(r#"{"protectedApps":[" Spotify ","spotify.exe","",  "Discord.exe"]}"#);
        assert_eq!(s.protected_apps, vec!["Spotify.exe".to_owned(), "Discord.exe".to_owned()]);
        let s = Settings::from_json(r#"{"protectedApps":[]}"#);
        assert!(s.protected_apps.is_empty(), "an emptied list stays empty");
    }

    #[test]
    fn ping_target_is_off_by_default_and_validated() {
        assert_eq!(Settings::default().ping_host, None);
        let s =
            Settings::from_json(r#"{"pingHost":" dynamodb.ap-southeast-1.amazonaws.com ","pingLabel":"Singapore"}"#);
        assert_eq!(s.ping_host.as_deref(), Some("dynamodb.ap-southeast-1.amazonaws.com"));
        assert_eq!(s.ping_label.as_deref(), Some("Singapore"));
        let s = Settings::from_json(r#"{"pingHost":"bad host;x","pingLabel":"x"}"#);
        assert_eq!((s.ping_host, s.ping_label), (None, None));
    }

    #[test]
    fn overlay_defaults_and_hotkey_clean_up() {
        let s = Settings::from_json("{}");
        assert!(s.overlay.enabled);
        assert_eq!(s.overlay.corner, Corner::TopLeft);
        assert_eq!(s.overlay.hotkey, "Alt+F");
        let s = Settings::from_json(
            r#"{"overlay":{"corner":"bottomRight","preset":"esportsMinimal","hotkey":"shift+ctrl+o"}}"#,
        );
        assert_eq!((s.overlay.corner, s.overlay.preset), (Corner::BottomRight, OverlayPreset::EsportsMinimal));
        assert_eq!(s.overlay.hotkey, "Ctrl+Shift+O");
        assert!(s.overlay.enabled, "missing fields keep their defaults");
        assert_eq!(Settings::from_json(r#"{"overlay":{"hotkey":"Q"}}"#).overlay.hotkey, "Alt+F");
    }

    #[test]
    fn a_byte_order_mark_is_ignored() {
        let s = Settings::from_json("\u{feff}{\"tempUnit\":\"f\",\"accent\":\"#A78BFA\"}");
        assert_eq!(s.temp_unit, TempUnit::F);
        assert_eq!(s.accent, "#A78BFA");
    }

    #[test]
    fn invalid_accent_and_garbage_fall_back() {
        assert_eq!(Settings::from_json(r##"{"accent":"#123456"}"##).accent, "#C8F031");
        assert_eq!(
            Settings::from_json(r##"{"accent":"#a78bfa"}"##).accent,
            "#A78BFA",
            "stored the way the list spells it"
        );
        assert_eq!(
            Settings::from_json(r##"{"accent":"#B6F24A"}"##).accent,
            "#C8F031",
            "a colour that is no longer offered"
        );
        assert_eq!(Settings::from_json("not json"), Settings::default());
        let loaded = Settings::load_json("not json");
        assert!(loaded.unreadable);
        assert!(loaded.problem("settings.json.bad").unwrap().contains("settings.json.bad"));
        assert_eq!(Settings::load_json("{}").problem("x"), None);
    }

    #[test]
    fn one_value_that_cannot_be_read_costs_only_that_value() {
        // A corner name from some other version, a number where a switch belongs, and one broken game entry.
        let loaded = Settings::load_json(
            r#"{"tempUnit":"f","startWithWindows":7,"pingHost":"example.com",
                "overlay":{"corner":"middle","preset":"streamer","enabled":false},
                "customGames":[{"exe":"a.exe","name":"A"},{"exe":5},{"exe":"b.exe","name":"B"}],
                "protectedApps":["Spotify.exe"],"fromTheFuture":{"x":1}}"#,
        );
        let s = &loaded.settings;
        assert!(!loaded.unreadable);
        assert_eq!(s.temp_unit, TempUnit::F);
        assert_eq!(s.ping_host.as_deref(), Some("example.com"));
        assert_eq!(s.protected_apps, vec!["Spotify.exe".to_owned()]);
        assert_eq!(
            (s.overlay.preset, s.overlay.enabled),
            (OverlayPreset::Streamer, false),
            "the rest of the overlay block is kept"
        );
        assert_eq!(s.overlay.corner, Corner::TopLeft, "the corner that couldn't be read is the default");
        assert!(!s.start_with_windows);
        assert_eq!(s.custom_games.iter().map(|g| g.exe.as_str()).collect::<Vec<_>>(), ["a.exe", "b.exe"]);
        let mut dropped = loaded.dropped.clone();
        dropped.sort();
        assert_eq!(dropped, ["customGames[1]", "overlay.corner", "startWithWindows"]);
        let problem = loaded.problem("settings.json.bad").unwrap();
        assert!(problem.contains("overlay.corner") && problem.contains("settings.json.bad"), "{problem}");
    }
}
