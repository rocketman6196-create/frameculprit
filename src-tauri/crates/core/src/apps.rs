//! Background apps: what else is running while you play, how much it's likely costing the game, and whether
//! FrameCulprit may close it.
//!
//! Processes are grouped by name (a browser is one app, not forty processes). CPU and GPU are averaged over the
//! last 10 seconds so the table doesn't jump around. Impact compares each app's use with fixed thresholds that
//! tighten for whatever the game is short of right now: CPU when it's CPU-bound, GPU when it's GPU-bound, RAM
//! under RAM pressure. Windows' own processes, the game and FrameCulprit never appear.

use std::collections::{HashMap, HashSet, VecDeque};

use crate::footprint::ProcessInfo;
use crate::games::display_name_from_exe;
use crate::model::{AppAction, AppRow, AppsView, Impact, Protection, VerdictKind};
use crate::ram::is_windows_process;

/// CPU and GPU are averaged over this many 1-second samples.
const HISTORY: usize = 10;
/// The table never lists more than this.
pub const MAX_ROWS: usize = 30;
const MB: f32 = 1024.0 * 1024.0;

/// Closing these ends the match or gets the game kicked, so they're protected whatever the user's list says.
const ANTI_CHEAT: &[&str] = &[
    "vgc.exe",
    "vgtray.exe",
    "easyanticheat.exe",
    "easyanticheat_eos.exe",
    "beservice.exe",
    "beservice_x64.exe",
    "faceit.exe",
    "faceitclient.exe",
    "faceitservice.exe",
    "eaanticheat.gameservice.exe",
];

/// Game launchers. Protected while a game runs; closing one can take the game with it.
const LAUNCHERS: &[&str] = &[
    "steam.exe",
    "steamwebhelper.exe",
    "steamservice.exe",
    "epicgameslauncher.exe",
    "epicwebhelper.exe",
    "riotclientservices.exe",
    "riotclientux.exe",
    "riotclientuxrender.exe",
    "riotclientcrashhandler.exe",
    "riot client.exe",
    "battle.net.exe",
    "eadesktop.exe",
    "eabackgroundservice.exe",
    "origin.exe",
    "originwebhelperservice.exe",
    "upc.exe",
    "ubisoftconnect.exe",
    "uplaywebcore.exe",
    "galaxyclient.exe",
    "galaxyclient helper.exe",
    "xboxpcapp.exe",
    "rockstarlauncher.exe",
    "rockstarservice.exe",
    "socialclubhelper.exe",
];

/// The protected list a new install starts with: voice chat, antivirus and audio software. The user can edit it.
pub const DEFAULT_PROTECTED: &[(&str, Protection)] = &[
    ("Discord.exe", Protection::Chat),
    ("DiscordPTB.exe", Protection::Chat),
    ("DiscordCanary.exe", Protection::Chat),
    ("MsMpEng.exe", Protection::Antivirus),
    ("NisSrv.exe", Protection::Antivirus),
    ("AvastUI.exe", Protection::Antivirus),
    ("AvastSvc.exe", Protection::Antivirus),
    ("AVGUI.exe", Protection::Antivirus),
    ("AVGSvc.exe", Protection::Antivirus),
    ("avp.exe", Protection::Antivirus),
    ("avpui.exe", Protection::Antivirus),
    ("bdagent.exe", Protection::Antivirus),
    ("bdservicehost.exe", Protection::Antivirus),
    ("vsserv.exe", Protection::Antivirus),
    ("egui.exe", Protection::Antivirus),
    ("ekrn.exe", Protection::Antivirus),
    ("mcshield.exe", Protection::Antivirus),
    ("McUICnt.exe", Protection::Antivirus),
    ("mfemms.exe", Protection::Antivirus),
    ("NortonUI.exe", Protection::Antivirus),
    ("NortonSvc.exe", Protection::Antivirus),
    ("mbam.exe", Protection::Antivirus),
    ("mbamtray.exe", Protection::Antivirus),
    ("MBAMService.exe", Protection::Antivirus),
    ("WRSA.exe", Protection::Antivirus),
    ("SophosUI.exe", Protection::Antivirus),
    ("RtkAudUService64.exe", Protection::Audio),
    ("RAVBg64.exe", Protection::Audio),
    ("RAVCpl64.exe", Protection::Audio),
    ("RtkNGUI64.exe", Protection::Audio),
    ("NahimicSvc64.exe", Protection::Audio),
    ("Nahimic3.exe", Protection::Audio),
    ("WavesSvc64.exe", Protection::Audio),
    ("WavesSysSvc64.exe", Protection::Audio),
    ("DolbyDAX2API.exe", Protection::Audio),
    ("NVIDIA Broadcast.exe", Protection::Audio),
    ("voicemeeter.exe", Protection::Audio),
    ("voicemeeterpro.exe", Protection::Audio),
    ("voicemeeter8.exe", Protection::Audio),
    ("voicemeeter8x64.exe", Protection::Audio),
    ("SteelSeriesSonar.exe", Protection::Audio),
    ("SteelSeriesGG.exe", Protection::Audio),
    ("FxSound.exe", Protection::Audio),
];

/// Sync clients get "Close until game ends": closed now, reopened when the game exits.
const SYNC_CLIENTS: &[&str] = &[
    "onedrive.exe",
    "dropbox.exe",
    "googledrivefs.exe",
    "iclouddrive.exe",
    "icloudservices.exe",
    "megasync.exe",
    "box.exe",
    "pcloud.exe",
    "nextcloud.exe",
    "owncloud.exe",
    "synctrayzor.exe",
];

/// Apps where closing could lose unsaved work or end a recording. They can be closed one at a time, but never
/// by "Close all safe".
const UNSAVED_WORK: &[&str] = &[
    "winword.exe",
    "excel.exe",
    "powerpnt.exe",
    "outlook.exe",
    "onenote.exe",
    "msaccess.exe",
    "notepad.exe",
    "notepad++.exe",
    "wordpad.exe",
    "code.exe",
    "cursor.exe",
    "devenv.exe",
    "idea64.exe",
    "pycharm64.exe",
    "rider64.exe",
    "sublime_text.exe",
    "photoshop.exe",
    "illustrator.exe",
    "afterfx.exe",
    "adobe premiere pro.exe",
    "blender.exe",
    "resolve.exe",
    "obs64.exe",
    "streamlabs obs.exe",
    "audacity.exe",
    "krita.exe",
    "acrobat.exe",
    "soffice.bin",
    "figma.exe",
    "unity.exe",
    "unrealeditor.exe",
];

pub fn default_protected() -> Vec<String> {
    DEFAULT_PROTECTED.iter().map(|(n, _)| (*n).to_owned()).collect()
}

fn is_in(list: &[&str], key: &str) -> bool {
    list.contains(&key)
}

pub fn is_sync_client(key: &str) -> bool {
    is_in(SYNC_CLIENTS, key)
}

/// Thresholds as (medium, high) for each resource; the one the game is short of counts at half.
struct Thresholds {
    cpu: (f32, f32),
    gpu: (f32, f32),
    ram_mb: (f32, f32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Focus {
    Cpu,
    Gpu,
    Ram,
}

fn focus(kind: Option<VerdictKind>) -> Option<Focus> {
    match kind? {
        VerdictKind::CpuBound => Some(Focus::Cpu),
        VerdictKind::GpuBound | VerdictKind::VramFull => Some(Focus::Gpu),
        VerdictKind::RamPressure => Some(Focus::Ram),
        _ => None,
    }
}

fn thresholds(f: Option<Focus>) -> Thresholds {
    let half = |(m, h): (f32, f32), on: bool| if on { (m / 2.0, h / 2.0) } else { (m, h) };
    Thresholds {
        // Share of total CPU: on 16 threads one full core is 6.25%.
        cpu: half((2.0, 6.0), f == Some(Focus::Cpu)),
        gpu: half((3.0, 10.0), f == Some(Focus::Gpu)),
        ram_mb: if f == Some(Focus::Ram) { (300.0, 1000.0) } else { (500.0, 2000.0) },
    }
}

/// Impact, a sort score (1.0 = at the High threshold) and the sentence explaining it.
pub fn impact(cpu: f32, gpu: Option<f32>, ram_mb: f32, verdict: Option<VerdictKind>) -> (Impact, f32, String) {
    let f = focus(verdict);
    let t = thresholds(f);
    let gpu_v = gpu.unwrap_or(0.0);
    let parts = [
        (cpu / t.cpu.1, cpu >= t.cpu.0, 'c'),
        (gpu_v / t.gpu.1, gpu_v >= t.gpu.0, 'g'),
        (ram_mb / t.ram_mb.1, ram_mb >= t.ram_mb.0, 'r'),
    ];
    let (score, _, dim) = parts.iter().copied().fold((0.0f32, false, 'c'), |a, b| if b.0 > a.0 { b } else { a });
    let level = if score >= 1.0 {
        Impact::High
    } else if parts.iter().any(|p| p.1) {
        Impact::Medium
    } else {
        Impact::Low
    };

    let reason = if level == Impact::Low {
        "Barely using the PC right now.".to_owned()
    } else {
        match dim {
            'c' => format!(
                "Using {cpu:.1}% of your CPU{}.",
                if f == Some(Focus::Cpu) { " while the game is CPU-bound" } else { "" }
            ),
            'g' => format!(
                "Using {gpu_v:.0}% of the GPU{}.",
                if f == Some(Focus::Gpu) { " while the game needs all of it" } else { "" }
            ),
            _ => format!(
                "Holding {:.1} GB of RAM{}.",
                ram_mb / 1024.0,
                if f == Some(Focus::Ram) { " while RAM is short" } else { "" }
            ),
        }
    };
    (level, score, reason)
}

/// Why an app is protected, or `None` if FrameCulprit may close it.
pub fn protection(key: &str, user_list: &[String], game_running: bool, launcher_of_game: bool) -> Option<Protection> {
    if is_in(ANTI_CHEAT, key) {
        return Some(Protection::AntiCheat);
    }
    if launcher_of_game || (game_running && is_in(LAUNCHERS, key)) {
        return Some(Protection::Launcher);
    }
    if !user_list.iter().any(|n| n.eq_ignore_ascii_case(key)) {
        return None;
    }
    Some(DEFAULT_PROTECTED.iter().find(|(n, _)| n.eq_ignore_ascii_case(key)).map_or(Protection::Listed, |(_, p)| *p))
}

/// What the app tracker reads each second.
pub struct AppInput<'a> {
    pub processes: &'a [ProcessInfo],
    /// Per-process GPU use (busiest engine, %), or `None` when the counters aren't available.
    pub gpu_by_pid: Option<&'a HashMap<u32, f32>>,
    /// Wall time since the previous tick, in 100 ns units.
    pub wall_100ns: i64,
    pub logical_cpus: usize,
    pub game_pid: Option<u32>,
    pub own: &'a HashSet<u32>,
    /// The user's protected list (process names).
    pub protected: &'a [String],
    pub verdict: Option<VerdictKind>,
}

#[derive(Default)]
struct Group {
    exe: String,
    cpu: f32,
    gpu: Option<f32>,
    ram: u64,
    targets: Vec<(u32, i64)>,
}

#[derive(Debug, Default)]
pub struct AppTracker {
    prev_cpu: HashMap<(u32, i64), i64>,
    history: HashMap<String, VecDeque<(f32, Option<f32>)>>,
}

impl AppTracker {
    pub fn tick(&mut self, input: &AppInput) -> AppsView {
        let by_pid: HashMap<u32, &ProcessInfo> = input.processes.iter().map(|p| (p.pid, p)).collect();
        let launchers = game_ancestors(input.game_pid, &by_pid);
        let game_running = input.game_pid.is_some();

        let mut groups: HashMap<String, Group> = HashMap::new();
        let mut next_cpu = HashMap::with_capacity(input.processes.len());
        let capacity = input.wall_100ns as f64 * input.logical_cpus.max(1) as f64;
        for p in input.processes {
            let prev = self.prev_cpu.get(&(p.pid, p.create_time)).copied();
            next_cpu.insert((p.pid, p.create_time), p.cpu_time);
            if p.pid == 0 || Some(p.pid) == input.game_pid || input.own.contains(&p.pid) || is_windows_process(p) {
                continue;
            }
            let cpu = match prev {
                Some(prev) if capacity > 0.0 => ((p.cpu_time - prev).max(0) as f64 / capacity * 100.0) as f32,
                _ => 0.0,
            };
            let g = groups
                .entry(p.name.to_ascii_lowercase())
                .or_insert_with(|| Group { exe: p.name.clone(), ..Group::default() });
            g.cpu += cpu;
            if let Some(gpu) = input.gpu_by_pid {
                *g.gpu.get_or_insert(0.0) += gpu.get(&p.pid).copied().unwrap_or(0.0);
            }
            g.ram += p.private_working_set;
            g.targets.push((p.pid, p.create_time));
        }
        self.prev_cpu = next_cpu;
        self.history.retain(|k, _| groups.contains_key(k));

        let total = groups.len() as u32;
        let mut rows: Vec<(f32, AppRow)> = groups
            .into_iter()
            .filter_map(|(key, g)| {
                let h = self.history.entry(key.clone()).or_default();
                h.push_back((g.cpu.min(100.0), g.gpu.map(|v| v.min(100.0))));
                while h.len() > HISTORY {
                    h.pop_front();
                }
                let cpu = h.iter().map(|s| s.0).sum::<f32>() / h.len() as f32;
                let gpus: Vec<f32> = h.iter().filter_map(|s| s.1).collect();
                let gpu = (!gpus.is_empty()).then(|| gpus.iter().sum::<f32>() / gpus.len() as f32);
                let ram_mb = g.ram as f32 / MB;
                // Leave out apps that are doing nothing worth showing.
                if cpu < 0.1 && gpu.is_none_or(|v| v < 0.5) && ram_mb < 100.0 {
                    return None;
                }

                let (impact, score, reason) = impact(cpu, gpu, ram_mb, input.verdict);
                let protection = protection(&key, input.protected, game_running, launchers.contains(&key));
                let action = match protection {
                    Some(_) => AppAction::Protected,
                    None if game_running && is_sync_client(&key) => AppAction::CloseUntilGameEnds,
                    None => AppAction::Close,
                };
                let bulk_safe =
                    action != AppAction::Protected && impact >= Impact::Medium && !is_in(UNSAVED_WORK, &key);
                let row = AppRow {
                    name: display_name_from_exe(&g.exe),
                    exe: g.exe,
                    processes: g.targets.len() as u32,
                    cpu_pct: cpu,
                    gpu_pct: gpu,
                    ram_mb,
                    impact,
                    reason,
                    action,
                    protection,
                    bulk_safe,
                    targets: g.targets,
                    key,
                };
                Some((score, row))
            })
            .collect();
        rows.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.key.cmp(&b.1.key)));

        AppsView {
            rows: rows.into_iter().take(MAX_ROWS).map(|(_, r)| r).collect(),
            total,
            game_running,
            closed_until_game_ends: Vec::new(),
        }
    }
}

/// Process names above the game in its parent chain (its launcher), skipping Windows' own processes.
fn game_ancestors(game: Option<u32>, by_pid: &HashMap<u32, &ProcessInfo>) -> HashSet<String> {
    let mut out = HashSet::new();
    let Some(mut child) = game.and_then(|g| by_pid.get(&g).copied()) else { return out };
    for _ in 0..8 {
        // A parent must be older than its child; otherwise the PID was reused by an unrelated process.
        let Some(parent) = by_pid.get(&child.parent_pid).copied().filter(|p| p.create_time <= child.create_time) else {
            break;
        };
        if parent.pid == child.pid || is_windows_process(parent) {
            break;
        }
        out.insert(parent.name.to_ascii_lowercase());
        child = parent;
    }
    out
}

/// Splits a command line into the program and its arguments, the way Windows parses the first token.
pub fn split_command_line(cmd: &str) -> (&str, &str) {
    let cmd = cmd.trim_start();
    if let Some(rest) = cmd.strip_prefix('"') {
        return match rest.find('"') {
            Some(end) => (&rest[..end], rest[end + 1..].trim()),
            None => (rest, ""),
        };
    }
    match cmd.find(char::is_whitespace) {
        Some(i) => (&cmd[..i], cmd[i..].trim()),
        None => (cmd, ""),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(pid: u32, parent: u32, name: &str, created: i64, cpu_ms: i64, mb: u64) -> ProcessInfo {
        ProcessInfo {
            pid,
            parent_pid: parent,
            name: name.into(),
            session_id: 1,
            create_time: created,
            cpu_time: cpu_ms * 10_000,
            private_working_set: mb * 1024 * 1024,
            io_bytes: 0,
        }
    }

    struct World {
        ps: Vec<ProcessInfo>,
        gpu: HashMap<u32, f32>,
        own: HashSet<u32>,
        protected: Vec<String>,
    }

    impl World {
        fn new() -> Self {
            Self {
                ps: vec![
                    p(4, 0, "System", 0, 0, 1),
                    p(100, 4, "explorer.exe", 1, 0, 200),
                    p(200, 100, "steam.exe", 2, 0, 300),
                    p(300, 200, "cs2.exe", 3, 0, 5000),
                    p(400, 100, "chrome.exe", 2, 0, 900),
                    p(401, 400, "chrome.exe", 2, 0, 700),
                    p(500, 100, "Discord.exe", 2, 0, 400),
                    p(600, 100, "OneDrive.exe", 2, 0, 150),
                    p(700, 100, "Code.exe", 2, 0, 800),
                    p(800, 100, "frameculprit.exe", 2, 0, 50),
                    p(900, 100, "tiny.exe", 2, 0, 5),
                ],
                gpu: HashMap::new(),
                own: HashSet::from([800]),
                protected: default_protected(),
            }
        }

        /// Advances every process by `cpu_ms` of CPU time per name over one second on 16 threads.
        fn second(
            &mut self,
            t: &mut AppTracker,
            cpu_ms: &[(&str, i64)],
            game: Option<u32>,
            verdict: Option<VerdictKind>,
        ) -> AppsView {
            for (name, ms) in cpu_ms {
                for proc in self.ps.iter_mut().filter(|p| p.name == *name) {
                    proc.cpu_time += ms * 10_000;
                }
            }
            t.tick(&AppInput {
                processes: &self.ps,
                gpu_by_pid: Some(&self.gpu),
                wall_100ns: 10_000_000,
                logical_cpus: 16,
                game_pid: game,
                own: &self.own,
                protected: &self.protected,
                verdict,
            })
        }
    }

    fn row<'a>(v: &'a AppsView, key: &str) -> Option<&'a AppRow> {
        v.rows.iter().find(|r| r.key == key)
    }

    #[test]
    fn groups_processes_and_hides_windows_game_and_frameculprit() {
        let mut w = World::new();
        let mut t = AppTracker::default();
        let v = w.second(&mut t, &[], Some(300), None);
        let chrome = row(&v, "chrome.exe").unwrap();
        assert_eq!(chrome.processes, 2);
        assert_eq!(chrome.ram_mb, 1600.0);
        assert_eq!(chrome.targets, vec![(400, 2), (401, 2)]);
        for hidden in ["explorer.exe", "cs2.exe", "frameculprit.exe", "system"] {
            assert!(row(&v, hidden).is_none(), "{hidden} must not be listed");
        }
        assert!(row(&v, "tiny.exe").is_none(), "idle apps are left out");
        assert_eq!(v.total, 6, "steam, chrome, discord, onedrive, code and tiny");
        assert!(v.game_running);
    }

    #[test]
    fn cpu_is_a_share_of_the_whole_machine_averaged_over_ten_seconds() {
        let mut w = World::new();
        let mut t = AppTracker::default();
        w.second(&mut t, &[], Some(300), None);
        // Chrome's two processes use 800 ms each in one second: 1.6 cores of 16 = 10%.
        let v = w.second(&mut t, &[("chrome.exe", 800)], Some(300), None);
        assert!((row(&v, "chrome.exe").unwrap().cpu_pct - 5.0).abs() < 0.01, "averaged with the first second's 0%");
        for _ in 0..10 {
            w.second(&mut t, &[("chrome.exe", 800)], Some(300), None);
        }
        let v = w.second(&mut t, &[("chrome.exe", 800)], Some(300), None);
        let chrome = row(&v, "chrome.exe").unwrap();
        assert!((chrome.cpu_pct - 10.0).abs() < 0.01);
        assert_eq!(chrome.impact, Impact::High);
        assert_eq!(v.rows[0].key, "chrome.exe", "highest impact first");
    }

    #[test]
    fn gpu_use_adds_up_per_app() {
        let mut w = World::new();
        w.gpu = HashMap::from([(400, 7.0), (401, 5.0)]);
        let mut t = AppTracker::default();
        let v = w.second(&mut t, &[], None, None);
        let chrome = row(&v, "chrome.exe").unwrap();
        assert_eq!(chrome.gpu_pct, Some(12.0));
        assert_eq!(chrome.impact, Impact::High);
        assert_eq!(chrome.reason, "Using 12% of the GPU.");
    }

    #[test]
    fn impact_tightens_for_what_the_game_is_short_of() {
        // 3.5% CPU is Medium normally, High while the game is CPU-bound.
        assert_eq!(impact(3.5, None, 100.0, None).0, Impact::Medium);
        let (level, _, reason) = impact(3.5, None, 100.0, Some(VerdictKind::CpuBound));
        assert_eq!(level, Impact::High);
        assert_eq!(reason, "Using 3.5% of your CPU while the game is CPU-bound.");
        // 1.2 GB of RAM is Medium, High under RAM pressure.
        assert_eq!(impact(0.0, None, 1200.0, None).0, Impact::Medium);
        assert_eq!(impact(0.0, None, 1200.0, Some(VerdictKind::RamPressure)).0, Impact::High);
        assert_eq!(impact(0.2, Some(0.5), 150.0, None), (Impact::Low, 0.075, "Barely using the PC right now.".into()));
    }

    #[test]
    fn protection_rules() {
        let list = default_protected();
        assert_eq!(protection("discord.exe", &list, false, false), Some(Protection::Chat));
        assert_eq!(protection("msmpeng.exe", &list, false, false), Some(Protection::Antivirus));
        assert_eq!(protection("rtkauduservice64.exe", &list, false, false), Some(Protection::Audio));
        assert_eq!(protection("vgtray.exe", &[], false, false), Some(Protection::AntiCheat), "not removable");
        assert_eq!(protection("steam.exe", &list, false, false), None, "launchers only matter while a game runs");
        assert_eq!(protection("steam.exe", &list, true, false), Some(Protection::Launcher));
        assert_eq!(protection("mylauncher.exe", &list, true, true), Some(Protection::Launcher));
        assert_eq!(protection("spotify.exe", &["Spotify.exe".into()], false, false), Some(Protection::Listed));
        assert_eq!(protection("discord.exe", &[], false, false), None, "the user removed it");
    }

    #[test]
    fn actions_and_close_all_safe() {
        let mut w = World::new();
        w.gpu = HashMap::from([(500, 20.0), (600, 20.0), (700, 20.0), (400, 20.0)]);
        let mut t = AppTracker::default();
        let v = w.second(&mut t, &[], Some(300), None);
        let get = |k| row(&v, k).unwrap();
        assert_eq!(get("discord.exe").action, AppAction::Protected);
        assert_eq!(get("steam.exe").protection, Some(Protection::Launcher), "the game's parent");
        assert_eq!(get("onedrive.exe").action, AppAction::CloseUntilGameEnds);
        assert_eq!(get("chrome.exe").action, AppAction::Close);
        assert!(get("chrome.exe").bulk_safe);
        assert!(get("onedrive.exe").bulk_safe);
        assert!(!get("code.exe").bulk_safe, "might have unsaved work");
        assert!(!get("discord.exe").bulk_safe);

        // Without a game, sync clients are plain Close and launchers aren't protected.
        let v = w.second(&mut t, &[], None, None);
        assert_eq!(row(&v, "onedrive.exe").unwrap().action, AppAction::Close);
        assert_eq!(row(&v, "steam.exe").unwrap().protection, None);
    }

    #[test]
    fn missing_gpu_counters_mean_no_gpu_column() {
        let w = World::new();
        let mut t = AppTracker::default();
        let v = t.tick(&AppInput {
            processes: &w.ps,
            gpu_by_pid: None,
            wall_100ns: 10_000_000,
            logical_cpus: 16,
            game_pid: None,
            own: &w.own,
            protected: &w.protected,
            verdict: None,
        });
        assert_eq!(row(&v, "chrome.exe").unwrap().gpu_pct, None);
    }

    #[test]
    fn splits_command_lines() {
        assert_eq!(
            split_command_line(r#""C:\Program Files\Microsoft OneDrive\OneDrive.exe" /background"#),
            (r"C:\Program Files\Microsoft OneDrive\OneDrive.exe", "/background")
        );
        assert_eq!(split_command_line(r"C:\x\Dropbox.exe /home"), (r"C:\x\Dropbox.exe", "/home"));
        assert_eq!(split_command_line(r#""C:\a b\c.exe""#), (r"C:\a b\c.exe", ""));
        assert_eq!(split_command_line("app.exe"), ("app.exe", ""));
    }
}
