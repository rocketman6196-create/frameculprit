//! Per-game profiles: what FrameCulprit does when a game starts, all of it undone when the game ends.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::settings::OverlayPreset;

/// The profile used for games that don't have their own.
pub const DEFAULT_KEY: &str = "*";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct Profile {
    /// Lowercase process name of the game, or "*" for the default profile.
    pub game_exe: String,
    /// Apps to close when the game starts. The user agreed to this without a prompt per game, since a dialog at
    /// game start would steal focus from the game.
    pub close_apps: Vec<String>,
    /// Apps to close when the game starts and reopen when it ends (sync clients).
    pub close_until_end: Vec<String>,
    /// Apps to run at below-normal priority while the game runs (never the game itself).
    pub lower_priority: Vec<String>,
    /// Power plan GUID to switch to while the game runs; `None` leaves it alone.
    pub power_plan: Option<String>,
    /// Overlay layout for this game; `None` uses the one from Settings.
    pub overlay_preset: Option<OverlayPreset>,
    /// The FPS cap the user set in the game. Shown as a reminder, and used as the cap when none is detected.
    pub fps_cap: Option<u32>,
    /// Also write `fps_cap` into the graphics driver's profile for this game (NVIDIA), so the driver enforces it.
    pub driver_cap: bool,
    /// Fan set to use while the game runs (Tuning); `None` keeps the usual one.
    pub fan_set: Option<String>,
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            game_exe: DEFAULT_KEY.into(),
            close_apps: Vec::new(),
            close_until_end: Vec::new(),
            lower_priority: Vec::new(),
            power_plan: None,
            overlay_preset: None,
            fps_cap: None,
            driver_cap: false,
            fan_set: None,
        }
    }
}

impl Profile {
    pub fn for_game(exe: &str) -> Self {
        Self { game_exe: exe.to_ascii_lowercase(), ..Self::default() }
    }

    pub fn is_default(&self) -> bool {
        self.game_exe == DEFAULT_KEY
    }

    /// Nothing to do: no point applying or storing it.
    pub fn is_empty(&self) -> bool {
        self.close_apps.is_empty()
            && self.close_until_end.is_empty()
            && self.lower_priority.is_empty()
            && self.power_plan.is_none()
            && self.overlay_preset.is_none()
            && self.fps_cap.is_none()
            && self.fan_set.is_none()
    }

    /// Repairs hand-edited or older profiles: trimmed `.exe` names, no duplicates, the game never in its own lists,
    /// a sane cap and a well-formed GUID.
    pub fn sanitized(mut self) -> Self {
        self.game_exe = self.game_exe.trim().to_ascii_lowercase();
        if self.game_exe.is_empty() {
            self.game_exe = DEFAULT_KEY.into();
        }
        let game = self.game_exe.clone();
        let clean = |list: Vec<String>| -> Vec<String> {
            let mut seen = std::collections::HashSet::new();
            list.into_iter()
                .map(|n| n.trim().to_owned())
                .filter(|n| !n.is_empty())
                .map(|n| if n.to_ascii_lowercase().ends_with(".exe") { n } else { format!("{n}.exe") })
                .filter(|n| !n.eq_ignore_ascii_case(&game) && seen.insert(n.to_ascii_lowercase()))
                .collect()
        };
        self.close_apps = clean(self.close_apps);
        self.close_until_end = clean(self.close_until_end);
        self.lower_priority = clean(self.lower_priority);
        // An app is either closed for good or until the game ends, not both.
        let until: Vec<String> = self.close_until_end.iter().map(|n| n.to_ascii_lowercase()).collect();
        self.close_apps.retain(|n| !until.contains(&n.to_ascii_lowercase()));
        self.fps_cap = self.fps_cap.filter(|c| (20..=1000).contains(c));
        // A driver cap needs a number, and a game: the default profile has no executable to attach it to.
        self.driver_cap = self.driver_cap && self.fps_cap.is_some() && !self.is_default();
        self.power_plan = self.power_plan.filter(|g| is_guid(g));
        self.fan_set = self.fan_set.map(|n| n.trim().chars().take(40).collect()).filter(|n: &String| !n.is_empty());
        self
    }
}

fn is_guid(s: &str) -> bool {
    let parts: Vec<&str> = s.split('-').collect();
    parts.len() == 5
        && [8, 4, 4, 4, 12].iter().zip(&parts).all(|(n, p)| p.len() == *n && p.chars().all(|c| c.is_ascii_hexdigit()))
}

/// Reminds the user of the cap they planned when the game isn't sticking to it. Quiet while it is, and while
/// there isn't enough data to tell.
pub fn cap_reminder(planned: Option<u32>, detected: Option<f32>, avg_fps: Option<f32>) -> Option<String> {
    let planned = planned? as f32;
    match (detected, avg_fps) {
        (Some(d), _) if (d - planned).abs() > planned * 0.03 => Some(format!(
            "Your profile plans a {planned:.0} FPS cap, but the game is capped at {d:.0}. Check the in-game limit."
        )),
        (None, Some(f)) if f > planned * 1.05 => Some(format!(
            "Your profile plans a {planned:.0} FPS cap, but the game is running at {f:.0} FPS. Is the limit set?"
        )),
        _ => None,
    }
}

/// The game's own profile, else the default one, else nothing.
pub fn resolve<'a>(game_exe: &str, profiles: &'a [Profile]) -> Option<&'a Profile> {
    let exe = game_exe.to_ascii_lowercase();
    profiles.iter().find(|p| p.game_exe == exe).or_else(|| profiles.iter().find(|p| p.is_default()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes() {
        let p = Profile {
            game_exe: " CS2.exe ".into(),
            close_apps: vec![
                "Spotify".into(),
                "spotify.exe".into(),
                "OneDrive.exe".into(),
                "cs2.exe".into(),
                " ".into(),
            ],
            close_until_end: vec!["onedrive.exe".into()],
            lower_priority: vec!["chrome".into()],
            power_plan: Some("8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c".into()),
            overlay_preset: None,
            fps_cap: Some(5000),
            driver_cap: true,
            fan_set: Some("  ".into()),
        }
        .sanitized();
        assert!(!p.driver_cap, "no cap, no driver cap");
        assert_eq!(p.game_exe, "cs2.exe");
        assert_eq!(p.close_apps, vec!["Spotify.exe".to_owned()], "duplicates, the game and until-end apps removed");
        assert_eq!(p.lower_priority, vec!["chrome.exe".to_owned()]);
        assert!(p.power_plan.is_some());
        assert_eq!(p.fps_cap, None);
        assert_eq!(p.fan_set, None);
        assert_eq!(
            Profile { power_plan: Some("not-a-guid".into()), ..Profile::default() }.sanitized().power_plan,
            None
        );
    }

    #[test]
    fn cap_reminder_only_when_the_game_ignores_it() {
        assert_eq!(cap_reminder(None, Some(300.0), Some(300.0)), None);
        assert_eq!(cap_reminder(Some(237), Some(237.0), Some(236.0)), None);
        assert!(cap_reminder(Some(237), Some(300.0), Some(299.0)).unwrap().contains("capped at 300"));
        assert!(cap_reminder(Some(237), None, Some(290.0)).unwrap().contains("running at 290 FPS"));
        assert_eq!(cap_reminder(Some(237), None, Some(180.0)), None, "below the cap: nothing to remind");
        assert_eq!(cap_reminder(Some(237), None, None), None);
    }

    #[test]
    fn resolves_game_then_default() {
        let profiles = vec![
            Profile { fps_cap: Some(144), ..Profile::default() },
            Profile { fps_cap: Some(237), ..Profile::for_game("cs2.exe") },
        ];
        assert_eq!(resolve("CS2.exe", &profiles).unwrap().fps_cap, Some(237));
        assert_eq!(resolve("r5apex.exe", &profiles).unwrap().fps_cap, Some(144));
        assert!(resolve("x.exe", &[]).is_none());
        assert!(Profile::default().is_empty());
    }
}
