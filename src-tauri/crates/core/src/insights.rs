//! One game over its latest sessions: what keeps causing its stutters, and whether its frame rate moved when something
//! on the PC changed.
//!
//! Both are easy to get wrong. An app that is always busy is also busy whenever a stutter happens, and a frame rate
//! differs from evening to evening with nothing changed at all. So an app is only named when it's found at stutters
//! clearly more often than at ordinary moments of the same sessions, and a change in frame rate only when it's larger
//! than the sessions usually differ. The words are "since", never "because of".

use std::collections::BTreeMap;

use serde::Serialize;
use ts_rs::TS;

use crate::apps::protection;
use crate::footprint::ProcessInfo;
use crate::model::{CauseCount, CauseKind};
use crate::ram::{is_windows_name, is_windows_process};
use crate::session::{SessionReport, changed, changes};

/// How many sessions of a game are looked at.
pub const MAX_SESSIONS: u32 = 50;
/// Culprits are looked for in this many of the latest sessions: an app removed last month isn't one any more.
const RECENT: usize = 10;
/// An app has to be behind this many stutters...
const MIN_STUTTERS: u32 = 5;
/// ...in this many sessions, and at this many times as many as chance would give it.
const MIN_SESSIONS: u32 = 2;
const MIN_RATIO: f32 = 2.0;
/// Sessions needed on each side of a change, and how far the middle ones must be apart.
const SIDE: usize = 3;
const SHIFT_PCT: f32 = 10.0;

/// Why a game's profile can't do anything about an app.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum Blocked {
    /// Part of Windows, or a service.
    Windows,
    /// On the protected list, or anti-cheat, or a launcher.
    Protected,
}

/// An app that keeps turning up when the game stutters.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Culprit {
    pub name: String,
    pub stutters: u32,
    /// How many of the sessions checked it was behind a stutter in.
    pub sessions: u32,
    /// How many stutters it would be found at by chance, from how often it's busy at ordinary moments.
    pub by_chance: f32,
    pub blocked: Option<Blocked>,
}

/// One session in the graph.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TrendPoint {
    /// The session's id, to open its report.
    #[ts(type = "number")]
    pub id: i64,
    pub started_ms: f64,
    /// Average FPS, of the frames the game rendered itself: with Frame Generation on in some sessions only, the rest
    /// couldn't be compared.
    pub fps: f32,
    pub low1_fps: Option<f32>,
    /// What was different from the session before: "Graphics driver: 566.36 -> 572.16".
    pub changes: Vec<String>,
}

/// A frame rate that is clearly different since something changed.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Shift {
    /// The first session after the change.
    #[ts(type = "number")]
    pub id: i64,
    /// "Graphics driver"; more than one when they changed together, since they can't be told apart then.
    pub what: Vec<String>,
    /// "Average FPS" or "1% low".
    pub metric: String,
    /// The middle session before and after.
    pub before: f32,
    pub after: f32,
    pub sessions_before: u32,
    pub sessions_after: u32,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct GameInsights {
    /// Oldest first.
    pub trend: Vec<TrendPoint>,
    pub shifts: Vec<Shift>,
    /// Sessions in which ordinary moments were checked as well, so culprits could be looked for: those saved by 1.4.0
    /// or later, the latest ten at most.
    pub checked_sessions: u32,
    /// Most stutters first.
    pub culprits: Vec<Culprit>,
    /// The game's own disk loading, if that keeps turning up.
    pub loading: Option<Culprit>,
    /// Apps that were often busy at a stutter, but about as often without one.
    pub usually_busy: Vec<String>,
}

/// `sessions` are of one game, oldest first (see `Store::comparable_sessions`); `blocked` says what a profile can't do.
pub fn insights(sessions: &[SessionReport], blocked: impl Fn(&str) -> Option<Blocked>) -> GameInsights {
    let played: Vec<&SessionReport> = sessions.iter().filter(|s| rendered_fps(s).is_some()).collect();
    let trend = played
        .iter()
        .enumerate()
        .filter_map(|(i, s)| {
            Some(TrendPoint {
                id: s.id,
                started_ms: s.started_ms,
                fps: rendered_fps(s)?,
                low1_fps: s.low1_fps,
                changes: i.checked_sub(1).map(|p| changes(s, played[p])).unwrap_or_default(),
            })
        })
        .collect();
    let checked: Vec<&SessionReport> = sessions.iter().rev().filter(|s| s.ordinary_checks > 0).take(RECENT).collect();
    GameInsights {
        trend,
        shifts: shifts(&played),
        checked_sessions: checked.len() as u32,
        ..culprits(&checked, blocked)
    }
}

fn rendered_fps(s: &SessionReport) -> Option<f32> {
    s.rendered_fps.or(s.avg_fps).filter(|f| f.is_finite() && *f > 0.0)
}

/// How often one app was found in one session.
fn count(causes: &[CauseCount], of: impl Fn(&CauseCount) -> bool) -> u32 {
    causes.iter().filter(|c| of(c)).map(|c| c.count).sum()
}

fn culprits(checked: &[&SessionReport], blocked: impl Fn(&str) -> Option<Blocked>) -> GameInsights {
    // Under the name as last seen; Windows doesn't care about case.
    let mut names: BTreeMap<String, String> = BTreeMap::new();
    for s in checked {
        for p in s.causes.iter().filter_map(|c| c.process.as_ref()).filter(|p| **p != s.game_name) {
            names.entry(p.to_ascii_lowercase()).or_insert_with(|| p.clone());
        }
    }
    let tally = |name: String, of: &dyn Fn(&SessionReport, &CauseCount) -> bool| {
        let mut c = Culprit { name, stutters: 0, sessions: 0, by_chance: 0.0, blocked: None };
        for s in checked {
            let n = count(&s.causes, |c| of(s, c));
            c.stutters += n;
            c.sessions += (n > 0) as u32;
            // Per session, since an app may only have been open in some of them. The one added keeps a few checks that
            // happened to miss it from meaning "never".
            let share = (count(&s.ordinary, |c| of(s, c)) + 1) as f32 / (s.ordinary_checks + 1) as f32;
            c.by_chance += count(&s.causes, |_| true) as f32 * share;
        }
        c
    };

    let mut out = GameInsights::default();
    for (key, name) in names {
        let c =
            tally(name, &|s, c| c.process.as_ref().is_some_and(|p| p.eq_ignore_ascii_case(&key) && *p != s.game_name));
        if stands_out(&c) {
            out.culprits.push(Culprit { blocked: blocked(&key), ..c });
        } else if keeps_coming_back(&c) {
            out.usually_busy.push(c.name);
        }
    }
    out.culprits.sort_by_key(|c| std::cmp::Reverse(c.stutters));
    let loading =
        tally(String::new(), &|s, c| c.kind == CauseKind::DiskIo && c.process.as_deref() == Some(s.game_name.as_str()));
    out.loading = stands_out(&loading)
        .then(|| Culprit { name: checked.first().map(|s| s.game_name.clone()).unwrap_or_default(), ..loading });
    out
}

fn keeps_coming_back(c: &Culprit) -> bool {
    c.stutters >= MIN_STUTTERS && c.sessions >= MIN_SESSIONS
}

/// Twice what chance gives, and further from it than chance itself wanders (two standard deviations of a count).
fn stands_out(c: &Culprit) -> bool {
    let n = c.stutters as f32;
    keeps_coming_back(c) && n >= c.by_chance * MIN_RATIO && n - c.by_chance >= 2.0 * c.by_chance.sqrt()
}

fn median(values: &mut [f32]) -> Option<f32> {
    values.sort_by(f32::total_cmp);
    let n = values.len();
    (n > 0).then(|| if n % 2 == 1 { values[n / 2] } else { (values[n / 2 - 1] + values[n / 2]) / 2.0 })
}

/// How far a session usually is from the middle one.
fn spread(values: &[f32], middle: f32) -> f32 {
    median(&mut values.iter().map(|v| (v - middle).abs()).collect::<Vec<_>>()).unwrap_or(0.0)
}

/// Compares the sessions between one change and the next with those before it, so nothing else that's recorded was
/// different.
fn shifts(played: &[&SessionReport]) -> Vec<Shift> {
    let at: Vec<usize> = (1..played.len()).filter(|&i| !changed(played[i], played[i - 1]).is_empty()).collect();
    let mut out = Vec::new();
    for (k, &i) in at.iter().enumerate() {
        let from = if k > 0 { at[k - 1] } else { 0 };
        let to = at.get(k + 1).copied().unwrap_or(played.len());
        for metric in ["Average FPS", "1% low"] {
            let get = |s: &&SessionReport| if metric == "1% low" { s.low1_fps } else { rendered_fps(s) };
            let mut a: Vec<f32> = played[from..i].iter().filter_map(get).collect();
            let mut b: Vec<f32> = played[i..to].iter().filter_map(get).collect();
            if a.len() < SIDE || b.len() < SIDE {
                continue;
            }
            let (Some(before), Some(after)) = (median(&mut a), median(&mut b)) else { continue };
            let moved = (after - before).abs();
            if before <= 0.0
                || moved / before * 100.0 < SHIFT_PCT
                || moved <= 2.0 * spread(&a, before).max(spread(&b, after))
            {
                continue;
            }
            out.push(Shift {
                id: played[i].id,
                what: changed(played[i], played[i - 1]).iter().map(|c| c.what.to_owned()).collect(),
                metric: metric.to_owned(),
                before,
                after,
                sessions_before: a.len() as u32,
                sessions_after: b.len() as u32,
            });
        }
    }
    // The latest change first.
    out.reverse();
    out
}

/// Whether a game's profile can close an app or lower its priority. Uses the processes running now; an app that isn't
/// running is judged by its name.
pub fn blocked(name: &str, processes: &[ProcessInfo], protected: &[String]) -> Option<Blocked> {
    let key = name.to_ascii_lowercase();
    let mut running = processes.iter().filter(|p| p.name.eq_ignore_ascii_case(name)).peekable();
    let windows = if running.peek().is_some() { running.all(is_windows_process) } else { is_windows_name(&key) };
    // Without ".exe" it isn't a program: "System", "Memory Compression".
    if windows || !key.ends_with(".exe") {
        return Some(Blocked::Windows);
    }
    protection(&key, protected, true, false).map(|_| Blocked::Protected)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::RunEnv;

    fn cause(kind: CauseKind, process: &str, count: u32) -> CauseCount {
        CauseCount { kind, process: Some(process.into()), count }
    }

    fn unknown(count: u32) -> CauseCount {
        CauseCount { kind: CauseKind::Unknown, process: None, count }
    }

    /// A session with 1,000 ordinary moments checked.
    fn session(causes: Vec<CauseCount>, ordinary: Vec<CauseCount>) -> SessionReport {
        SessionReport {
            game_name: "Sample Game".into(),
            avg_fps: Some(60.0),
            low1_fps: Some(40.0),
            ordinary_checks: 1000,
            causes,
            ordinary,
            ..Default::default()
        }
    }

    fn run(sessions: &[SessionReport]) -> GameInsights {
        insights(sessions, |_| None)
    }

    use CauseKind::{BackgroundApp, CpuSpike, DiskIo};

    #[test]
    fn names_an_app_that_is_busy_at_stutters_and_not_otherwise() {
        let s = || {
            session(vec![cause(BackgroundApp, "msedge.exe", 6), cause(DiskIo, "MsEdge.exe", 3), unknown(20)], vec![])
        };
        let i = run(&[s(), s(), session(vec![unknown(10)], vec![])]);
        assert_eq!(i.checked_sessions, 3);
        assert_eq!(i.culprits.len(), 1, "{i:?}");
        let c = &i.culprits[0];
        assert_eq!((c.name.to_ascii_lowercase().as_str(), c.stutters, c.sessions), ("msedge.exe", 18, 2));
        assert!(c.by_chance < 0.1, "{c:?}");
    }

    #[test]
    fn an_app_that_is_always_busy_is_not_a_culprit() {
        // Busy at 20 % of ordinary moments and at 6 of 29 stutters: exactly what chance gives.
        let s = || {
            session(
                vec![cause(BackgroundApp, "Code.exe", 6), unknown(23)],
                vec![cause(BackgroundApp, "Code.exe", 150), cause(CpuSpike, "Code.exe", 50)],
            )
        };
        let i = run(&[s(), s()]);
        assert!(i.culprits.is_empty(), "{i:?}");
        assert_eq!(i.usually_busy, ["Code.exe"]);
    }

    #[test]
    fn needs_five_stutters_in_two_sessions_that_were_checked() {
        let with = |n| session(vec![cause(BackgroundApp, "a.exe", n), unknown(20)], vec![]);
        let none = || session(vec![unknown(20)], vec![]);
        assert!(run(&[with(9), none()]).culprits.is_empty(), "one session");
        assert!(run(&[with(2), with(2)]).culprits.is_empty(), "four stutters");
        assert_eq!(run(&[with(3), with(2)]).culprits.len(), 1);

        let old = || SessionReport { ordinary_checks: 0, ..with(9) };
        let i = run(&[old(), old()]);
        assert_eq!((i.checked_sessions, i.culprits.len()), (0, 0), "nothing to compare with");
        assert_eq!(i.trend.len(), 2, "they still count for the frame rate");
    }

    #[test]
    fn only_the_latest_ten_sessions_name_culprits() {
        let mut all = vec![session(vec![cause(BackgroundApp, "gone.exe", 9), unknown(9)], vec![]); 5];
        all.extend(vec![session(vec![unknown(9)], vec![]); 10]);
        let i = run(&all);
        assert_eq!((i.checked_sessions, i.culprits.len()), (10, 0));
    }

    #[test]
    fn a_few_checks_are_not_proof_that_an_app_is_quiet() {
        let s = || SessionReport {
            ordinary_checks: 5,
            ..session(vec![cause(BackgroundApp, "a.exe", 6), unknown(24)], vec![])
        };
        assert!(run(&[s(), s()]).culprits.is_empty());
    }

    #[test]
    fn the_games_own_loading_is_apart_from_apps() {
        let s =
            || session(vec![cause(DiskIo, "Sample Game", 18), cause(CpuSpike, "Sample Game", 9), unknown(20)], vec![]);
        let i = run(&[s(), s()]);
        assert!(i.culprits.is_empty() && i.usually_busy.is_empty(), "{i:?}");
        let l = i.loading.expect("listed");
        assert_eq!((l.name.as_str(), l.stutters, l.sessions), ("Sample Game", 36, 2));
    }

    fn with(fps: f32, low: f32, driver: &str) -> SessionReport {
        SessionReport {
            avg_fps: Some(fps),
            low1_fps: Some(low),
            env: RunEnv { gpu_driver: Some(driver.into()), ..Default::default() },
            ..Default::default()
        }
    }

    #[test]
    fn a_change_is_marked_and_a_clear_shift_reported() {
        let s = [
            with(100.0, 80.0, "1"),
            with(101.0, 82.0, "1"),
            with(99.0, 79.0, "1"),
            with(98.0, 70.0, "2"),
            with(100.0, 69.0, "2"),
            with(97.0, 71.0, "2"),
        ];
        let i = run(&s);
        assert_eq!(i.trend[3].changes, ["Graphics driver: 1 \u{2192} 2"]);
        assert!(i.trend[0].changes.is_empty() && i.trend[4].changes.is_empty());
        assert_eq!(i.shifts.len(), 1, "the average only moved 2 %: {:?}", i.shifts);
        let x = &i.shifts[0];
        assert_eq!(
            (x.metric.as_str(), x.what.join(","), x.before, x.after),
            ("1% low", "Graphics driver".into(), 80.0, 70.0)
        );
        assert_eq!((x.sessions_before, x.sessions_after), (3, 3));

        assert!(run(&s[1..]).shifts.is_empty(), "two sessions before aren't enough");
    }

    #[test]
    fn sessions_that_differ_as_much_anyway_show_no_shift() {
        // The middle goes from 47 to 53, 13 %, but the sessions are 5 to 25 apart without any change.
        let s = [
            with(60.0, 22.0, "1"),
            with(60.0, 47.0, "1"),
            with(60.0, 53.0, "1"),
            with(60.0, 45.0, "2"),
            with(60.0, 53.0, "2"),
            with(60.0, 62.0, "2"),
        ];
        assert!(run(&s).shifts.is_empty(), "{:?}", run(&s).shifts);
    }

    #[test]
    fn sides_stop_at_the_next_change() {
        let s: Vec<_> = [
            ("1", 100.0),
            ("1", 100.0),
            ("1", 100.0),
            ("2", 100.0),
            ("2", 100.0),
            ("3", 50.0),
            ("3", 50.0),
            ("3", 50.0),
        ]
        .iter()
        .map(|(d, fps)| with(*fps, *fps, d))
        .collect();
        // Driver 3 is the slow one, but only two sessions were played on 2, so nothing can be said about either.
        assert!(run(&s).shifts.is_empty());
    }

    #[test]
    fn generated_frames_do_not_count_as_a_faster_game() {
        let s = SessionReport { avg_fps: Some(110.0), rendered_fps: Some(55.0), ..with(110.0, 40.0, "1") };
        assert_eq!(run(&[s]).trend[0].fps, 55.0);
        assert!(run(&[SessionReport::default()]).trend.is_empty(), "no frame timing");
    }

    #[test]
    fn a_profile_cannot_touch_windows_services_or_protected_apps() {
        let p = |name: &str, session_id: u32| ProcessInfo {
            pid: 500 + session_id,
            parent_pid: 1,
            name: name.into(),
            session_id,
            create_time: 1,
            cpu_time: 0,
            private_working_set: 0,
            io_bytes: 0,
        };
        let running = [p("parsecd.exe", 0), p("parsecd.exe", 1), p("nvcontainer.exe", 0), p("discord.exe", 1)];
        let list = ["Discord.exe".to_owned()];
        let of = |n: &str| blocked(n, &running, &list);
        assert_eq!(of("parsecd.exe"), None, "one of its processes is the user's");
        assert_eq!(of("nvcontainer.exe"), Some(Blocked::Windows), "a service");
        assert_eq!(of("System"), Some(Blocked::Windows));
        assert_eq!(of("StartMenuExperienceHost.exe"), Some(Blocked::Windows), "by name when it isn't running");
        assert_eq!(of("discord.exe"), Some(Blocked::Protected));
        assert_eq!(of("vlc.exe"), None);
    }
}
