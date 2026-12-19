//! In-game alerts: a short flash in the overlay (and, if turned on, a Windows notification) when something starts
//! costing frames: throttling, full VRAM, RAM pressure, a part at its temperature limit, or a ping spike.
//! Built on the bottleneck verdicts and the snapshot, so it adds no measurement of its own. Each alert needs its
//! condition to hold for a few seconds and then stays quiet for a while, so a borderline value can't nag.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::model::{PingState, Snapshot, VerdictKind, VerdictState};
use crate::settings::TempUnit;

/// Seconds a temperature or ping condition must hold before it alerts.
pub const HOLD_S: u32 = 5;
/// The same alert can't repeat within this long.
pub const COOLDOWN_MS: f64 = 5.0 * 60.0 * 1000.0;
/// How long an alert stays in the overlay.
pub const SHOW_MS: f64 = 8000.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum AlertKind {
    Throttling,
    VramFull,
    RamPressure,
    CpuHot,
    GpuHot,
    PingSpike,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Alert {
    pub kind: AlertKind,
    /// "GPU at 84 °C".
    pub title: String,
    /// What it means and what to do, one sentence.
    pub body: String,
    /// Unix ms when it fired.
    pub t_ms: f64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct AlertSettings {
    /// Flash alerts in the overlay.
    pub enabled: bool,
    /// Also show a Windows notification (Windows hides them during fullscreen games until you alt-tab).
    pub notify: bool,
    pub throttling: bool,
    pub vram: bool,
    pub ram: bool,
    pub temps: bool,
    pub ping: bool,
    /// Alert when the CPU reaches this many °C; `None` uses 5 °C under its throttle point.
    pub cpu_max_c: Option<u32>,
    /// Alert when the GPU reaches this many °C; `None` uses its throttle point.
    pub gpu_max_c: Option<u32>,
    /// Alert when ping stays at or above this.
    pub ping_max_ms: u32,
}

impl Default for AlertSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            notify: false,
            throttling: true,
            vram: true,
            ram: true,
            temps: true,
            ping: true,
            cpu_max_c: None,
            gpu_max_c: None,
            ping_max_ms: 120,
        }
    }
}

impl AlertSettings {
    pub fn sanitized(mut self) -> Self {
        self.cpu_max_c = self.cpu_max_c.filter(|c| (50..=110).contains(c));
        self.gpu_max_c = self.gpu_max_c.filter(|c| (50..=110).contains(c));
        self.ping_max_ms = self.ping_max_ms.clamp(30, 1000);
        self
    }

    fn wants(&self, k: AlertKind) -> bool {
        self.enabled
            && match k {
                AlertKind::Throttling => self.throttling,
                AlertKind::VramFull => self.vram,
                AlertKind::RamPressure => self.ram,
                AlertKind::CpuHot | AlertKind::GpuHot => self.temps,
                AlertKind::PingSpike => self.ping,
            }
    }
}

/// Decides, once a second, whether a new alert fires.
#[derive(Debug, Default)]
pub struct AlertEngine {
    held: HashMap<AlertKind, u32>,
    last: HashMap<AlertKind, f64>,
    recent: Vec<Alert>,
}

impl AlertEngine {
    /// Feeds one snapshot; returns the alerts that fire now (usually none).
    pub fn tick(&mut self, s: &Snapshot, cfg: &AlertSettings, unit: TempUnit) -> Vec<Alert> {
        self.recent.retain(|a| s.t_ms - a.t_ms < SHOW_MS);
        if s.game.is_none() {
            self.held.clear();
            return Vec::new();
        }
        let verdict = (s.verdict.state == VerdictState::Ready).then_some(s.verdict.kind).flatten();
        let cpu_t = s.cpu.temp_c.value;
        let cpu_max = cfg.cpu_max_c.map_or(s.cpu.throttle_c - 5.0, |c| c as f32);
        let gpu_t = s.gpu.as_ref().and_then(|g| g.temp_c.value);
        let gpu_max = cfg.gpu_max_c.map(|c| c as f32).or(s.gpu.as_ref().map(|g| g.throttle_c));
        let ping = (s.net.ping.state == PingState::Running).then_some(&s.net.ping);
        let ping_ms = ping.and_then(|p| p.ping_ms);
        let loss = ping.and_then(|p| p.loss_pct);

        // (kind, condition, seconds it must hold): verdicts already held for several seconds.
        let checks = [
            (AlertKind::Throttling, verdict == Some(VerdictKind::Throttling), 1),
            (AlertKind::VramFull, verdict == Some(VerdictKind::VramFull), 1),
            (AlertKind::RamPressure, verdict == Some(VerdictKind::RamPressure), 1),
            (AlertKind::CpuHot, cpu_t.is_some_and(|t| t >= cpu_max), HOLD_S),
            (AlertKind::GpuHot, matches!((gpu_t, gpu_max), (Some(t), Some(m)) if t >= m), HOLD_S),
            (
                AlertKind::PingSpike,
                ping_ms.is_some_and(|p| p >= cfg.ping_max_ms as f32) || loss.is_some_and(|l| l >= 5.0),
                HOLD_S,
            ),
        ];

        let mut fired = Vec::new();
        for (kind, on, hold) in checks {
            let held = self.held.entry(kind).or_default();
            *held = if on { *held + 1 } else { 0 };
            let cooled = self.last.get(&kind).is_none_or(|t| s.t_ms - t >= COOLDOWN_MS);
            if *held >= hold && cooled && cfg.wants(kind) {
                let (title, body) = text(kind, s, unit, cfg);
                self.last.insert(kind, s.t_ms);
                fired.push(Alert { kind, title, body, t_ms: s.t_ms });
            }
        }
        self.recent.extend(fired.iter().cloned());
        fired
    }

    /// Alerts to show in the overlay now, newest first.
    pub fn recent(&self) -> Vec<Alert> {
        let mut r = self.recent.clone();
        r.reverse();
        r
    }
}

fn temp(c: f32, unit: TempUnit) -> String {
    match unit {
        TempUnit::C => format!("{c:.0} \u{b0}C"),
        TempUnit::F => format!("{:.0} \u{b0}F", c * 9.0 / 5.0 + 32.0),
    }
}

fn text(kind: AlertKind, s: &Snapshot, unit: TempUnit, cfg: &AlertSettings) -> (String, String) {
    match kind {
        AlertKind::Throttling => (
            "Throttling".into(),
            "A part is holding back its clocks to stay cool or within power. Check fans, airflow and dust.".into(),
        ),
        AlertKind::VramFull => (
            "VRAM full".into(),
            "Graphics memory is full and frames are hitching. Lower texture quality or resolution.".into(),
        ),
        AlertKind::RamPressure => (
            "RAM running out".into(),
            match &s.ram.top_app {
                Some(a) => format!("Windows is paging memory. Closing {} would free the most.", a.name),
                None => "Windows is paging memory. Close apps you aren't using.".into(),
            },
        ),
        AlertKind::CpuHot => (
            format!("CPU at {}", temp(s.cpu.temp_c.value.unwrap_or_default(), unit)),
            "It's close to the point where it slows itself down. Check the cooler and airflow.".into(),
        ),
        AlertKind::GpuHot => (
            format!("GPU at {}", temp(s.gpu.as_ref().and_then(|g| g.temp_c.value).unwrap_or_default(), unit)),
            "It's at its temperature limit, so clocks and FPS may drop. Check fans and airflow.".into(),
        ),
        AlertKind::PingSpike => {
            let p = &s.net.ping;
            let title = match p.ping_ms {
                Some(ms) if ms >= cfg.ping_max_ms as f32 => format!("Ping {ms:.0} ms"),
                _ => format!("Packet loss {:.0}%", p.loss_pct.unwrap_or_default()),
            };
            (title, "Your connection is struggling. Something may be using the network; see the Network card.".into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::games::GameSource;
    use crate::model::{GameView, Reading};

    fn snapshot(t_s: f64) -> Snapshot {
        let mut s = crate::snapshot::SnapshotBuilder::default().build(&Default::default(), &Default::default());
        s.t_ms = t_s * 1000.0;
        s.game = Some(GameView {
            name: "CS2".into(),
            exe: "cs2.exe".into(),
            pid: 1,
            detected_at_ms: 0.0,
            source: GameSource::Known,
        });
        s.cpu.throttle_c = 100.0;
        s
    }

    #[test]
    fn temperature_must_hold_then_cools_down() {
        let mut e = AlertEngine::default();
        let cfg = AlertSettings::default();
        let mut fired = 0;
        for t in 0..10 {
            let mut s = snapshot(t as f64);
            s.cpu.temp_c = Reading::of(96.0);
            fired += e.tick(&s, &cfg, TempUnit::C).len();
            if t == 3 {
                assert_eq!(fired, 0, "not before {HOLD_S} s");
            }
        }
        assert_eq!(fired, 1, "once, then quiet");
        assert_eq!(e.recent()[0].title, "CPU at 96 \u{b0}C");

        // After the cooldown it can fire again.
        let mut s = snapshot(10.0 + COOLDOWN_MS / 1000.0);
        s.cpu.temp_c = Reading::of(96.0);
        assert_eq!(e.tick(&s, &cfg, TempUnit::F)[0].title, "CPU at 205 \u{b0}F");
    }

    #[test]
    fn quiet_without_a_game_or_when_turned_off() {
        let mut e = AlertEngine::default();
        let mut s = snapshot(0.0);
        s.verdict.state = VerdictState::Ready;
        s.verdict.kind = Some(VerdictKind::VramFull);
        let off = AlertSettings { vram: false, ..Default::default() };
        assert!(e.tick(&s, &off, TempUnit::C).is_empty());
        s.game = None;
        assert!(e.tick(&s, &AlertSettings::default(), TempUnit::C).is_empty());
        s.game = snapshot(0.0).game;
        let a = e.tick(&s, &AlertSettings::default(), TempUnit::C);
        assert_eq!(a.len(), 1);
        assert_eq!(a[0].kind, AlertKind::VramFull);
    }

    #[test]
    fn alerts_leave_the_overlay_after_a_few_seconds() {
        let mut e = AlertEngine::default();
        let mut s = snapshot(0.0);
        s.verdict.state = VerdictState::Ready;
        s.verdict.kind = Some(VerdictKind::Throttling);
        e.tick(&s, &AlertSettings::default(), TempUnit::C);
        assert_eq!(e.recent().len(), 1);
        let later = snapshot(SHOW_MS / 1000.0 + 1.0);
        e.tick(&later, &AlertSettings::default(), TempUnit::C);
        assert!(e.recent().is_empty());
    }

    #[test]
    fn thresholds_are_kept_sane() {
        let s = AlertSettings { cpu_max_c: Some(20), gpu_max_c: Some(85), ping_max_ms: 5, ..Default::default() }
            .sanitized();
        assert_eq!((s.cpu_max_c, s.gpu_max_c, s.ping_max_ms), (None, Some(85), 30));
    }
}
