//! The Drives card: each physical drive's speed, activity, temperature and space.

use std::collections::HashMap;

use crate::model::{DriveView, Status};

/// What the app reads about one drive.
#[derive(Debug, Clone, PartialEq)]
pub struct DriveInput {
    pub number: u32,
    pub model: String,
    /// "NVMe", "SATA", "USB" or "Other".
    pub bus: String,
    pub spinning: Option<bool>,
    pub temp_c: Option<f32>,
    /// The drive's own warning temperature, if it reports one.
    pub warning_c: Option<f32>,
}

/// Bytes per second read and written, and % of time busy, from the PhysicalDisk counters.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct DiskRates {
    pub read_bps: f64,
    pub write_bps: f64,
    pub busy_pct: f64,
}

/// A drive letter's size, for the space bar.
#[derive(Debug, Clone, PartialEq)]
pub struct VolumeInput {
    pub letter: char,
    pub disk: u32,
    pub total_bytes: u64,
    pub free_bytes: u64,
}

const MB: f64 = 1024.0 * 1024.0;
const GB: f64 = 1024.0 * MB;

/// "NVMe SSD", "SATA hard drive", "USB drive".
pub fn kind(bus: &str, spinning: Option<bool>) -> String {
    match (bus, spinning) {
        ("USB", _) => "USB drive".into(),
        ("NVMe", _) => "NVMe SSD".into(),
        (b, Some(true)) => format!("{b} hard drive"),
        (b, Some(false)) => format!("{b} SSD"),
        (b, None) => format!("{b} drive"),
    }
}

/// Where a drive counts as Hot. SSDs start slowing down to protect themselves around 70–80 °C (NVMe) or a little
/// lower (SATA); hard drives wear faster above about 50 °C. A drive's own warning limit tightens this when it's
/// lower, but some firmware reports 100 °C or more, which is too late to be useful.
pub fn hot_c(bus: &str, spinning: Option<bool>, warning_c: Option<f32>) -> f32 {
    let default = match (bus, spinning) {
        (_, Some(true)) => 55.0,
        ("NVMe", _) => 70.0,
        _ => 65.0,
    };
    warning_c.map_or(default, |w| w.min(default))
}

/// Warm from 10 °C under the Hot point.
pub fn status(temp_c: f32, hot_c: f32) -> Status {
    if temp_c >= hot_c {
        Status::Hot
    } else if temp_c >= hot_c - 10.0 {
        Status::Warm
    } else {
        Status::Normal
    }
}

/// "0 C: D:" (a PhysicalDisk counter instance) → disk 0. `_Total` and anything unexpected → `None`.
pub fn disk_number(instance: &str) -> Option<u32> {
    instance.split_whitespace().next()?.parse().ok()
}

pub fn views(
    drives: &[DriveInput],
    rates: Option<&HashMap<u32, DiskRates>>,
    volumes: &[VolumeInput],
) -> Vec<DriveView> {
    drives
        .iter()
        .map(|d| {
            let mut letters: Vec<&VolumeInput> = volumes.iter().filter(|v| v.disk == d.number).collect();
            letters.sort_by_key(|v| v.letter);
            let total: u64 = letters.iter().map(|v| v.total_bytes).sum();
            let free: u64 = letters.iter().map(|v| v.free_bytes).sum();
            let rate = rates.and_then(|r| r.get(&d.number));
            let hot = hot_c(&d.bus, d.spinning, d.warning_c);
            DriveView {
                number: d.number,
                name: d.model.clone(),
                kind: kind(&d.bus, d.spinning),
                letters: letters.iter().map(|v| format!("{}:", v.letter)).collect(),
                temp_c: d.temp_c,
                temp_status: d.temp_c.map(|t| status(t, hot)),
                hot_c: hot,
                read_mb_s: rate.map(|r| (r.read_bps.max(0.0) / MB) as f32),
                write_mb_s: rate.map(|r| (r.write_bps.max(0.0) / MB) as f32),
                active_pct: rate.map(|r| r.busy_pct.clamp(0.0, 100.0) as f32),
                used_gb: (total > 0).then(|| ((total - free.min(total)) as f64 / GB) as f32),
                total_gb: (total > 0).then_some((total as f64 / GB) as f32),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drive(n: u32, bus: &str, spinning: Option<bool>, temp: Option<f32>, warning: Option<f32>) -> DriveInput {
        DriveInput {
            number: n,
            model: format!("Drive {n}"),
            bus: bus.into(),
            spinning,
            temp_c: temp,
            warning_c: warning,
        }
    }

    #[test]
    fn kinds() {
        assert_eq!(kind("NVMe", Some(false)), "NVMe SSD");
        assert_eq!(kind("SATA", Some(true)), "SATA hard drive");
        assert_eq!(kind("SATA", Some(false)), "SATA SSD");
        assert_eq!(kind("USB", Some(false)), "USB drive");
        assert_eq!(kind("Other", None), "Other drive");
    }

    #[test]
    fn hot_points_ignore_firmware_limits_that_are_too_high() {
        assert_eq!(hot_c("NVMe", Some(false), Some(100.0)), 70.0, "a 100 °C warning is too late");
        assert_eq!(hot_c("NVMe", Some(false), Some(65.0)), 65.0, "a stricter drive limit wins");
        assert_eq!(hot_c("SATA", Some(true), Some(60.0)), 55.0);
        assert_eq!(hot_c("SATA", Some(false), None), 65.0);
        assert_eq!(status(44.0, 70.0), Status::Normal);
        assert_eq!(status(61.0, 70.0), Status::Warm);
        assert_eq!(status(72.0, 70.0), Status::Hot);
    }

    #[test]
    fn counter_instances_name_the_disk() {
        assert_eq!(disk_number("2 C:"), Some(2));
        assert_eq!(disk_number("0 E: G:"), Some(0));
        assert_eq!(disk_number("_Total"), None);
    }

    #[test]
    fn views_join_rates_and_letters() {
        let drives = [drive(2, "NVMe", Some(false), Some(44.0), Some(100.0)), drive(0, "SATA", Some(true), None, None)];
        let rates = HashMap::from([(2, DiskRates { read_bps: 12.5 * MB, write_bps: 1.0 * MB, busy_pct: 104.0 })]);
        let vols = [
            VolumeInput { letter: 'D', disk: 2, total_bytes: 100 * GB as u64, free_bytes: 60 * GB as u64 },
            VolumeInput { letter: 'C', disk: 2, total_bytes: 900 * GB as u64, free_bytes: 400 * GB as u64 },
        ];
        let v = views(&drives, Some(&rates), &vols);
        assert_eq!(v[0].letters, vec!["C:", "D:"]);
        assert_eq!(v[0].read_mb_s, Some(12.5));
        assert_eq!(v[0].active_pct, Some(100.0), "clamped");
        assert_eq!(v[0].total_gb, Some(1000.0));
        assert_eq!(v[0].used_gb, Some(540.0));
        assert_eq!(v[0].temp_status, Some(Status::Normal));
        assert_eq!(v[1].temp_c, None);
        assert_eq!(v[1].read_mb_s, None, "no counters for this drive");
        assert_eq!(v[1].total_gb, None, "no letters");
        assert_eq!(v[1].kind, "SATA hard drive");
    }
}
