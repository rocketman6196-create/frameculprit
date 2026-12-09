//! Parses PresentMon console CSV output (one row per presented frame).
//!
//! Columns are looked up by header name, so a PresentMon update that reorders or adds columns doesn't break us.
//! Recorded against PresentMon 2.6.0 (see `tests/fixtures/presentmon-2.6.0.csv`).

use serde::Serialize;
use ts_rs::TS;

/// How Windows put the game's frames on screen. Decides whether a borderless overlay can appear on top.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum PresentMode {
    /// "Hardware: Legacy Flip" / "Legacy Copy to front buffer": the game owns the screen.
    ExclusiveFullscreen,
    /// "Hardware: Independent Flip" or "Hardware Composed: Independent Flip": borderless or windowed,
    /// but presented directly with no extra latency.
    IndependentFlip,
    /// "Composed: Flip" / "Composed: Copy …": composed by the desktop window manager (adds a frame of latency).
    Composed,
    Unknown,
}

impl PresentMode {
    pub fn parse(s: &str) -> Self {
        let s = s.trim();
        if s.starts_with("Hardware: Legacy") {
            Self::ExclusiveFullscreen
        } else if s.contains("Independent Flip") {
            Self::IndependentFlip
        } else if s.starts_with("Composed") {
            Self::Composed
        } else {
            Self::Unknown
        }
    }
}

/// One frame from PresentMon.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrameRecord {
    pub pid: u32,
    /// Present time since the capture started, in ms.
    pub time_ms: f64,
    /// When the frame's CPU work started, on the system's performance-counter clock in ms (QPC ÷ frequency).
    /// Only present with `--qpc_time_ms`; lets frames be lined up with FrameCulprit's own activity samples.
    pub qpc_ms: Option<f64>,
    /// CPU frame time: start of this frame to start of the next (what FPS counters report).
    pub frame_ms: f64,
    pub cpu_busy_ms: Option<f64>,
    pub gpu_busy_ms: Option<f64>,
    /// `false` when the frame was dropped and never reached the screen.
    pub displayed: bool,
    pub present_mode: PresentMode,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CsvSchema {
    columns: usize,
    pid: usize,
    time: usize,
    /// `TimeInSeconds` instead of `TimeInMs` (PresentMon writes seconds when a QPC time unit is chosen).
    time_in_seconds: bool,
    qpc_ms: Option<usize>,
    frame: usize,
    /// Fallback frame-time column for PresentMon versions without MsBetweenAppStart.
    between_presents: Option<usize>,
    cpu_busy: Option<usize>,
    gpu_busy: Option<usize>,
    until_displayed: Option<usize>,
    present_mode: Option<usize>,
}

impl CsvSchema {
    /// Reads the header row. Returns `None` if the columns we can't do without are missing.
    pub fn from_header(header: &str) -> Option<Self> {
        let names: Vec<&str> = header.trim().split(',').map(str::trim).collect();
        let find = |name: &str| names.iter().position(|n| n.eq_ignore_ascii_case(name));

        let between_presents = find("MsBetweenPresents");
        let frame = find("MsBetweenAppStart").or(between_presents)?;
        let (time, time_in_seconds) = match find("TimeInMs") {
            Some(i) => (i, false),
            None => (find("TimeInSeconds")?, true),
        };
        // 2.6.0 names it CPUStartQPCTimeInMs, newer versions CPUStartQPCTime. (Plain CPUStartQPC is raw ticks.)
        let qpc_ms = names.iter().position(|n| n.to_ascii_lowercase().starts_with("cpustartqpctime"));
        Some(Self {
            columns: names.len(),
            pid: find("ProcessID")?,
            time,
            time_in_seconds,
            qpc_ms,
            frame,
            between_presents,
            cpu_busy: find("MsCPUBusy"),
            gpu_busy: find("MsGPUBusy"),
            until_displayed: find("MsUntilDisplayed"),
            present_mode: find("PresentMode"),
        })
    }

    pub fn parse(&self, line: &str) -> Option<FrameRecord> {
        let line = line.trim_end();
        if line.is_empty() {
            return None;
        }
        let mut fields: Vec<&str> = line.split(',').collect();
        // Application is the first column and is the only one that could contain a comma.
        if fields.len() > self.columns {
            let extra = fields.len() - self.columns;
            fields.drain(1..=extra);
        }
        if fields.len() != self.columns {
            return None;
        }

        let num = |i: usize| fields[i].trim().parse::<f64>().ok().filter(|v| v.is_finite());
        let frame_ms = num(self.frame)
            .filter(|v| *v > 0.0)
            .or_else(|| self.between_presents.and_then(num).filter(|v| *v > 0.0))?;

        Some(FrameRecord {
            pid: fields[self.pid].trim().parse().ok()?,
            time_ms: num(self.time)? * if self.time_in_seconds { 1000.0 } else { 1.0 },
            qpc_ms: self.qpc_ms.and_then(num),
            frame_ms,
            cpu_busy_ms: self.cpu_busy.and_then(num),
            gpu_busy_ms: self.gpu_busy.and_then(num),
            // PresentMon writes "NA" for frames that were never displayed.
            displayed: self.until_displayed.is_none_or(|i| num(i).is_some()),
            present_mode: self.present_mode.map_or(PresentMode::Unknown, |i| PresentMode::parse(fields[i])),
        })
    }
}

/// What PresentMon's stderr means for the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PresentMonError {
    /// Needs admin or membership in "Performance Log Users".
    AccessDenied,
    Other,
}

pub fn classify_stderr(stderr: &str) -> Option<PresentMonError> {
    let s = stderr.to_ascii_lowercase();
    if s.contains("access denied") || s.contains("performance log users") && s.contains("error") {
        Some(PresentMonError::AccessDenied)
    } else if s.contains("error:") {
        Some(PresentMonError::Other)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = include_str!("../tests/fixtures/presentmon-2.6.0.csv");

    fn rows() -> (CsvSchema, Vec<FrameRecord>) {
        let mut lines = FIXTURE.lines();
        let schema = CsvSchema::from_header(lines.next().unwrap()).expect("schema");
        let rows = lines.filter_map(|l| schema.parse(l)).collect();
        (schema, rows)
    }

    #[test]
    fn parses_every_row_of_a_real_capture() {
        let (_, rows) = rows();
        assert_eq!(rows.len(), FIXTURE.lines().count() - 1);
    }

    #[test]
    fn reads_frame_time_from_ms_between_app_start() {
        let (_, rows) = rows();
        let first = rows[0];
        assert_eq!(first.pid, 2092);
        assert!((first.time_ms - 30.4643).abs() < 1e-9);
        assert!((first.frame_ms - 19.2338).abs() < 1e-9);
        assert_eq!(first.gpu_busy_ms, Some(2.6386));
        assert_eq!(first.present_mode, PresentMode::ExclusiveFullscreen);
        assert!(first.displayed);
        assert_eq!(first.qpc_ms, None, "the fixture was recorded without --qpc_time_ms");
    }

    #[test]
    fn classifies_present_modes() {
        let (_, rows) = rows();
        let cursor = rows.iter().find(|r| r.pid == 7320).unwrap();
        assert_eq!(cursor.present_mode, PresentMode::Composed);
        assert_eq!(PresentMode::parse("Hardware: Independent Flip"), PresentMode::IndependentFlip);
        assert_eq!(PresentMode::parse("Hardware Composed: Independent Flip"), PresentMode::IndependentFlip);
        assert_eq!(PresentMode::parse("Hardware: Legacy Copy to front buffer"), PresentMode::ExclusiveFullscreen);
        assert_eq!(PresentMode::parse("Other"), PresentMode::Unknown);
    }

    #[test]
    fn na_until_displayed_means_dropped() {
        let header = "Application,ProcessID,TimeInMs,MsBetweenAppStart,MsUntilDisplayed,PresentMode";
        let s = CsvSchema::from_header(header).unwrap();
        let r = s.parse("game.exe,10,5.0,4.2,NA,Composed: Flip").unwrap();
        assert!(!r.displayed);
        assert_eq!(r.frame_ms, 4.2);
    }

    #[test]
    fn application_names_with_commas_still_parse() {
        let header = "Application,ProcessID,TimeInMs,MsBetweenAppStart";
        let s = CsvSchema::from_header(header).unwrap();
        let r = s.parse("odd,name.exe,10,5.0,4.2").unwrap();
        assert_eq!(r.pid, 10);
    }

    #[test]
    fn falls_back_to_ms_between_presents() {
        let header = "Application,ProcessID,TimeInMs,MsBetweenPresents";
        let s = CsvSchema::from_header(header).unwrap();
        assert_eq!(s.parse("g.exe,1,1.0,6.9").unwrap().frame_ms, 6.9);
    }

    #[test]
    fn reads_qpc_time_and_seconds_from_a_qpc_capture() {
        // `--qpc_time_ms` switches the time column to seconds and adds the CPU start on the QPC clock.
        let header = "Application,ProcessID,TimeInSeconds,MsBetweenAppStart,CPUStartQPCTimeInMs";
        let s = CsvSchema::from_header(header).unwrap();
        let r = s.parse("g.exe,1,2.5,6.9,123456789.1250").unwrap();
        assert_eq!(r.time_ms, 2500.0);
        assert_eq!(r.qpc_ms, Some(123456789.125));
        let newer = CsvSchema::from_header("Application,ProcessID,TimeInMs,MsBetweenAppStart,CPUStartQPCTime").unwrap();
        assert_eq!(newer.parse("g.exe,1,1.0,6.9,42.5").unwrap().qpc_ms, Some(42.5));
        let ticks = CsvSchema::from_header("Application,ProcessID,TimeInMs,MsBetweenAppStart,CPUStartQPC").unwrap();
        assert_eq!(ticks.parse("g.exe,1,1.0,6.9,4250000").unwrap().qpc_ms, None, "raw ticks are not ms");
    }

    #[test]
    fn rejects_headers_without_required_columns_and_bad_rows() {
        assert!(CsvSchema::from_header("Application,TimeInMs").is_none());
        let s = CsvSchema::from_header("Application,ProcessID,TimeInMs,MsBetweenAppStart").unwrap();
        assert!(s.parse("g.exe,1,1.0").is_none());
        assert!(s.parse("g.exe,x,1.0,2.0").is_none());
        assert!(s.parse("g.exe,1,1.0,0").is_none(), "zero frame time is not a frame");
    }

    #[test]
    fn recognises_access_denied() {
        let stderr = "error: failed to start trace session: access denied.\n       PresentMon requires either administrative privileges or to be run by a user in the\n       \"Performance Log Users\" user group.";
        assert_eq!(classify_stderr(stderr), Some(PresentMonError::AccessDenied));
        assert_eq!(classify_stderr("warning: something"), None);
        assert_eq!(classify_stderr("error: invalid argument"), Some(PresentMonError::Other));
    }
}
