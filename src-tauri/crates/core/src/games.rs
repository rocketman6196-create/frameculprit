//! Game detection: a built-in list, the user's own list, and a heuristic fallback.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum GameSource {
    /// On FrameCulprit's built-in list.
    Known,
    /// On the user's own list.
    Custom,
    /// Not on any list, but full-screen with heavy GPU use.
    Heuristic,
}

/// A user-added game (Settings → Games).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CustomGame {
    /// Process name, e.g. "MyGame-Win64-Shipping.exe".
    pub exe: String,
    pub name: String,
}

/// The foreground window's process, as seen by the collector.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Foreground {
    pub pid: u32,
    pub create_time: i64,
    pub exe: String,
    /// The window covers its whole monitor (exclusive or borderless full screen).
    pub covers_monitor: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetectedGame {
    pub pid: u32,
    pub create_time: i64,
    pub exe: String,
    pub name: String,
    pub source: GameSource,
}

/// The heuristic only fires for apps that look like a game for this many consecutive seconds.
pub const HEURISTIC_TICKS: u32 = 5;
pub const HEURISTIC_GPU_PCT: f32 = 60.0;

/// Apps that can be full-screen with a busy GPU but aren't games.
const NOT_GAMES: &[&str] = &[
    "explorer.exe",
    "dwm.exe",
    "frameculprit.exe",
    // Its name until 1.1.0.
    "hitchwise.exe",
    "msedgewebview2.exe",
    "chrome.exe",
    "msedge.exe",
    "firefox.exe",
    "brave.exe",
    "opera.exe",
    "vivaldi.exe",
    "vlc.exe",
    "mpc-hc64.exe",
    "mpv.exe",
    "potplayermini64.exe",
    "obs64.exe",
    "discord.exe",
    "steam.exe",
    "steamwebhelper.exe",
    "epicgameslauncher.exe",
    "battle.net.exe",
    "riotclientservices.exe",
    "riotclientux.exe",
    "code.exe",
    "cursor.exe",
    "devenv.exe",
    "blender.exe",
    "resolve.exe",
    "premiere pro.exe",
    "afterfx.exe",
    "photoshop.exe",
    "applicationframehost.exe",
    "lockapp.exe",
    "searchhost.exe",
    "shellexperiencehost.exe",
    "startmenuexperiencehost.exe",
];

pub struct GameDetector {
    known: HashMap<String, String>,
    custom: HashMap<String, String>,
    current: Option<DetectedGame>,
    candidate: Option<(u32, i64, u32)>,
}

impl Default for GameDetector {
    fn default() -> Self {
        Self::new(&[])
    }
}

impl GameDetector {
    pub fn new(custom: &[CustomGame]) -> Self {
        let known: HashMap<String, String> =
            serde_json::from_str::<HashMap<String, String>>(include_str!("../data/known_games.json"))
                .unwrap_or_default()
                .into_iter()
                .filter(|(k, _)| !k.starts_with('_'))
                .collect();
        let mut d = Self { known, custom: HashMap::new(), current: None, candidate: None };
        d.set_custom(custom);
        d
    }

    pub fn set_custom(&mut self, custom: &[CustomGame]) {
        self.custom = custom
            .iter()
            .filter(|g| !g.exe.trim().is_empty())
            .map(|g| (g.exe.trim().to_ascii_lowercase(), g.name.trim().to_owned()))
            .collect();
    }

    pub fn current(&self) -> Option<&DetectedGame> {
        self.current.as_ref()
    }

    /// One tick (about once per second). `alive` says whether a (pid, create time) process still exists.
    pub fn tick(
        &mut self,
        fg: Option<&Foreground>,
        gpu_load_pct: Option<f32>,
        alive: impl Fn(u32, i64) -> bool,
    ) -> Option<&DetectedGame> {
        // A detected game stays detected until it exits, even while the user alt-tabs away.
        if let Some(g) = &self.current {
            if alive(g.pid, g.create_time) {
                return self.current.as_ref();
            }
            self.current = None;
        }

        let Some(fg) = fg else {
            self.candidate = None;
            return None;
        };
        let exe = fg.exe.to_ascii_lowercase();

        let listed = self
            .custom
            .get(&exe)
            .map(|n| (n.clone(), GameSource::Custom))
            .or_else(|| self.known.get(&exe).map(|n| (n.clone(), GameSource::Known)));
        if let Some((name, source)) = listed {
            self.candidate = None;
            self.current =
                Some(DetectedGame { pid: fg.pid, create_time: fg.create_time, exe: fg.exe.clone(), name, source });
            return self.current.as_ref();
        }

        let looks_like_game = fg.covers_monitor
            && gpu_load_pct.is_some_and(|g| g >= HEURISTIC_GPU_PCT)
            && !NOT_GAMES.contains(&exe.as_str());
        if !looks_like_game {
            self.candidate = None;
            return None;
        }

        let ticks = match self.candidate {
            Some((pid, created, n)) if pid == fg.pid && created == fg.create_time => n + 1,
            _ => 1,
        };
        self.candidate = Some((fg.pid, fg.create_time, ticks));
        if ticks >= HEURISTIC_TICKS {
            self.candidate = None;
            self.current = Some(DetectedGame {
                pid: fg.pid,
                create_time: fg.create_time,
                exe: fg.exe.clone(),
                name: display_name_from_exe(&fg.exe),
                source: GameSource::Heuristic,
            });
        }
        self.current.as_ref()
    }
}

/// "HorizonZeroDawn-Win64-Shipping.exe" -> "HorizonZeroDawn".
pub fn display_name_from_exe(exe: &str) -> String {
    let stem = exe.rsplit(['\\', '/']).next().unwrap_or(exe);
    let stem = stem.strip_suffix(".exe").or_else(|| stem.strip_suffix(".EXE")).unwrap_or(stem);
    let mut name = stem.to_owned();
    for suffix in ["-Win64-Shipping", "-WinGDK-Shipping", "_x64", "_dx12", "_dx11", "_vulkan", "-Win64"] {
        if name.to_ascii_lowercase().ends_with(&suffix.to_ascii_lowercase()) {
            name.truncate(name.len() - suffix.len());
        }
    }
    if name.is_empty() { stem.to_owned() } else { name }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fg(pid: u32, exe: &str, covers: bool) -> Foreground {
        Foreground { pid, create_time: 100, exe: exe.into(), covers_monitor: covers }
    }

    #[test]
    fn known_games_are_detected_immediately() {
        let mut d = GameDetector::default();
        let g = d.tick(Some(&fg(1, "cs2.exe", false)), None, |_, _| true).unwrap();
        assert_eq!(g.name, "Counter-Strike 2");
        assert_eq!(g.source, GameSource::Known);
    }

    #[test]
    fn valorant_is_matched_on_the_game_process_not_the_launcher() {
        let mut d = GameDetector::default();
        assert!(d.tick(Some(&fg(1, "VALORANT.exe", false)), Some(10.0), |_, _| true).is_none());
        let g = d.tick(Some(&fg(2, "VALORANT-Win64-Shipping.exe", true)), None, |_, _| true).unwrap();
        assert_eq!(g.name, "VALORANT");
    }

    #[test]
    fn custom_games_win_over_known_names() {
        let mut d = GameDetector::new(&[CustomGame { exe: "CS2.exe".into(), name: "CS2 (practice)".into() }]);
        let g = d.tick(Some(&fg(1, "cs2.exe", false)), None, |_, _| true).unwrap();
        assert_eq!(g.name, "CS2 (practice)");
        assert_eq!(g.source, GameSource::Custom);
    }

    #[test]
    fn heuristic_needs_five_seconds_of_fullscreen_gpu_load() {
        let mut d = GameDetector::default();
        let f = fg(7, "SomeIndie-Win64-Shipping.exe", true);
        for _ in 0..HEURISTIC_TICKS - 1 {
            assert!(d.tick(Some(&f), Some(80.0), |_, _| true).is_none());
        }
        let g = d.tick(Some(&f), Some(80.0), |_, _| true).unwrap();
        assert_eq!(g.source, GameSource::Heuristic);
        assert_eq!(g.name, "SomeIndie");
    }

    #[test]
    fn heuristic_resets_when_conditions_break() {
        let mut d = GameDetector::default();
        let f = fg(7, "indie.exe", true);
        for _ in 0..4 {
            d.tick(Some(&f), Some(80.0), |_, _| true);
        }
        assert!(d.tick(Some(&f), Some(30.0), |_, _| true).is_none(), "GPU load dropped");
        for _ in 0..4 {
            assert!(d.tick(Some(&f), Some(80.0), |_, _| true).is_none());
        }
        assert!(d.tick(Some(&f), Some(80.0), |_, _| true).is_some());
    }

    #[test]
    fn browsers_and_windowed_apps_are_never_heuristic_games() {
        let mut d = GameDetector::default();
        for _ in 0..10 {
            assert!(d.tick(Some(&fg(3, "chrome.exe", true)), Some(95.0), |_, _| true).is_none());
            assert!(d.tick(Some(&fg(4, "renderer.exe", false)), Some(95.0), |_, _| true).is_none());
        }
    }

    #[test]
    fn game_stays_detected_while_alt_tabbed_and_clears_on_exit() {
        let mut d = GameDetector::default();
        d.tick(Some(&fg(1, "r5apex.exe", true)), None, |_, _| true);
        assert!(d.tick(Some(&fg(9, "discord.exe", false)), None, |_, _| true).is_some());
        assert!(d.tick(Some(&fg(9, "discord.exe", false)), None, |_, _| false).is_none());
    }

    #[test]
    fn reused_pid_is_not_the_same_game() {
        let mut d = GameDetector::default();
        d.tick(Some(&fg(1, "cs2.exe", true)), None, |_, _| true);
        // Same PID, different creation time: the game exited and Windows reused the PID.
        assert!(d.tick(None, None, |pid, created| pid == 1 && created == 999).is_none());
    }

    #[test]
    fn display_names_drop_engine_suffixes() {
        assert_eq!(display_name_from_exe("Game-Win64-Shipping.exe"), "Game");
        assert_eq!(display_name_from_exe("Engine_dx12.exe"), "Engine");
        assert_eq!(display_name_from_exe("plain.exe"), "plain");
    }
}
