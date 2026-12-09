//! Throttle points and Normal/Warm/Hot status for temperatures.

use crate::model::Status;

/// Throttle point from AMD and Intel spec sheets, used until the CPU reports its own (that needs admin and
/// the PawnIO driver).
/// - Intel desktop and laptop CPUs: TjMax 100 °C.
/// - Ryzen 5000 desktop: 90 °C, including the 5800X3D; the G-series APUs are 95 °C.
/// - Ryzen 7000 X3D: 89 °C. Every other Ryzen (3000, 7000, 9000 and 9000 X3D): 95 °C.
pub fn typical_cpu_throttle_c(cpu_name: Option<&str>) -> f32 {
    let Some(name) = cpu_name.map(str::to_ascii_lowercase) else { return 100.0 };
    if !(name.contains("amd") || name.contains("ryzen")) {
        return 100.0;
    }

    // The model is the first word that starts with a digit and has at least four characters ("7800x3d").
    let model = name
        .split(|c: char| c.is_whitespace() || c == '-')
        .find(|w| w.len() >= 4 && w.starts_with(|c: char| c.is_ascii_digit()))
        .unwrap_or("");
    let series = model.chars().next();
    let x3d = model.contains("x3d");

    match series {
        Some('7') if x3d => 89.0,
        Some('5') if model.ends_with('g') || model.ends_with("ge") => 95.0,
        Some('5') => 90.0,
        _ => 95.0,
    }
}

/// Typical GPU core temperature at which boost clocks start dropping.
/// NVIDIA's default GPU Boost temperature target on GeForce cards is 83 °C.
pub fn typical_gpu_throttle_c(vendor: &str) -> f32 {
    match vendor {
        "nvidia" => 83.0,
        "amd" => 100.0,
        "intel" => 95.0,
        _ => 90.0,
    }
}

/// CPUs routinely run within 15 °C of TjMax under gaming load, so Warm starts there and Hot within 5 °C.
pub fn cpu_status(temp_c: f32, throttle_c: f32) -> Status {
    status(temp_c, throttle_c, 15.0, 5.0)
}

/// GPUs sit closer to their target, so the bands are tighter.
pub fn gpu_status(temp_c: f32, throttle_c: f32) -> Status {
    status(temp_c, throttle_c, 8.0, 2.0)
}

/// Hotspot runs 10–20 °C above core temperature; most cards limit it around 105–110 °C.
pub fn hotspot_status(temp_c: f32) -> Status {
    if temp_c >= 100.0 {
        Status::Hot
    } else if temp_c >= 90.0 {
        Status::Warm
    } else {
        Status::Normal
    }
}

fn status(temp_c: f32, throttle_c: f32, warm_margin: f32, hot_margin: f32) -> Status {
    if temp_c >= throttle_c - hot_margin {
        Status::Hot
    } else if temp_c >= throttle_c - warm_margin {
        Status::Warm
    } else {
        Status::Normal
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intel_and_unknown_cpus_default_to_100() {
        assert_eq!(typical_cpu_throttle_c(Some("Intel(R) Core(TM) i5-14400")), 100.0);
        assert_eq!(typical_cpu_throttle_c(None), 100.0);
    }

    #[test]
    fn amd_throttle_points_follow_the_spec_sheets() {
        let t = |n| typical_cpu_throttle_c(Some(n));
        assert_eq!(t("AMD Ryzen 7 7800X3D 8-Core Processor"), 89.0);
        assert_eq!(t("AMD Ryzen 9 7950X3D 16-Core Processor"), 89.0);
        assert_eq!(t("AMD Ryzen 7 9800X3D 8-Core Processor"), 95.0);
        assert_eq!(t("AMD Ryzen 9 9950X 16-Core Processor"), 95.0);
        assert_eq!(t("AMD Ryzen 5 7600X 6-Core Processor"), 95.0);
        assert_eq!(t("AMD Ryzen 7 5800X3D 8-Core Processor"), 90.0);
        assert_eq!(t("AMD Ryzen 5 5600X 6-Core Processor"), 90.0);
        assert_eq!(t("AMD Ryzen 7 5700G with Radeon Graphics"), 95.0);
        assert_eq!(t("AMD Ryzen 5 3600 6-Core Processor"), 95.0);
    }

    #[test]
    fn cpu_bands_against_tjmax_100() {
        assert_eq!(cpu_status(70.0, 100.0), Status::Normal);
        assert_eq!(cpu_status(84.9, 100.0), Status::Normal);
        assert_eq!(cpu_status(85.0, 100.0), Status::Warm);
        assert_eq!(cpu_status(94.9, 100.0), Status::Warm);
        assert_eq!(cpu_status(95.0, 100.0), Status::Hot);
        assert_eq!(cpu_status(101.0, 100.0), Status::Hot);
    }

    #[test]
    fn gpu_bands_against_nvidia_target() {
        let t = typical_gpu_throttle_c("nvidia");
        assert_eq!(gpu_status(70.0, t), Status::Normal);
        assert_eq!(gpu_status(75.0, t), Status::Warm);
        assert_eq!(gpu_status(81.0, t), Status::Hot);
    }

    #[test]
    fn hotspot_bands() {
        assert_eq!(hotspot_status(85.0), Status::Normal);
        assert_eq!(hotspot_status(92.0), Status::Warm);
        assert_eq!(hotspot_status(104.0), Status::Hot);
    }
}
