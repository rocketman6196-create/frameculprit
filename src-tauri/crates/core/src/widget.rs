//! What the Xbox Game Bar widget shows, written by FrameCulprit into the widget's own LocalState folder once a
//! second while a game runs. The widget is a sandboxed UWP app; its LocalState is the one place both can reach
//! without loosening any security. Values are pre-formatted so the widget only displays text.

use serde::Serialize;

use crate::model::{CaptureState, PingState, Snapshot};
use crate::settings::TempUnit;

/// Bumped when the format changes; the widget ignores files it doesn't understand.
pub const FEED_VERSION: u32 = 1;
pub const FEED_FILE: &str = "frameculprit.json";
/// Package names the widget may have (local development, and the name the Store assigns), matched against the
/// part of `%LOCALAPPDATA%\Packages\<family name>` before the underscore.
pub const PACKAGE_NAMES: [&str; 2] = ["FrameCulprit.GameBarWidget", "FrameCulpritGameBarWidget"];

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WidgetFeed {
    pub v: u32,
    /// Unix ms; the widget treats a feed older than a few seconds as "FrameCulprit isn't running".
    pub t_ms: f64,
    pub game: Option<String>,
    /// "238" or "—".
    pub fps: String,
    pub low1: String,
    pub low01: String,
    pub frame_ms: String,
    /// Why there are no frame numbers, when there aren't.
    pub note: Option<String>,
    pub cpu: String,
    pub gpu: String,
    pub ram: String,
    pub ping: String,
    /// The newest alert's title, while it shows.
    pub alert: Option<String>,
}

const DASH: &str = "\u{2014}";

fn num(v: Option<f32>) -> String {
    v.filter(|v| v.is_finite()).map_or(DASH.into(), |v| format!("{v:.0}"))
}

fn temp(c: Option<f32>, unit: TempUnit) -> String {
    match (c.filter(|c| c.is_finite()), unit) {
        (Some(c), TempUnit::C) => format!("{c:.0}\u{b0}"),
        (Some(c), TempUnit::F) => format!("{:.0}\u{b0}", c * 9.0 / 5.0 + 32.0),
        (None, _) => DASH.into(),
    }
}

impl WidgetFeed {
    pub fn from_snapshot(s: &Snapshot, unit: TempUnit) -> Self {
        let f = &s.frames;
        let live = f.state == CaptureState::Capturing;
        let note = match f.state {
            _ if s.game.is_none() => Some("No game running".into()),
            CaptureState::Capturing => f
                .rendered_fps
                .zip(f.generated_fps)
                .filter(|(_, generated)| *generated >= 0.5)
                .map(|(rendered, generated)| format!("{rendered:.0} rendered + {generated:.0} generated")),
            CaptureState::NeedsPermission => Some("Frame timing needs permission in FrameCulprit".into()),
            CaptureState::Paused => Some("Waiting for frames".into()),
            _ => Some("Starting frame timing\u{2026}".into()),
        };
        Self {
            v: FEED_VERSION,
            t_ms: s.t_ms,
            game: s.game.as_ref().map(|g| g.name.clone()),
            fps: if live { num(f.avg_fps) } else { DASH.into() },
            low1: if live { num(f.low1_fps) } else { DASH.into() },
            low01: if live { num(f.low01_fps) } else { DASH.into() },
            frame_ms: f.frame_time_ms.filter(|_| live).map_or(DASH.into(), |v| format!("{v:.1}")),
            note,
            cpu: temp(s.cpu.temp_c.value, unit),
            gpu: temp(s.gpu.as_ref().and_then(|g| g.temp_c.value), unit),
            ram: format!("{:.0}%", s.ram.used_pct),
            ping: match (s.net.ping.state, s.net.ping.ping_ms) {
                (PingState::Running, Some(ms)) => format!("{ms:.0} ms"),
                _ => DASH.into(),
            },
            alert: s.alerts.first().map(|a| a.title.clone()),
        }
    }
}

/// Whether a folder in `%LOCALAPPDATA%\Packages` belongs to the FrameCulprit widget.
pub fn is_widget_package(dir_name: &str) -> bool {
    let name = dir_name.split('_').next().unwrap_or("");
    PACKAGE_NAMES.iter().any(|n| {
        name.eq_ignore_ascii_case(n) || name.to_ascii_lowercase().ends_with(&format!(".{}", n.to_ascii_lowercase()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::games::GameSource;
    use crate::model::{GameView, Reading};

    #[test]
    fn formats_what_the_widget_shows() {
        let mut s = crate::snapshot::SnapshotBuilder::default().build(&Default::default(), &Default::default());
        let off = WidgetFeed::from_snapshot(&s, TempUnit::C);
        assert_eq!((off.game, off.note.as_deref(), off.fps.as_str()), (None, Some("No game running"), "\u{2014}"));

        s.game = Some(GameView {
            name: "CS2".into(),
            exe: "cs2.exe".into(),
            pid: 1,
            detected_at_ms: 0.0,
            source: GameSource::Known,
        });
        s.frames.state = CaptureState::Capturing;
        s.frames.avg_fps = Some(237.6);
        s.frames.low1_fps = Some(181.2);
        s.cpu.temp_c = Reading::of(71.4);
        let w = WidgetFeed::from_snapshot(&s, TempUnit::F);
        assert_eq!((w.fps.as_str(), w.low1.as_str(), w.low01.as_str()), ("238", "181", "\u{2014}"));
        assert_eq!(w.cpu, "161\u{b0}");
        assert_eq!(w.note, None);
        let json = serde_json::to_string(&w).unwrap();
        assert!(json.contains(r#""v":1"#) && json.contains(r#""low1":"181""#));
    }

    #[test]
    fn recognises_the_widget_package_folder() {
        assert!(is_widget_package("FrameCulprit.GameBarWidget_8wekyb3d8bbwe"));
        assert!(is_widget_package("12345RocketMan.FrameCulpritGameBarWidget_abcd1234"));
        assert!(!is_widget_package("Microsoft.XboxGamingOverlay_8wekyb3d8bbwe"));
        assert!(!is_widget_package("EvilFrameCulpritGameBarWidget_x"));
    }
}
