//! CPU load from per-core time counters, and effective clock from performance counters.

/// Cumulative per-core times in 100 ns units, as returned by `SystemProcessorPerformanceInformation`.
/// Note that `kernel` includes `idle`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CoreTimes {
    pub idle: i64,
    pub kernel: i64,
    pub user: i64,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct CpuLoad {
    pub total_pct: f32,
    pub max_core_pct: f32,
    pub per_core_pct: Vec<f32>,
}

/// Load per core between two readings. Returns `None` if the core count changed or no time passed.
pub fn load(prev: &[CoreTimes], cur: &[CoreTimes]) -> Option<CpuLoad> {
    if prev.len() != cur.len() || cur.is_empty() {
        return None;
    }

    let mut per_core = Vec::with_capacity(cur.len());
    for (p, c) in prev.iter().zip(cur) {
        let idle = (c.idle - p.idle).max(0) as f64;
        let total = ((c.kernel - p.kernel) + (c.user - p.user)).max(0) as f64;
        if total <= 0.0 {
            return None;
        }
        per_core.push((((total - idle) / total) * 100.0).clamp(0.0, 100.0) as f32);
    }

    let total_pct = per_core.iter().sum::<f32>() / per_core.len() as f32;
    let max_core_pct = per_core.iter().copied().fold(0.0, f32::max);
    Some(CpuLoad { total_pct, max_core_pct, per_core_pct: per_core })
}

/// Effective clock: base frequency scaled by "% Processor Performance", which exceeds 100 when boosting.
/// This is how Task Manager computes "Speed".
pub fn effective_clock_mhz(base_mhz: f64, performance_pct: f64) -> Option<f32> {
    if base_mhz > 0.0 && performance_pct > 0.0 {
        Some((base_mhz * performance_pct / 100.0) as f32)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(idle: i64, kernel: i64, user: i64) -> CoreTimes {
        CoreTimes { idle, kernel, user }
    }

    #[test]
    fn computes_per_core_total_and_max() {
        let prev = [t(0, 0, 0), t(0, 0, 0)];
        // Core 0: 1000 ticks, 750 idle -> 25 %. Core 1: 1000 ticks, 0 idle -> 100 %.
        let cur = [t(750, 800, 200), t(0, 300, 700)];
        let l = load(&prev, &cur).unwrap();
        assert_eq!(l.per_core_pct, vec![25.0, 100.0]);
        assert_eq!(l.total_pct, 62.5);
        assert_eq!(l.max_core_pct, 100.0);
    }

    #[test]
    fn mismatched_core_count_returns_none() {
        assert!(load(&[t(0, 0, 0)], &[t(0, 0, 0), t(0, 0, 0)]).is_none());
    }

    #[test]
    fn no_elapsed_time_returns_none() {
        assert!(load(&[t(5, 10, 10)], &[t(5, 10, 10)]).is_none());
    }

    #[test]
    fn effective_clock_scales_base_frequency() {
        assert_eq!(effective_clock_mhz(2500.0, 180.0), Some(4500.0));
        assert_eq!(effective_clock_mhz(0.0, 180.0), None);
        assert_eq!(effective_clock_mhz(2500.0, 0.0), None);
    }
}
