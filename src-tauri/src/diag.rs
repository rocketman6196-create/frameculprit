//! "Copy diagnostics": the facts a bug report needs, without the user's name or home folder.

use frameculprit_core::diagnostics::{self, DiagInfo};
use frameculprit_core::model::SensorsState;

use crate::win::{devices, registry};
use crate::{AppState, collector};

const CURRENT_VERSION: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";

/// "Windows 11 24H2 (build 26100.2314)", or "unknown".
pub fn windows_text() -> String {
    let build = registry::hklm_string(CURRENT_VERSION, "CurrentBuild").and_then(|b| b.parse().ok());
    let ubr = registry::hklm_dword(CURRENT_VERSION, "UBR");
    let display = registry::hklm_string(CURRENT_VERSION, "DisplayVersion");
    diagnostics::windows_name(build, ubr, display.as_deref())
}

fn tuning_text(t: &frameculprit_core::tuning::TuningStatus) -> String {
    match (t.enabled, t.custom) {
        (false, _) => "off".into(),
        (true, false) => "on, stock".into(),
        (true, true) => format!("on: {}{}", t.applied_gpu.describe(), if t.fans_on { ", fans controlled" } else { "" }),
    }
}

/// What this PC supports, for beta reports from hardware and Windows versions FrameCulprit wasn't tested on.
fn features(t: &frameculprit_core::tuning::TuningStatus) -> Vec<String> {
    use windows_capture::graphics_capture_api::GraphicsCaptureApi as Api;
    let yes_no = |r: Result<bool, _>| if r.unwrap_or(false) { "yes" } else { "no" };
    let mut lines = vec![format!(
        "Clips: capture {}, hide border {}, hide cursor {}, update interval {}",
        yes_no(Api::is_supported()),
        yes_no(Api::is_border_settings_supported()),
        yes_no(Api::is_cursor_settings_supported()),
        yes_no(Api::is_minimum_update_interval_supported()),
    )];
    if t.enabled {
        let gpu = match &t.gpu {
            Some(g) => format!(
                "{} (power {}-{} W{})",
                g.name,
                g.caps.power_min_w,
                g.caps.power_max_w,
                if g.caps.offsets { ", clock offsets" } else { ", no clock offsets" }
            ),
            None => "no NVIDIA card".into(),
        };
        let groups = |grp| t.fans.iter().filter(|f| f.group == grp).count();
        use frameculprit_core::tuning::FanGroup;
        lines.push(format!(
            "Tuning can control: {gpu}; fans: {} graphics card, {} motherboard, {} other{}",
            groups(FanGroup::Gpu),
            groups(FanGroup::Motherboard),
            groups(FanGroup::Other),
            t.message.as_deref().map(|m| format!(" ({m})")).unwrap_or_default()
        ));
    }
    lines
}

pub fn collect(state: &AppState) -> String {
    let snapshot = collector::latest(state);
    let env = snapshot.as_ref().map(|s| &s.env);
    let info = DiagInfo {
        version: env!("CARGO_PKG_VERSION").into(),
        windows: windows_text(),
        cpu: registry::cpu_name(),
        gpus: devices::gpus().into_iter().map(|g| (g.name, g.driver_version)).collect(),
        ram_gb: snapshot.as_ref().map(|s| s.ram.total_mb as f32 / 1024.0),
        admin: env.is_some_and(|e| e.is_admin),
        pawn_io: registry::pawn_io_version(),
        driver_disabled: env.is_some_and(|e| e.driver_disabled),
        sensors: match env.map(|e| e.sensors) {
            Some(SensorsState::Running) => "running",
            Some(SensorsState::Starting) => "starting",
            Some(SensorsState::Restarting) => "restarting",
            Some(SensorsState::Unavailable) => "unavailable",
            None => "unknown",
        }
        .into(),
        frame_capture: env.is_some_and(|e| e.frame_capture_allowed),
        game: snapshot.as_ref().and_then(|s| s.game.as_ref()).map(|g| g.name.clone()),
        tuning: tuning_text(&state.tuning.status()),
        features: features(&state.tuning.status()),
        last_crash: crate::logging::latest_crash(),
    };
    let home = std::env::var("USERPROFILE").ok();
    let user = std::env::var("USERNAME").ok();
    diagnostics::scrub(&diagnostics::format(&info), home.as_deref(), user.as_deref())
}
