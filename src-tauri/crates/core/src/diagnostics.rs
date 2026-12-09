//! Crash files and the "Copy diagnostics" text users paste into bug reports.
//! Neither contains the user's name or home folder: [`scrub`] replaces them.

/// Facts about this PC and FrameCulprit for a bug report.
#[derive(Debug, Clone, Default)]
pub struct DiagInfo {
    pub version: String,
    /// "Windows 11 24H2 (build 26100.2314)".
    pub windows: String,
    pub cpu: Option<String>,
    /// Name and driver version of each graphics adapter.
    pub gpus: Vec<(String, Option<String>)>,
    pub ram_gb: Option<f32>,
    pub admin: bool,
    pub pawn_io: Option<String>,
    pub driver_disabled: bool,
    pub sensors: String,
    pub frame_capture: bool,
    pub game: Option<String>,
    /// "off", "on, stock" or "on: +50 MHz core, fans controlled": crashes while tuned are worth knowing about.
    pub tuning: String,
    /// What works on this PC, one line each ("Clips: Windows Graphics Capture yes, ..."), for beta reports.
    pub features: Vec<String>,
    /// File name and contents of the newest crash file.
    pub last_crash: Option<(String, String)>,
}

/// The text "Copy diagnostics" puts on the clipboard.
pub fn format(info: &DiagInfo) -> String {
    let yes_no = |b: bool| if b { "yes" } else { "no" };
    let mut s = format!("FrameCulprit {}\n", info.version);
    s += &format!("Windows: {}\n", info.windows);
    s += &format!("CPU: {}\n", info.cpu.as_deref().unwrap_or("unknown"));
    if info.gpus.is_empty() {
        s += "GPU: unknown\n";
    }
    for (name, driver) in &info.gpus {
        s += &format!("GPU: {name} (driver {})\n", driver.as_deref().unwrap_or("unknown"));
    }
    if let Some(gb) = info.ram_gb {
        s += &format!("RAM: {gb:.0} GB\n");
    }
    s += &format!("Admin: {}\n", yes_no(info.admin));
    s += &format!(
        "PawnIO: {}{}\n",
        info.pawn_io.as_deref().map_or("not installed".to_owned(), |v| format!("v{v}")),
        if info.driver_disabled { " (turned off in settings)" } else { "" }
    );
    s += &format!("Sensor helper: {}\n", info.sensors);
    s += &format!("Frame capture allowed: {}\n", yes_no(info.frame_capture));
    s += &format!("Game running: {}\n", info.game.as_deref().unwrap_or("none"));
    s += &format!("Tuning: {}\n", info.tuning);
    for f in &info.features {
        s += &format!("{f}\n");
    }
    match &info.last_crash {
        Some((name, text)) => s += &format!("\nLast crash ({name}):\n{}\n", text.trim_end()),
        None => s += "Last crash: none\n",
    }
    s
}

/// Names Windows by its build number: Windows 11 still calls itself "Windows 10" in the registry.
pub fn windows_name(build: Option<u32>, ubr: Option<u32>, display_version: Option<&str>) -> String {
    let Some(build) = build else { return "unknown".into() };
    let name = if build >= 22000 { "Windows 11" } else { "Windows 10" };
    let release = display_version.map(|v| format!(" {v}")).unwrap_or_default();
    let ubr = ubr.map(|u| format!(".{u}")).unwrap_or_default();
    format!("{name}{release} (build {build}{ubr})")
}

/// Removes the user's home folder and name from text that goes into a bug report.
pub fn scrub(text: &str, home: Option<&str>, user: Option<&str>) -> String {
    let mut out = text.to_owned();
    if let Some(home) = home.filter(|h| h.len() > 3) {
        out = replace_ignore_case(&out, home, "%USERPROFILE%");
    }
    if let Some(user) = user.filter(|u| u.len() >= 3) {
        out = replace_ignore_case(&out, user, "<user>");
    }
    out
}

fn replace_ignore_case(text: &str, needle: &str, with: &str) -> String {
    let lower = text.to_lowercase();
    let needle_lower = needle.to_lowercase();
    // Lower-casing can change byte lengths for some scripts; only replace when it didn't.
    if lower.len() != text.len() || needle_lower.len() != needle.len() {
        return text.replace(needle, with);
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = 0;
    for (i, _) in lower.match_indices(&needle_lower) {
        if i < rest {
            continue;
        }
        out.push_str(&text[rest..i]);
        out.push_str(with);
        rest = i + needle.len();
    }
    out.push_str(&text[rest..]);
    out
}

/// The contents of a crash file.
pub fn crash_report(version: &str, when: &str, thread: &str, message: &str, location: &str, backtrace: &str) -> String {
    format!(
        "FrameCulprit {version} crashed at {when}\nThread: {thread}\nMessage: {message}\nLocation: {location}\n\nBacktrace:\n{backtrace}\n"
    )
}

/// `2026-10-18T09-05-03Z` for unix seconds: safe in file names and sorts by time.
pub fn file_timestamp(unix_s: u64) -> String {
    let (y, m, d) = civil_from_days((unix_s / 86_400) as i64);
    let s = unix_s % 86_400;
    format!("{y:04}-{m:02}-{d:02}T{:02}-{:02}-{:02}Z", s / 3600, s / 60 % 60, s % 60)
}

/// Days since 1970-01-01 to a calendar date (Howard Hinnant's algorithm).
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_windows_by_build() {
        assert_eq!(windows_name(Some(26100), Some(2314), Some("24H2")), "Windows 11 24H2 (build 26100.2314)");
        assert_eq!(windows_name(Some(19045), None, Some("22H2")), "Windows 10 22H2 (build 19045)");
        assert_eq!(windows_name(None, None, None), "unknown");
    }

    #[test]
    fn scrubs_home_folder_and_user_name() {
        let text = r"panicked at C:\Users\Rocke\AppData\Local\x: user rocke not found";
        assert_eq!(
            scrub(text, Some(r"C:\Users\rocke"), Some("rocke")),
            r"panicked at %USERPROFILE%\AppData\Local\x: user <user> not found"
        );
        assert_eq!(scrub("ab", Some(""), Some("ab")), "ab", "very short names are left alone");
    }

    #[test]
    fn diagnostics_list_the_basics() {
        let text = format(&DiagInfo {
            version: "1.0.0".into(),
            windows: "Windows 11 24H2 (build 26100.1)".into(),
            cpu: Some("Intel(R) Core(TM) i5-14400".into()),
            gpus: vec![("NVIDIA GeForce RTX 3060".into(), Some("32.0.15.6094".into()))],
            ram_gb: Some(31.8),
            pawn_io: Some("2.2.0".into()),
            sensors: "running".into(),
            frame_capture: true,
            ..Default::default()
        });
        assert!(text.starts_with("FrameCulprit 1.0.0\nWindows: Windows 11"));
        assert!(text.contains("GPU: NVIDIA GeForce RTX 3060 (driver 32.0.15.6094)"));
        assert!(text.contains("RAM: 32 GB"));
        assert!(text.contains("PawnIO: v2.2.0\n"));
        assert!(text.contains("Admin: no"));
        let text = format(&DiagInfo { features: vec!["Clips: capture yes".into()], ..Default::default() });
        assert!(text.contains("\nClips: capture yes\n"));
        assert!(text.ends_with("Last crash: none\n"));
    }

    #[test]
    fn timestamps_are_calendar_dates() {
        assert_eq!(file_timestamp(0), "1970-01-01T00-00-00Z");
        assert_eq!(file_timestamp(1_792_314_303), "2026-10-18T09-05-03Z");
        assert_eq!(file_timestamp(951_782_400), "2000-02-29T00-00-00Z");
    }
}
