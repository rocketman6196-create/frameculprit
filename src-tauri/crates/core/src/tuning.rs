//! Tuning: fan curves, and the graphics card's power limit and clock offsets. Off until the user turns it on,
//! written only through official interfaces (NVIDIA's NVML, LibreHardwareMonitor's fan controllers) by the sensor
//! sidecar, and active only while FrameCulprit runs: the sidecar puts everything back to stock when FrameCulprit
//! closes, crashes or stops answering.
//!
//! This module holds the rules: what a curve asks for at a temperature, the 15 s "Keep these settings?" countdown,
//! and when settings may be applied at start (only after they have survived a session).

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Seconds to answer "Keep these settings?" before FrameCulprit reverts.
pub const KEEP_S: u32 = 15;
pub const MIN_POINTS: usize = 2;
pub const MAX_POINTS: usize = 8;
/// A fan only slows down once the temperature is this far below where it sped up.
pub const HYSTERESIS_C: f32 = 3.0;
/// The most a fan slows down per second, so it never pulses.
pub const STEP_DOWN_PCT: f32 = 4.0;
/// FrameCulprit's own offset limits, on top of the card's: wider ranges are for people who know they want them.
pub const CORE_OFFSET_RANGE: (i32, i32) = (-500, 300);
pub const MEM_OFFSET_RANGE: (i32, i32) = (-1000, 2000);
/// Changed settings that ran this long and ended without a crash or driver reset have survived a session.
pub const PROVEN_AFTER_MS: f64 = 5.0 * 60_000.0;
pub const DEFAULT_SET: &str = "My fans";

/// What a fan curve follows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum TempSource {
    Cpu,
    Gpu,
    GpuHotspot,
    /// Whichever of CPU and GPU is hotter: for case fans that cool both.
    Hottest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum FanMode {
    /// The motherboard or graphics driver decides, as without FrameCulprit.
    Auto,
    Fixed,
    Curve,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CurvePoint {
    pub temp_c: i32,
    pub pct: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct FanSetting {
    /// The sidecar's id for the fan: `nvml/0` for an NVIDIA card's fans, or a LibreHardwareMonitor control.
    pub fan_id: String,
    pub mode: FanMode,
    pub fixed_pct: u32,
    pub source: TempSource,
    /// Temperature → speed, sorted by temperature.
    pub points: Vec<CurvePoint>,
    /// Never slower than this, whatever the curve says.
    pub min_pct: u32,
    /// At or above this (in the source's temperature) the fan runs at 100%, in Fixed mode too.
    pub critical_c: i32,
}

impl Default for FanSetting {
    fn default() -> Self {
        Self::new("", TempSource::Cpu)
    }
}

impl FanSetting {
    /// A fan with a gentle curve on `source`, still in Auto until the user picks a mode.
    pub fn new(fan_id: &str, source: TempSource) -> Self {
        Self {
            fan_id: fan_id.to_owned(),
            mode: FanMode::Auto,
            fixed_pct: 50,
            source,
            points: default_curve(source),
            min_pct: 25,
            critical_c: default_critical(source),
        }
    }

    fn sanitized(mut self) -> Self {
        self.fan_id = self.fan_id.trim().to_owned();
        self.fixed_pct = self.fixed_pct.min(100);
        self.min_pct = self.min_pct.min(100);
        self.critical_c = self.critical_c.clamp(50, 110);
        let mut points: Vec<CurvePoint> =
            self.points.iter().map(|p| CurvePoint { temp_c: p.temp_c.clamp(0, 110), pct: p.pct.min(100) }).collect();
        points.sort_by_key(|p| p.temp_c);
        points.dedup_by_key(|p| p.temp_c);
        // Hotter never means slower.
        for i in 1..points.len() {
            points[i].pct = points[i].pct.max(points[i - 1].pct);
        }
        points.truncate(MAX_POINTS);
        self.points = if points.len() < MIN_POINTS { default_curve(self.source) } else { points };
        self
    }
}

pub fn default_curve(source: TempSource) -> Vec<CurvePoint> {
    let p = |temp_c, pct| CurvePoint { temp_c, pct };
    match source {
        TempSource::Gpu => vec![p(40, 30), p(60, 45), p(70, 60), p(78, 80), p(83, 100)],
        TempSource::GpuHotspot => vec![p(50, 30), p(70, 45), p(80, 60), p(90, 80), p(95, 100)],
        TempSource::Cpu | TempSource::Hottest => vec![p(40, 30), p(60, 45), p(72, 65), p(82, 85), p(88, 100)],
    }
}

pub fn default_critical(source: TempSource) -> i32 {
    match source {
        TempSource::Gpu => 85,
        TempSource::GpuHotspot => 100,
        TempSource::Cpu | TempSource::Hottest => 90,
    }
}

/// A named group of fan settings. A game's profile can switch to another set while it runs.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct FanSet {
    pub name: String,
    pub fans: Vec<FanSetting>,
}

impl FanSet {
    pub fn setting(&self, fan_id: &str) -> Option<&FanSetting> {
        self.fans.iter().find(|f| f.fan_id == fan_id)
    }
}

/// The graphics card's power limit and clock offsets. `None`/0 is stock.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct GpuTune {
    pub power_limit_w: Option<u32>,
    pub core_offset_mhz: i32,
    pub mem_offset_mhz: i32,
}

/// An offset kept inside a range, or 0 (stock) when the range is upside down.
fn within(mhz: i32, min: i32, max: i32) -> i32 {
    if min > max { 0 } else { mhz.clamp(min, max) }
}

impl GpuTune {
    pub fn is_stock(&self) -> bool {
        self.power_limit_w.is_none() && self.core_offset_mhz == 0 && self.mem_offset_mhz == 0
    }

    /// Within the card's limits and FrameCulprit's own; a power limit equal to the default is stock.
    pub fn clamped(self, caps: &GpuCaps) -> Self {
        // The card's ranges come from the driver. One that makes no sense (its minimum above its maximum) means
        // that value stays stock; `clamp` would panic on it.
        let power_limit_w = self
            .power_limit_w
            .filter(|_| caps.power_max_w > 0 && caps.power_min_w <= caps.power_max_w)
            .map(|w| w.clamp(caps.power_min_w, caps.power_max_w))
            .filter(|w| *w != caps.power_default_w);
        let (core_offset_mhz, mem_offset_mhz) = if caps.offsets {
            (
                within(
                    self.core_offset_mhz,
                    caps.core_min_mhz.max(CORE_OFFSET_RANGE.0),
                    caps.core_max_mhz.min(CORE_OFFSET_RANGE.1),
                ),
                within(
                    self.mem_offset_mhz,
                    caps.mem_min_mhz.max(MEM_OFFSET_RANGE.0),
                    caps.mem_max_mhz.min(MEM_OFFSET_RANGE.1),
                ),
            )
        } else {
            (0, 0)
        };
        Self { power_limit_w, core_offset_mhz, mem_offset_mhz }
    }

    /// "+100 MHz core, +500 MHz memory, 150 W".
    pub fn describe(&self) -> String {
        let mut parts = Vec::new();
        if self.core_offset_mhz != 0 {
            parts.push(format!("{:+} MHz core", self.core_offset_mhz));
        }
        if self.mem_offset_mhz != 0 {
            parts.push(format!("{:+} MHz memory", self.mem_offset_mhz));
        }
        if let Some(w) = self.power_limit_w {
            parts.push(format!("{w} W power limit"));
        }
        if parts.is_empty() { "stock".into() } else { parts.join(", ") }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct TuningSettings {
    /// The user turned tuning on. Off by default; nothing is written while it's off.
    pub enabled: bool,
    /// Apply the saved settings when FrameCulprit starts, once they have survived a session.
    pub apply_at_start: bool,
    /// The saved settings ran a whole session without a crash or a graphics driver reset.
    pub proven: bool,
    /// The graphics card settings the user kept.
    pub gpu: GpuTune,
    /// The card they were made for; they're never applied to a different one.
    pub gpu_name: Option<String>,
    /// FrameCulprit controls the fans (with the set below). Off is every fan on Auto.
    pub fans_on: bool,
    pub fan_sets: Vec<FanSet>,
    /// The set used when the game's profile doesn't pick one.
    pub fan_set: String,
}

impl Default for TuningSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            apply_at_start: false,
            proven: false,
            gpu: GpuTune::default(),
            gpu_name: None,
            fans_on: false,
            fan_sets: vec![FanSet { name: DEFAULT_SET.into(), fans: Vec::new() }],
            fan_set: DEFAULT_SET.into(),
        }
    }
}

impl TuningSettings {
    pub fn sanitized(mut self) -> Self {
        self.gpu.core_offset_mhz = self.gpu.core_offset_mhz.clamp(CORE_OFFSET_RANGE.0, CORE_OFFSET_RANGE.1);
        self.gpu.mem_offset_mhz = self.gpu.mem_offset_mhz.clamp(MEM_OFFSET_RANGE.0, MEM_OFFSET_RANGE.1);
        self.gpu.power_limit_w = self.gpu.power_limit_w.filter(|w| (10..=1500).contains(w));
        let mut seen = std::collections::HashSet::new();
        self.fan_sets = std::mem::take(&mut self.fan_sets)
            .into_iter()
            .map(|mut s| {
                s.name = s.name.trim().chars().take(40).collect();
                s
            })
            .filter(|s| !s.name.is_empty() && seen.insert(s.name.to_lowercase()))
            .map(|mut s| {
                let mut ids = std::collections::HashSet::new();
                s.fans = s
                    .fans
                    .into_iter()
                    .map(FanSetting::sanitized)
                    .filter(|f| !f.fan_id.is_empty() && ids.insert(f.fan_id.clone()))
                    .collect();
                s
            })
            .collect();
        if self.fan_sets.is_empty() {
            self.fan_sets.push(FanSet { name: DEFAULT_SET.into(), fans: Vec::new() });
        }
        if !self.fan_sets.iter().any(|s| s.name == self.fan_set) {
            self.fan_set = self.fan_sets[0].name.clone();
        }
        self
    }

    pub fn set(&self, name: &str) -> Option<&FanSet> {
        self.fan_sets.iter().find(|s| s.name == name)
    }

    /// Nothing to undo: stock clocks and power, and every fan on Auto.
    pub fn is_stock(&self) -> bool {
        self.gpu.is_stock() && !self.fans_on
    }
}

// ---------- Fan curves ----------

/// The temperatures a curve can follow, from the latest sensor sample.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Temps {
    pub cpu: Option<f32>,
    pub gpu: Option<f32>,
    pub gpu_hotspot: Option<f32>,
}

impl Temps {
    pub fn get(&self, source: TempSource) -> Option<f32> {
        match source {
            TempSource::Cpu => self.cpu,
            TempSource::Gpu => self.gpu,
            TempSource::GpuHotspot => self.gpu_hotspot,
            TempSource::Hottest => match (self.cpu, self.gpu) {
                (Some(c), Some(g)) => Some(c.max(g)),
                (c, g) => c.or(g),
            },
        }
    }
}

/// Linear between points, flat beyond the ends.
pub fn curve_pct(points: &[CurvePoint], temp_c: f32) -> f32 {
    let (Some(first), Some(last)) = (points.first(), points.last()) else { return 100.0 };
    if temp_c <= first.temp_c as f32 {
        return first.pct as f32;
    }
    if temp_c >= last.temp_c as f32 {
        return last.pct as f32;
    }
    for w in points.windows(2) {
        let (a, b) = (w[0], w[1]);
        if temp_c <= b.temp_c as f32 {
            let span = (b.temp_c - a.temp_c) as f32;
            let t = if span > 0.0 { (temp_c - a.temp_c as f32) / span } else { 1.0 };
            return a.pct as f32 + t * (b.pct as f32 - a.pct as f32);
        }
    }
    last.pct as f32
}

/// What one fan should do now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FanTarget {
    Auto,
    Pct(u32),
}

/// Remembers each fan's last speed, for hysteresis and the gentle slow-down.
#[derive(Debug, Default)]
pub struct FanEngine {
    last: HashMap<String, f32>,
}

impl FanEngine {
    pub fn target(&mut self, s: &FanSetting, temps: &Temps) -> FanTarget {
        let temp = temps.get(s.source);
        let critical = temp.is_some_and(|t| t >= s.critical_c as f32);
        let pct = match s.mode {
            FanMode::Auto => None,
            _ if critical => Some(100.0),
            // No temperature to watch: the motherboard or driver has its own sensors, so hand the fan back. That
            // goes for a fixed speed too, which would otherwise run with nothing able to trip its critical limit.
            FanMode::Fixed => temp.map(|_| s.fixed_pct as f32),
            FanMode::Curve => temp.map(|t| {
                let up = curve_pct(&s.points, t);
                let down = curve_pct(&s.points, t + HYSTERESIS_C);
                match self.last.get(&s.fan_id) {
                    Some(&cur) if up <= cur && down >= cur => cur,
                    Some(&cur) if up <= cur => down.max(cur - STEP_DOWN_PCT),
                    _ => up,
                }
            }),
        };
        match pct {
            None => {
                self.last.remove(&s.fan_id);
                FanTarget::Auto
            }
            Some(p) => {
                let p = if critical { 100.0 } else { p.max(s.min_pct as f32).min(100.0) };
                self.last.insert(s.fan_id.clone(), p);
                FanTarget::Pct(p.round() as u32)
            }
        }
    }

    pub fn forget(&mut self) {
        self.last.clear();
    }
}

// ---------- Keep countdown and the safety rules ----------

/// What's applied, or about to be: the card's settings and the fans.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Applied {
    pub gpu: GpuTune,
    pub fans_on: bool,
    /// The set the user is trying, while a fan change waits for "Keep"; otherwise the saved one is used.
    pub trial_set: Option<FanSet>,
}

impl Applied {
    pub fn from_settings(s: &TuningSettings) -> Self {
        Self { gpu: s.gpu, fans_on: s.fans_on, trial_set: None }
    }

    pub fn is_stock(&self) -> bool {
        self.gpu.is_stock() && !self.fans_on
    }
}

/// The countdown after a change, and when the current settings started running.
#[derive(Debug, Default)]
pub struct Safety {
    pending: Option<(Applied, f64)>,
    /// When the current (kept) non-stock settings were applied; `None` while stock.
    since_ms: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Tick {
    Nothing,
    /// The countdown ran out: go back to these.
    Revert(Applied),
}

impl Safety {
    /// A change was applied; `previous` comes back unless the user keeps it within [`KEEP_S`].
    pub fn propose(&mut self, previous: Applied, now_ms: f64) {
        // A second change during the countdown still reverts to what was there before the first.
        let previous = self.pending.take().map_or(previous, |(p, _)| p);
        self.pending = Some((previous, now_ms + KEEP_S as f64 * 1000.0));
    }

    /// The user kept the change. `stock`: the kept settings are stock, so there's nothing to prove.
    pub fn keep(&mut self, stock: bool, now_ms: f64) -> bool {
        let had = self.pending.take().is_some();
        if had {
            self.since_ms = (!stock).then_some(now_ms);
        }
        had
    }

    /// Reverts now (the user said so); returns what to go back to.
    pub fn revert(&mut self) -> Option<Applied> {
        self.pending.take().map(|(p, _)| p)
    }

    pub fn tick(&mut self, now_ms: f64) -> Tick {
        match self.pending.take() {
            Some((previous, deadline)) if now_ms >= deadline => Tick::Revert(previous),
            other => {
                self.pending = other;
                Tick::Nothing
            }
        }
    }

    pub fn seconds_left(&self, now_ms: f64) -> Option<u32> {
        self.pending.as_ref().map(|(_, d)| ((d - now_ms) / 1000.0).ceil().max(0.0) as u32)
    }

    pub fn pending(&self) -> bool {
        self.pending.is_some()
    }

    /// Settings went back to stock (reset, or the driver reset them): nothing is running to prove.
    pub fn stock(&mut self) {
        self.pending = None;
        self.since_ms = None;
    }

    /// The settings started running already kept (applied at start, or already proven).
    pub fn running_since(&mut self, now_ms: f64) {
        self.since_ms = Some(now_ms);
    }

    /// A game session ended, or FrameCulprit is closing cleanly: have the current settings survived a session?
    pub fn survived(&self, now_ms: f64) -> bool {
        self.pending.is_none() && self.since_ms.is_some_and(|s| now_ms - s >= PROVEN_AFTER_MS)
    }
}

/// Text for the notice when FrameCulprit, or the PC, stopped while tuning was applied and this run can't put things
/// back because it isn't running as administrator.
pub const CRASH_NOTICE_NOT_ADMIN: &str = "FrameCulprit or Windows stopped while your tuning was applied, and \"Apply when FrameCulprit starts\" was turned off. Fans or the graphics card may still be running those settings: restart the PC, or run FrameCulprit as administrator once so it can put everything back to stock.";

/// Text for the notice after FrameCulprit, or the PC, stopped while tuning was applied.
pub const CRASH_NOTICE: &str = "FrameCulprit or Windows stopped while your tuning was applied, so everything was put back \
to stock and \"Apply when FrameCulprit starts\" was turned off. Turn it on again once you're sure the settings are stable.";

pub fn driver_reset_notice(gpu: &GpuTune) -> String {
    format!(
        "The graphics driver reset (it may have crashed) while {} was applied, so the card is back to stock and \"Apply \
when FrameCulprit starts\" was turned off. Try smaller offsets.",
        gpu.describe()
    )
}

/// Where to tune cards FrameCulprit can't.
pub fn other_vendor_text(vendor: &str) -> Option<String> {
    match vendor {
        "amd" => Some(
            "Clock and power tuning needs an NVIDIA card for now. On AMD, use AMD Software \u{2192} Performance \u{2192} \
Tuning. Its fans can still follow a curve here."
                .into(),
        ),
        "intel" => Some("Clock and power tuning needs an NVIDIA card for now. On Intel Arc, use Intel Graphics Software \u{2192} Performance.".into()),
        _ => None,
    }
}

// ---------- What the UI shows ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct GpuCaps {
    pub power_min_w: u32,
    pub power_max_w: u32,
    pub power_default_w: u32,
    /// Clock offsets can be read and set (NVML on driver 555 or newer).
    pub offsets: bool,
    pub core_min_mhz: i32,
    pub core_max_mhz: i32,
    pub mem_min_mhz: i32,
    pub mem_max_mhz: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum FanGroup {
    Gpu,
    Motherboard,
    Other,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct FanView {
    pub id: String,
    pub name: String,
    pub group: FanGroup,
    pub rpm: Option<u32>,
    /// Speed now, as a share of the fan's range.
    pub pct: Option<u32>,
    pub min_pct: u32,
    pub max_pct: u32,
    /// FrameCulprit is driving it now (otherwise the motherboard or driver is).
    pub controlled: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TuningGpuView {
    pub name: String,
    pub caps: GpuCaps,
    /// What the card runs with now, as read back from the driver.
    pub power_limit_w: Option<u32>,
    pub core_offset_mhz: i32,
    pub mem_offset_mhz: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum TuningState {
    /// The user hasn't turned tuning on.
    #[default]
    Off,
    /// On, but FrameCulprit isn't running as administrator, so it can't write anything.
    NeedsAdmin,
    /// Waiting for the sensor helper to report what it can control.
    Starting,
    Ready,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TuningStatus {
    pub state: TuningState,
    /// Why something isn't available ("Case fans need PawnIO").
    pub message: Option<String>,
    /// After a crash or a driver reset; stays until dismissed.
    pub notice: Option<String>,
    /// The last write that failed, for a little while.
    pub error: Option<String>,
    // The saved settings. The UI reads them from here, never from its own copy, since tuning changes them
    // itself (after a crash or a driver reset).
    pub enabled: bool,
    pub apply_at_start: bool,
    pub proven: bool,
    pub fan_sets: Vec<FanSet>,
    /// The set used when the game's profile doesn't pick one.
    pub default_set: String,
    pub gpu: Option<TuningGpuView>,
    /// Where to tune AMD and Intel cards.
    pub vendor_note: Option<String>,
    pub fans: Vec<FanView>,
    /// What's applied now (during a countdown: what's being tried).
    pub applied_gpu: GpuTune,
    pub fans_on: bool,
    /// The fan set in use, and whether the game's profile picked it.
    pub fan_set: String,
    pub fan_set_from_profile: bool,
    /// The set being tried during a countdown.
    pub trial_set: Option<FanSet>,
    pub cpu_c: Option<f32>,
    pub gpu_c: Option<f32>,
    pub gpu_hotspot_c: Option<f32>,
    /// Seconds left to keep the change; `None` without one.
    pub keep_s: Option<u32>,
    /// Anything other than stock is applied.
    pub custom: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn curve(mode: FanMode) -> FanSetting {
        FanSetting {
            fan_id: "f".into(),
            mode,
            fixed_pct: 40,
            source: TempSource::Cpu,
            points: vec![CurvePoint { temp_c: 40, pct: 30 }, CurvePoint { temp_c: 80, pct: 90 }],
            min_pct: 20,
            critical_c: 90,
        }
    }

    fn cpu(t: f32) -> Temps {
        Temps { cpu: Some(t), ..Default::default() }
    }

    #[test]
    fn curves_interpolate_and_stay_flat_past_the_ends() {
        let p = curve(FanMode::Curve).points;
        assert_eq!(curve_pct(&p, 20.0), 30.0);
        assert_eq!(curve_pct(&p, 60.0), 60.0);
        assert_eq!(curve_pct(&p, 100.0), 90.0);
    }

    #[test]
    fn fans_speed_up_at_once_and_slow_down_gently() {
        let s = curve(FanMode::Curve);
        let mut e = FanEngine::default();
        assert_eq!(e.target(&s, &cpu(60.0)), FanTarget::Pct(60));
        assert_eq!(e.target(&s, &cpu(70.0)), FanTarget::Pct(75), "up immediately");
        assert_eq!(e.target(&s, &cpu(68.5)), FanTarget::Pct(75), "within the hysteresis: no change");
        assert_eq!(e.target(&s, &cpu(60.0)), FanTarget::Pct(71), "down at most 4% a second");
        for _ in 0..10 {
            e.target(&s, &cpu(60.0));
        }
        assert_eq!(e.target(&s, &cpu(60.0)), FanTarget::Pct(65), "settles 3 °C above the curve");
    }

    #[test]
    fn floor_critical_and_missing_temperature() {
        let mut s = curve(FanMode::Curve);
        s.min_pct = 50;
        let mut e = FanEngine::default();
        assert_eq!(e.target(&s, &cpu(30.0)), FanTarget::Pct(50), "never under the floor");
        assert_eq!(e.target(&s, &cpu(91.0)), FanTarget::Pct(100), "critical");
        assert_eq!(e.target(&s, &Temps::default()), FanTarget::Auto, "no temperature: hand it back");
        let fixed = curve(FanMode::Fixed);
        assert_eq!(e.target(&fixed, &cpu(50.0)), FanTarget::Pct(40));
        assert_eq!(e.target(&fixed, &cpu(95.0)), FanTarget::Pct(100), "critical overrides Fixed too");
        assert_eq!(e.target(&fixed, &Temps::default()), FanTarget::Auto, "a fixed speed is handed back too");
        assert_eq!(e.target(&curve(FanMode::Auto), &cpu(95.0)), FanTarget::Auto);
    }

    #[test]
    fn hottest_takes_the_higher_temperature() {
        let t = Temps { cpu: Some(60.0), gpu: Some(72.0), gpu_hotspot: None };
        assert_eq!(t.get(TempSource::Hottest), Some(72.0));
        assert_eq!(Temps { cpu: Some(60.0), ..Default::default() }.get(TempSource::Hottest), Some(60.0));
        assert_eq!(t.get(TempSource::GpuHotspot), None);
    }

    #[test]
    fn settings_are_cleaned_up() {
        let s: TuningSettings = serde_json::from_str(
            r#"{"gpu":{"coreOffsetMhz":5000,"memOffsetMhz":-5000,"powerLimitW":3},
                "fanSets":[{"name":"  Quiet ","fans":[{"fanId":"a","points":[{"tempC":70,"pct":40},{"tempC":30,"pct":60},{"tempC":30,"pct":10}],"minPct":300}]},
                           {"name":"quiet","fans":[]},{"name":"","fans":[]}],
                "fanSet":"missing"}"#,
        )
        .unwrap();
        let s = s.sanitized();
        assert_eq!((s.gpu.core_offset_mhz, s.gpu.mem_offset_mhz, s.gpu.power_limit_w), (300, -1000, None));
        assert_eq!(s.fan_sets.len(), 1, "duplicate and empty names dropped");
        assert_eq!(s.fan_set, "Quiet");
        let f = &s.fan_sets[0].fans[0];
        assert_eq!(
            f.points,
            vec![CurvePoint { temp_c: 30, pct: 60 }, CurvePoint { temp_c: 70, pct: 60 }],
            "sorted, deduplicated, never slower when hotter"
        );
        assert_eq!(f.min_pct, 100);
        let s = TuningSettings { fan_sets: vec![], ..Default::default() }.sanitized();
        assert_eq!((s.fan_sets[0].name.as_str(), s.fan_set.as_str()), (DEFAULT_SET, DEFAULT_SET));
        assert!(!TuningSettings::default().enabled, "off until turned on");
    }

    #[test]
    fn gpu_values_are_clamped_to_the_card() {
        let caps = GpuCaps {
            power_min_w: 100,
            power_max_w: 170,
            power_default_w: 170,
            offsets: true,
            core_min_mhz: -1000,
            core_max_mhz: 1000,
            mem_min_mhz: -2000,
            mem_max_mhz: 6000,
        };
        let t = GpuTune { power_limit_w: Some(90), core_offset_mhz: 900, mem_offset_mhz: 9000 }.clamped(&caps);
        assert_eq!(t, GpuTune { power_limit_w: Some(100), core_offset_mhz: 300, mem_offset_mhz: 2000 });
        assert!(
            GpuTune { power_limit_w: Some(170), ..Default::default() }.clamped(&caps).is_stock(),
            "the default limit is stock"
        );
        let no_offsets = GpuCaps { offsets: false, ..caps };
        assert_eq!(GpuTune { core_offset_mhz: 50, ..Default::default() }.clamped(&no_offsets).core_offset_mhz, 0);
        assert_eq!(t.describe(), "+300 MHz core, +2000 MHz memory, 100 W power limit");
        // Ranges that make no sense leave that value at stock. `clamp` panics on them, and a panic ends the app.
        let wanted = GpuTune { power_limit_w: Some(150), core_offset_mhz: 100, mem_offset_mhz: 100 };
        let upside_down = GpuCaps {
            power_min_w: 170,
            power_max_w: 100,
            core_min_mhz: 400,
            core_max_mhz: -600,
            mem_min_mhz: 3000,
            mem_max_mhz: 2500,
            ..caps
        };
        assert!(wanted.clamped(&upside_down).is_stock());
        let unread = GpuCaps { power_min_w: 0, power_max_w: 0, ..caps };
        assert_eq!(wanted.clamped(&unread), GpuTune { power_limit_w: None, core_offset_mhz: 100, mem_offset_mhz: 100 });
        assert_eq!(GpuTune::default().describe(), "stock");
    }

    #[test]
    fn countdown_reverts_unless_kept() {
        let stock = Applied::default();
        let tuned = Applied { gpu: GpuTune { core_offset_mhz: 50, ..Default::default() }, ..Default::default() };
        let mut s = Safety::default();
        s.propose(stock.clone(), 0.0);
        assert_eq!(s.seconds_left(1_200.0), Some(14));
        assert_eq!(s.tick(14_999.0), Tick::Nothing);
        assert_eq!(s.tick(15_000.0), Tick::Revert(stock.clone()));
        assert!(!s.pending());

        s.propose(stock.clone(), 0.0);
        s.propose(tuned, 5_000.0);
        assert_eq!(s.revert(), Some(stock), "a second change still reverts to before the first");

        s.propose(Applied::default(), 0.0);
        assert!(s.keep(false, 1_000.0));
        assert!(!s.survived(1_000.0 + PROVEN_AFTER_MS - 1.0));
        assert!(s.survived(1_000.0 + PROVEN_AFTER_MS), "ran five minutes after being kept");
        s.stock();
        assert!(!s.survived(1e12), "stock has nothing to prove");
    }
}
