//! CSV files for logged sessions: one row of sensors per second.
//! Plain comma-separated UTF-8 with a header row, so Excel, Google Sheets, CapFrameX-style tools and scripts all
//! read them. Missing values are empty cells.

use crate::model::Snapshot;

/// One second of sensors.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SensorRow {
    pub t_ms: f64,
    pub fps: Option<f32>,
    pub frame_time_ms: Option<f32>,
    pub low1_fps: Option<f32>,
    pub cpu_load_pct: Option<f32>,
    pub cpu_max_core_pct: Option<f32>,
    pub cpu_clock_mhz: Option<f32>,
    pub cpu_temp_c: Option<f32>,
    pub cpu_power_w: Option<f32>,
    pub gpu_load_pct: Option<f32>,
    pub gpu_clock_mhz: Option<f32>,
    pub gpu_temp_c: Option<f32>,
    pub gpu_hotspot_c: Option<f32>,
    pub gpu_power_w: Option<f32>,
    pub vram_used_mb: Option<f32>,
    pub ram_used_mb: Option<f32>,
    pub game_ram_mb: Option<f32>,
    pub ping_ms: Option<f32>,
    /// Frames the game rendered a second, when Frame Generation adds others to `fps`.
    pub rendered_fps: Option<f32>,
}

impl SensorRow {
    pub fn from_snapshot(s: &Snapshot) -> Self {
        let gpu = s.gpu.as_ref();
        Self {
            t_ms: s.t_ms,
            fps: s.frames.avg_fps,
            frame_time_ms: s.frames.frame_time_ms,
            low1_fps: s.frames.low1_fps,
            cpu_load_pct: s.cpu.load_pct,
            cpu_max_core_pct: s.cpu.max_core_load_pct,
            cpu_clock_mhz: s.cpu.clock_mhz,
            cpu_temp_c: s.cpu.temp_c.value,
            cpu_power_w: s.cpu.power_w.value,
            gpu_load_pct: gpu.and_then(|g| g.load_pct.value),
            gpu_clock_mhz: gpu.and_then(|g| g.clock_mhz),
            gpu_temp_c: gpu.and_then(|g| g.temp_c.value),
            gpu_hotspot_c: gpu.and_then(|g| g.hotspot_c.value),
            gpu_power_w: gpu.and_then(|g| g.power_w),
            vram_used_mb: gpu.and_then(|g| g.vram_used_mb),
            ram_used_mb: Some(s.ram.used_mb),
            game_ram_mb: s.ram.game_mb,
            ping_ms: s.net.ping.ping_ms,
            rendered_fps: s.frames.rendered_fps,
        }
    }
}

pub const SENSORS_HEADER: &str = "time_s,fps,frame_time_ms,low1_fps,cpu_load_pct,cpu_max_core_pct,cpu_clock_mhz,\
cpu_temp_c,cpu_power_w,gpu_load_pct,gpu_clock_mhz,gpu_temp_c,gpu_hotspot_c,gpu_power_w,vram_used_mb,ram_used_mb,\
game_ram_mb,ping_ms,rendered_fps";

pub fn sensors_csv(rows: &[SensorRow]) -> String {
    let t0 = rows.first().map_or(0.0, |r| r.t_ms);
    let mut out = String::with_capacity(rows.len() * 100 + 256);
    out.push_str(SENSORS_HEADER);
    out.push('\n');
    for r in rows {
        let cells = [
            format!("{:.1}", (r.t_ms - t0) / 1000.0),
            opt(r.fps, 1),
            opt(r.frame_time_ms, 2),
            opt(r.low1_fps, 1),
            opt(r.cpu_load_pct, 1),
            opt(r.cpu_max_core_pct, 1),
            opt(r.cpu_clock_mhz, 0),
            opt(r.cpu_temp_c, 1),
            opt(r.cpu_power_w, 1),
            opt(r.gpu_load_pct, 1),
            opt(r.gpu_clock_mhz, 0),
            opt(r.gpu_temp_c, 1),
            opt(r.gpu_hotspot_c, 1),
            opt(r.gpu_power_w, 1),
            opt(r.vram_used_mb, 0),
            opt(r.ram_used_mb, 0),
            opt(r.game_ram_mb, 0),
            opt(r.ping_ms, 1),
            opt(r.rendered_fps, 1),
        ];
        out.push_str(&cells.join(","));
        out.push('\n');
    }
    out
}

fn opt(v: Option<f32>, decimals: usize) -> String {
    v.filter(|v| v.is_finite()).map_or(String::new(), |v| format!("{v:.decimals$}"))
}

/// "Counter-Strike 2 2026-10-18T09-05-03Z recording": safe as a Windows file name and sorted by time.
pub fn file_stem(game_name: &str, stamp: &str, what: &str) -> String {
    let game: String = game_name
        .chars()
        .map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { '_' } else { c })
        .collect::<String>()
        .trim()
        .trim_end_matches('.')
        .chars()
        .take(60)
        .collect();
    let game = if game.is_empty() { "Game".to_owned() } else { game };
    format!("{game} {stamp} {what}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sensor_rows_have_one_cell_per_column() {
        let rows = [
            SensorRow {
                t_ms: 5000.0,
                fps: Some(240.4),
                cpu_temp_c: Some(f32::NAN),
                ram_used_mb: Some(14_000.0),
                ..Default::default()
            },
            SensorRow { t_ms: 6000.0, ..Default::default() },
        ];
        let csv = sensors_csv(&rows);
        let columns = SENSORS_HEADER.split(',').count();
        for line in csv.lines() {
            assert_eq!(line.split(',').count(), columns, "{line}");
        }
        assert!(csv.lines().nth(1).unwrap().starts_with("0.0,240.4,"));
        assert!(csv.lines().nth(2).unwrap().starts_with("1.0,,"));
    }

    #[test]
    fn file_names_are_safe() {
        assert_eq!(
            file_stem("Half-Life: Alyx", "2026-10-18T09-05-03Z", "frames"),
            "Half-Life_ Alyx 2026-10-18T09-05-03Z frames"
        );
        assert_eq!(file_stem("  ...", "s", "x"), "Game s x");
    }
}
