//! Messages from the `frameculprit-sensors` sidecar: one JSON object per stdout line.
//! Must stay in sync with `sensors/FrameCulprit.Sensors/Protocol.cs`.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};

use crate::tuning::GpuCaps;

pub const PROTOCOL_VERSION: u32 = 2;

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum SidecarMessage {
    Hello(Hello),
    Inventory(Inventory),
    Sample(Sample),
    Log(Log),
    /// What tuning can control on this PC; sent after tuning is turned on.
    TuningCaps(TuningCaps),
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Hello {
    pub protocol: u32,
    pub is_admin: bool,
    pub pawn_io_installed: bool,
    pub pawn_io_version: Option<String>,
    pub driver_enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Inventory {
    pub cpu: Option<CpuInventory>,
    #[serde(default)]
    pub gpus: Vec<GpuInventory>,
    pub memory: Option<MemoryInventory>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CpuInventory {
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GpuInventory {
    pub id: String,
    pub name: String,
    pub vendor: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryInventory {
    #[serde(rename = "type")]
    pub kind: Option<String>,
    pub speed_mts: Option<u32>,
    pub modules: u32,
    pub total_mb: u32,
    pub channel_mode: Option<String>,
    pub channel_mode_inferred: bool,
}

#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Sample {
    pub t_ms: f64,
    pub cpu: Option<CpuSample>,
    #[serde(default)]
    pub gpus: Vec<GpuSample>,
    /// Present while tuning is on. A tuning block this app can't read is dropped by itself, so the temperatures
    /// and loads in the same line still arrive.
    #[serde(default, deserialize_with = "lenient")]
    pub tuning: Option<TuningSample>,
}

#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CpuSample {
    pub temp_c: Option<f32>,
    pub tj_max_c: Option<f32>,
    pub package_power_w: Option<f32>,
}

#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GpuSample {
    pub id: String,
    pub temp_c: Option<f32>,
    pub hotspot_c: Option<f32>,
    pub load_pct: Option<f32>,
    pub vram_used_mb: Option<f32>,
    pub vram_total_mb: Option<f32>,
    pub clock_mhz: Option<f32>,
    pub power_w: Option<f32>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Log {
    pub level: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TuningCaps {
    /// NVIDIA cards NVML can tune.
    #[serde(default)]
    pub gpus: Vec<NvGpuCaps>,
    /// Every fan that can be controlled: NVIDIA cards' fans (`nvml/<index>`, all of a card's fans together) and
    /// LibreHardwareMonitor controls (motherboard headers, AMD cards).
    #[serde(default)]
    pub fans: Vec<FanInfo>,
    /// Why some fans or settings aren't available.
    pub message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NvGpuCaps {
    pub index: u32,
    pub name: String,
    #[serde(flatten)]
    pub caps: GpuCaps,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FanInfo {
    pub id: String,
    pub name: String,
    /// "gpu", "motherboard" or "other".
    pub group: String,
    #[serde(deserialize_with = "pct")]
    pub min_pct: u32,
    #[serde(deserialize_with = "pct")]
    pub max_pct: u32,
}

#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TuningSample {
    #[serde(default)]
    pub gpus: Vec<NvGpuState>,
    #[serde(default)]
    pub fans: Vec<FanState>,
    /// The driver dropped what FrameCulprit applied to a card (a driver reset). The sidecar has forgotten it.
    #[serde(default)]
    pub driver_reset: bool,
    /// The sidecar went back to stock by itself because FrameCulprit stopped sending commands.
    #[serde(default)]
    pub watchdog: bool,
    /// The last write that failed, in plain English.
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NvGpuState {
    pub index: u32,
    #[serde(default, deserialize_with = "known")]
    pub power_limit_w: Option<u32>,
    #[serde(default)]
    pub core_offset_mhz: i32,
    #[serde(default)]
    pub mem_offset_mhz: i32,
    /// The last `seq` the sidecar applied; -1 until it has applied one, and again after a reset.
    #[serde(default = "never_applied")]
    pub seq: i64,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FanState {
    pub id: String,
    #[serde(default, deserialize_with = "known")]
    pub rpm: Option<u32>,
    #[serde(default, deserialize_with = "known")]
    pub pct: Option<u32>,
    /// FrameCulprit is driving the fan now.
    #[serde(default)]
    pub controlled: bool,
}

fn never_applied() -> i64 {
    -1
}

/// `None` when the value is there but isn't what this app expects.
fn lenient<'de, D: Deserializer<'de>, T: DeserializeOwned>(d: D) -> Result<Option<T>, D::Error> {
    let value = Option::<serde_json::Value>::deserialize(d)?;
    Ok(value.and_then(|v| serde_json::from_value(v).ok()))
}

/// A reading the sidecar sends as a signed number: below zero means it doesn't know.
fn known<'de, D: Deserializer<'de>>(d: D) -> Result<Option<u32>, D::Error> {
    Ok(Option::<f64>::deserialize(d)?
        .filter(|v| v.is_finite() && *v >= 0.0)
        .map(|v| v.round().min(u32::MAX as f64) as u32))
}

/// A fan speed limit, kept within 0 to 100 %.
fn pct<'de, D: Deserializer<'de>>(d: D) -> Result<u32, D::Error> {
    let v = f64::deserialize(d)?;
    Ok(if v.is_finite() { v.round().clamp(0.0, 100.0) as u32 } else { 0 })
}

/// Commands to the sidecar: one JSON object per stdin line.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "cmd", rename_all = "camelCase")]
pub enum Command {
    /// Turns tuning on (NVML, and the motherboard's fan controllers when `fans`) or off.
    Tuning { enabled: bool, fans: bool },
    /// The whole wanted state, sent every second: it is also the heartbeat. Fans left out go back to Auto.
    Apply { gpu: Option<GpuApply>, fans: Vec<FanApply> },
    /// Back to stock. `all`: everything the sidecar can reach, not only what it changed (after a crash).
    Reset { all: bool },
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GpuApply {
    pub index: u32,
    /// Bumped on every change. The sidecar writes only a new `seq`, so a card the driver reset isn't tuned again.
    pub seq: u64,
    /// `None` is the card's default.
    pub power_limit_w: Option<u32>,
    pub core_offset_mhz: i32,
    pub mem_offset_mhz: i32,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FanApply {
    pub id: String,
    /// `None` hands the fan back to the motherboard or driver.
    pub pct: Option<u32>,
}

/// One stdin line for the sidecar.
pub fn command_line(cmd: &Command) -> String {
    let mut line = serde_json::to_string(cmd).unwrap_or_default();
    line.push('\n');
    line
}

/// Parses one stdout line. Blank lines and unknown message types return `None` rather than an error,
/// so a newer sidecar can add messages without breaking an older app.
pub fn parse_line(line: &str) -> Result<Option<SidecarMessage>, serde_json::Error> {
    let line = line.trim();
    if line.is_empty() {
        return Ok(None);
    }
    let value: serde_json::Value = serde_json::from_str(line)?;
    match value.get("type").and_then(|t| t.as_str()) {
        Some("hello" | "inventory" | "sample" | "log" | "tuningCaps") => serde_json::from_value(value).map(Some),
        _ => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Lines captured from the real sidecar on an RTX 3060 machine, unelevated.
    const HELLO: &str = r#"{"type":"hello","protocol":2,"isAdmin":false,"pawnIoInstalled":false,"pawnIoVersion":null,"driverEnabled":false}"#;
    const INVENTORY: &str = r#"{"type":"inventory","cpu":null,"gpus":[{"id":"/gpu-nvidia/0","name":"NVIDIA GeForce RTX 3060","vendor":"nvidia"}],"memory":{"type":"DDR5","speedMts":6000,"modules":2,"totalMb":32768,"channelMode":"Dual-channel","channelModeInferred":true}}"#;
    const SAMPLE: &str = r#"{"type":"sample","tMs":1792192858530,"cpu":null,"gpus":[{"id":"/gpu-nvidia/0","tempC":36,"hotspotC":45.65625,"loadPct":2,"vramUsedMb":1298,"vramTotalMb":12288,"clockMhz":210,"powerW":10.665}]}"#;

    #[test]
    fn parses_hello() {
        let Some(SidecarMessage::Hello(h)) = parse_line(HELLO).unwrap() else { panic!("not hello") };
        assert_eq!(h.protocol, PROTOCOL_VERSION);
        assert!(!h.is_admin);
        assert!(!h.pawn_io_installed);
        assert!(!h.driver_enabled);
    }

    #[test]
    fn parses_inventory_with_memory() {
        let Some(SidecarMessage::Inventory(inv)) = parse_line(INVENTORY).unwrap() else { panic!("not inventory") };
        assert!(inv.cpu.is_none());
        assert_eq!(inv.gpus[0].name, "NVIDIA GeForce RTX 3060");
        let mem = inv.memory.unwrap();
        assert_eq!(mem.kind.as_deref(), Some("DDR5"));
        assert_eq!(mem.speed_mts, Some(6000));
        assert!(mem.channel_mode_inferred);
    }

    #[test]
    fn parses_sample_with_null_cpu() {
        let Some(SidecarMessage::Sample(s)) = parse_line(SAMPLE).unwrap() else { panic!("not sample") };
        assert!(s.cpu.is_none());
        assert_eq!(s.gpus[0].temp_c, Some(36.0));
        assert_eq!(s.gpus[0].vram_total_mb, Some(12288.0));
    }

    #[test]
    fn missing_optional_fields_are_none() {
        let line = r#"{"type":"sample","tMs":1,"gpus":[{"id":"g"}]}"#;
        let Some(SidecarMessage::Sample(s)) = parse_line(line).unwrap() else { panic!() };
        assert_eq!(s.gpus[0].temp_c, None);
        assert_eq!(s.gpus[0].hotspot_c, None);
    }

    #[test]
    fn unknown_type_and_blank_lines_are_ignored() {
        assert_eq!(parse_line("").unwrap(), None);
        assert_eq!(parse_line(r#"{"type":"future","x":1}"#).unwrap(), None);
    }

    #[test]
    fn parses_tuning_caps_and_state() {
        let caps = r#"{"type":"tuningCaps","gpus":[{"index":0,"name":"NVIDIA GeForce RTX 3060","powerMinW":100,"powerMaxW":170,"powerDefaultW":170,"offsets":true,"coreMinMhz":-1000,"coreMaxMhz":1000,"memMinMhz":-2000,"memMaxMhz":6000}],"fans":[{"id":"nvml/0","name":"NVIDIA GeForce RTX 3060 fans","group":"gpu","minPct":30,"maxPct":100}],"message":null}"#;
        let Some(SidecarMessage::TuningCaps(c)) = parse_line(caps).unwrap() else { panic!("not caps") };
        assert_eq!((c.gpus[0].caps.power_max_w, c.gpus[0].caps.mem_max_mhz), (170, 6000));
        assert_eq!(c.fans[0].min_pct, 30);
        let sample = r#"{"type":"sample","tMs":1,"gpus":[],"tuning":{"gpus":[{"index":0,"powerLimitW":150,"coreOffsetMhz":50,"memOffsetMhz":0,"seq":3}],"fans":[{"id":"nvml/0","rpm":1400,"pct":45,"controlled":true}],"driverReset":false,"watchdog":false,"error":null}}"#;
        let Some(SidecarMessage::Sample(s)) = parse_line(sample).unwrap() else { panic!() };
        let t = s.tuning.unwrap();
        assert_eq!((t.gpus[0].power_limit_w, t.gpus[0].seq, t.fans[0].rpm), (Some(150), 3, Some(1400)));
    }

    // What the sidecar sends for a card it hasn't applied anything to yet: every sample of a run that isn't
    // elevated. This line used to be thrown away whole, which froze the temperatures.
    const NEVER_APPLIED: &str = r#"{"type":"sample","tMs":1,"cpu":null,"gpus":[{"id":"/gpu-nvidia/0","tempC":41,"hotspotC":null,"loadPct":null,"vramUsedMb":null,"vramTotalMb":null,"clockMhz":null,"powerW":null}],"tuning":{"gpus":[{"index":0,"powerLimitW":170,"coreOffsetMhz":0,"memOffsetMhz":0,"seq":-1}],"fans":[],"driverReset":false,"watchdog":true,"error":null}}"#;

    #[test]
    fn a_card_nothing_was_applied_to_still_parses() {
        let Some(SidecarMessage::Sample(s)) = parse_line(NEVER_APPLIED).unwrap() else { panic!("not sample") };
        assert_eq!(s.gpus[0].temp_c, Some(41.0));
        let t = s.tuning.unwrap();
        assert_eq!(t.gpus[0].seq, -1);
        assert!(t.watchdog);
    }

    #[test]
    fn a_tuning_block_that_cannot_be_read_keeps_the_sensor_readings() {
        let line = r#"{"type":"sample","tMs":1,"gpus":[{"id":"g","tempC":50}],"tuning":{"gpus":[{"index":"zero"}]}}"#;
        let Some(SidecarMessage::Sample(s)) = parse_line(line).unwrap() else { panic!("not sample") };
        assert_eq!(s.gpus[0].temp_c, Some(50.0));
        assert_eq!(s.tuning, None);
    }

    #[test]
    fn negative_readings_are_unknown_and_limits_stay_in_range() {
        let sample = r#"{"type":"sample","tMs":1,"gpus":[],"tuning":{"gpus":[{"index":0,"powerLimitW":-1}],"fans":[{"id":"f","rpm":-1,"pct":-5}]}}"#;
        let Some(SidecarMessage::Sample(s)) = parse_line(sample).unwrap() else { panic!("not sample") };
        let t = s.tuning.unwrap();
        assert_eq!((t.gpus[0].power_limit_w, t.gpus[0].seq), (None, -1));
        assert_eq!((t.fans[0].rpm, t.fans[0].pct), (None, None));
        let caps = r#"{"type":"tuningCaps","gpus":[],"fans":[{"id":"f","name":"Fan","group":"other","minPct":-20,"maxPct":255}]}"#;
        let Some(SidecarMessage::TuningCaps(c)) = parse_line(caps).unwrap() else { panic!("not caps") };
        assert_eq!((c.fans[0].min_pct, c.fans[0].max_pct), (0, 100));
    }

    #[test]
    fn commands_are_one_line_each() {
        let line = command_line(&Command::Apply {
            gpu: Some(GpuApply { index: 0, seq: 2, power_limit_w: None, core_offset_mhz: 50, mem_offset_mhz: 0 }),
            fans: vec![
                FanApply { id: "nvml/0".into(), pct: Some(40) },
                FanApply { id: "/lpc/nct6798d/0/control/1".into(), pct: None },
            ],
        });
        assert_eq!(
            line,
            "{\"cmd\":\"apply\",\"gpu\":{\"index\":0,\"seq\":2,\"powerLimitW\":null,\"coreOffsetMhz\":50,\"memOffsetMhz\":0},\"fans\":[{\"id\":\"nvml/0\",\"pct\":40},{\"id\":\"/lpc/nct6798d/0/control/1\",\"pct\":null}]}\n"
        );
        assert_eq!(command_line(&Command::Reset { all: true }), "{\"cmd\":\"reset\",\"all\":true}\n");
    }

    #[test]
    fn malformed_json_is_an_error() {
        assert!(parse_line("{not json").is_err());
    }
}
