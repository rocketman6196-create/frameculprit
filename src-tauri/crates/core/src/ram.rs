//! Splits used RAM into Game, Apps and Windows, and flags paging.

use std::collections::{HashMap, HashSet};

use crate::footprint::ProcessInfo;
use crate::model::AppUsage;

const MB: f64 = 1024.0 * 1024.0;

/// Processes in the user's session that belong to Windows rather than to an app the user chose to run.
const WINDOWS_PROCESSES: &[&str] = &[
    "system",
    "registry",
    "smss.exe",
    "csrss.exe",
    "wininit.exe",
    "winlogon.exe",
    "services.exe",
    "lsass.exe",
    "svchost.exe",
    "dwm.exe",
    "fontdrvhost.exe",
    "sihost.exe",
    "ctfmon.exe",
    "explorer.exe",
    "taskhostw.exe",
    "runtimebroker.exe",
    "shellexperiencehost.exe",
    "startmenuexperiencehost.exe",
    "searchhost.exe",
    "textinputhost.exe",
    "applicationframehost.exe",
    "dllhost.exe",
    "conhost.exe",
    "securityhealthsystray.exe",
    "memory compression",
    "widgets.exe",
    "lockapp.exe",
    "useroobebroker.exe",
];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RamSplit {
    pub game_mb: Option<f32>,
    pub apps_mb: f32,
    pub windows_mb: f32,
}

pub fn is_windows_process(p: &ProcessInfo) -> bool {
    if p.pid <= 4 || p.session_id == 0 {
        return true;
    }
    is_windows_name(&p.name)
}

/// A process name that is part of Windows, for one that isn't running now.
pub fn is_windows_name(name: &str) -> bool {
    WINDOWS_PROCESSES.contains(&name.to_ascii_lowercase().as_str())
}

/// Game and Apps are the private working sets of those processes. Windows is everything else that is in use:
/// system processes plus memory no process owns (kernel, drivers, shared pages). This way the three parts
/// always add up to the used total.
pub fn split(used_bytes: u64, processes: &[ProcessInfo], game_pid: Option<u32>) -> RamSplit {
    let mut game = 0u64;
    let mut apps = 0u64;
    for p in processes {
        if Some(p.pid) == game_pid {
            game += p.private_working_set;
        } else if !is_windows_process(p) {
            apps += p.private_working_set;
        }
    }

    // Private working sets can briefly exceed "used" (they're sampled at different instants); scale down
    // rather than show a negative Windows share.
    let owned = game + apps;
    let (game, apps) = if owned > used_bytes && owned > 0 {
        let k = used_bytes as f64 / owned as f64;
        ((game as f64 * k) as u64, (apps as f64 * k) as u64)
    } else {
        (game, apps)
    };
    let windows = used_bytes.saturating_sub(game + apps);

    RamSplit {
        game_mb: game_pid.map(|_| (game as f64 / MB) as f32),
        apps_mb: (apps as f64 / MB) as f32,
        windows_mb: (windows as f64 / MB) as f32,
    }
}

/// The app outside Windows using the most private memory, with all its processes added up (a browser runs
/// dozens). The game and FrameCulprit's own processes are left out.
pub fn top_app(processes: &[ProcessInfo], game_pid: Option<u32>, own: &HashSet<u32>) -> Option<AppUsage> {
    let mut by_name: HashMap<String, (&str, u64, u32)> = HashMap::new();
    for p in processes {
        if Some(p.pid) == game_pid || own.contains(&p.pid) || is_windows_process(p) {
            continue;
        }
        let e = by_name.entry(p.name.to_ascii_lowercase()).or_insert((&p.name, 0, 0));
        e.1 += p.private_working_set;
        e.2 += 1;
    }
    by_name
        .into_values()
        .max_by_key(|(_, bytes, _)| *bytes)
        .filter(|(_, bytes, _)| *bytes > 0)
        .map(|(name, bytes, n)| AppUsage { name: name.to_owned(), mb: (bytes as f64 / MB) as f32, processes: n })
}

/// Windows pages are 4 KiB.
pub fn paging_mb_s(pages_input_per_sec: f64) -> f32 {
    (pages_input_per_sec.max(0.0) * 4096.0 / MB) as f32
}

/// Below this, page reads are normal background noise rather than RAM pressure.
pub const PAGING_ACTIVE_MB_S: f32 = 1.0;
/// Windows' counter doesn't say why a page was read. Opening a file or starting a program counts too, and a game that
/// streams its world does that all the time. So reads only mean a shortage when little RAM is left.
pub const PAGING_MIN_USED_PCT: f32 = 85.0;

/// Whether Windows is reading memory back because RAM ran short.
pub fn paging_active(mb_s: Option<f32>, used_pct: f32) -> bool {
    used_pct >= PAGING_MIN_USED_PCT && mb_s.is_some_and(|p| p >= PAGING_ACTIVE_MB_S)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(pid: u32, name: &str, session: u32, mb: u64) -> ProcessInfo {
        ProcessInfo {
            pid,
            parent_pid: 0,
            name: name.into(),
            session_id: session,
            create_time: 0,
            cpu_time: 0,
            private_working_set: mb * 1024 * 1024,
            io_bytes: 0,
        }
    }

    #[test]
    fn classifies_services_and_shell_as_windows() {
        assert!(is_windows_process(&p(4, "System", 0, 0)));
        assert!(is_windows_process(&p(900, "anything.exe", 0, 0)));
        assert!(is_windows_process(&p(901, "Explorer.EXE", 1, 0)));
        assert!(!is_windows_process(&p(902, "chrome.exe", 1, 0)));
    }

    #[test]
    fn parts_add_up_to_used() {
        let ps = vec![
            p(4, "System", 0, 100),
            p(10, "chrome.exe", 1, 2000),
            p(11, "discord.exe", 1, 500),
            p(12, "cs2.exe", 1, 3000),
            p(13, "dwm.exe", 1, 200),
        ];
        let used = 8000 * 1024 * 1024;
        let s = split(used, &ps, Some(12));
        assert_eq!(s.game_mb, Some(3000.0));
        assert_eq!(s.apps_mb, 2500.0);
        assert_eq!(s.windows_mb, 2500.0);
        assert_eq!(s.game_mb.unwrap() + s.apps_mb + s.windows_mb, 8000.0);
    }

    #[test]
    fn no_game_means_no_game_share() {
        let ps = vec![p(10, "chrome.exe", 1, 1000)];
        let s = split(4000 * 1024 * 1024, &ps, None);
        assert_eq!(s.game_mb, None);
        assert_eq!(s.apps_mb, 1000.0);
        assert_eq!(s.windows_mb, 3000.0);
    }

    #[test]
    fn oversubscribed_private_sets_are_scaled_not_negative() {
        let ps = vec![p(10, "a.exe", 1, 3000), p(11, "b.exe", 1, 3000)];
        let s = split(3000 * 1024 * 1024, &ps, None);
        assert_eq!(s.windows_mb, 0.0);
        assert!((s.apps_mb - 3000.0).abs() < 1.0);
    }

    #[test]
    fn top_app_adds_up_processes_and_skips_game_windows_and_frameculprit() {
        let ps = vec![
            p(10, "chrome.exe", 1, 700),
            p(11, "Chrome.exe", 1, 900),
            p(12, "discord.exe", 1, 1200),
            p(13, "cs2.exe", 1, 5000),
            p(14, "explorer.exe", 1, 3000),
            p(15, "msedgewebview2.exe", 1, 4000),
        ];
        let own = HashSet::from([15]);
        let top = top_app(&ps, Some(13), &own).unwrap();
        assert_eq!(top.name, "chrome.exe");
        assert_eq!(top.mb, 1600.0);
        assert_eq!(top.processes, 2);
        assert_eq!(top_app(&[], None, &own), None);
    }

    #[test]
    fn paging_converts_pages_to_megabytes() {
        assert_eq!(paging_mb_s(256.0), 1.0);
        assert_eq!(paging_mb_s(-5.0), 0.0);
    }

    #[test]
    fn page_reads_only_count_as_paging_when_ram_is_nearly_full() {
        assert!(!paging_active(Some(200.0), 81.0), "a game loading files with RAM to spare");
        assert!(paging_active(Some(1.0), 85.0));
        assert!(!paging_active(Some(0.9), 95.0), "background noise");
        assert!(!paging_active(None, 95.0));
    }
}
