//! Session history and profiles in SQLite (`hitchwise.db` in the app's local data folder).

use std::path::Path;

use rusqlite::{Connection, OptionalExtension, params};

use crate::dlss::{DlssMode, DlssResult};
use crate::profile::Profile;
use crate::session::SessionReport;
use crate::timeline::Timeline;

const SCHEMA_VERSION: i32 = 4;

pub struct Store {
    conn: Connection,
}

/// What every call here gives back.
pub type StoreResult<T> = rusqlite::Result<T>;

/// A row of the history list.
pub type SessionList = Vec<SessionReport>;

impl Store {
    pub fn open(path: &Path) -> rusqlite::Result<Self> {
        Self::init(Connection::open(path)?)
    }

    /// Writes a complete copy of the database at `from` to the new file `to`, including what is still in its
    /// write-ahead log. `to` must not exist. Used once, to carry the history over from the app's former name.
    pub fn export(from: &Path, to: &Path) -> rusqlite::Result<()> {
        let conn = Connection::open(from)?;
        conn.execute("VACUUM INTO ?1", params![to.to_string_lossy()])?;
        Ok(())
    }

    pub fn open_in_memory() -> rusqlite::Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> rusqlite::Result<Self> {
        // WAL keeps a write at game exit from ever blocking a read in the UI.
        conn.pragma_update(None, "journal_mode", "WAL")?;
        let version: i32 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        // Each step and its version number are one transaction, so a step is either done and counted or not done
        // at all. A step that half-ran in an older version would otherwise fail on every later start.
        if version < 1 {
            conn.execute_batch(
                "BEGIN IMMEDIATE;
                 CREATE TABLE IF NOT EXISTS sessions (
                    id INTEGER PRIMARY KEY,
                    game_exe TEXT NOT NULL,
                    started_ms REAL NOT NULL,
                    report TEXT NOT NULL
                 );
                 CREATE INDEX IF NOT EXISTS sessions_by_game ON sessions (game_exe, started_ms);
                 CREATE TABLE IF NOT EXISTS profiles (
                    game_exe TEXT PRIMARY KEY,
                    profile TEXT NOT NULL
                 );
                 PRAGMA user_version = 1;
                 COMMIT;",
            )?;
        }
        if version < 2 {
            // Benchmark runs (saved until 1.2.0) share the table; a run is compared with the previous run of the
            // same kind.
            // The column may already be there: older versions added it and set the version in two steps.
            let has_kind =
                conn.prepare("SELECT 1 FROM pragma_table_info('sessions') WHERE name = 'kind'")?.exists([])?;
            let add =
                if has_kind { "" } else { "ALTER TABLE sessions ADD COLUMN kind TEXT NOT NULL DEFAULT 'session';" };
            conn.execute_batch(&format!("BEGIN IMMEDIATE; {add} PRAGMA user_version = 2; COMMIT;"))?;
        }
        if version < 3 {
            conn.execute_batch(
                "BEGIN IMMEDIATE;
                 CREATE TABLE IF NOT EXISTS dlss_results (
                    game_exe TEXT NOT NULL,
                    mode TEXT NOT NULL,
                    result TEXT NOT NULL,
                    PRIMARY KEY (game_exe, mode)
                 );
                 PRAGMA user_version = 3;
                 COMMIT;",
            )?;
        }
        if version < 4 {
            // Apart from the reports, so the history list stays quick to read. `started_ms` ties a timeline to its
            // session: a version before this one deletes only the session, and SQLite may use its id again.
            conn.execute_batch(&format!(
                "BEGIN IMMEDIATE;
                 CREATE TABLE IF NOT EXISTS timelines (
                    session_id INTEGER PRIMARY KEY,
                    started_ms REAL NOT NULL,
                    timeline TEXT NOT NULL
                 );
                 PRAGMA user_version = {SCHEMA_VERSION};
                 COMMIT;",
            ))?;
        }
        Ok(Self { conn })
    }

    /// Saves a finished session, with how it went over time if that was recorded, and returns it with its id.
    pub fn add_session(&self, report: &SessionReport, timeline: Option<&Timeline>) -> rusqlite::Result<SessionReport> {
        let json = to_json(report)?;
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO sessions (game_exe, started_ms, report, kind) VALUES (?1, ?2, ?3, ?4)",
            params![report.game_exe, report.started_ms, json, report.kind.as_str()],
        )?;
        let id = tx.last_insert_rowid();
        if let Some(t) = timeline {
            tx.execute(
                "INSERT OR REPLACE INTO timelines (session_id, started_ms, timeline) VALUES (?1, ?2, ?3)",
                params![id, report.started_ms, to_json(t)?],
            )?;
        }
        tx.commit()?;
        Ok(SessionReport { id, ..report.clone() })
    }

    /// How a session went over time; `None` for one saved before 1.4.0.
    pub fn timeline(&self, session_id: i64) -> rusqlite::Result<Option<Timeline>> {
        let json = self
            .conn
            .query_row(
                "SELECT t.timeline FROM timelines t JOIN sessions s ON s.id = t.session_id
                 WHERE t.session_id = ?1 AND t.started_ms = s.started_ms",
                params![session_id],
                |r| r.get::<_, String>(0),
            )
            .optional()?;
        Ok(json.and_then(|j| serde_json::from_str(&j).ok()))
    }

    /// Newest first, optionally for one game.
    pub fn sessions(&self, game_exe: Option<&str>, limit: u32) -> rusqlite::Result<SessionList> {
        let mut stmt = self.conn.prepare(
            "SELECT id, report FROM sessions WHERE (?1 IS NULL OR game_exe = ?1) ORDER BY started_ms DESC LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![game_exe.map(str::to_ascii_lowercase), limit], row_to_report)?;
        Ok(rows.filter_map(Result::ok).flatten().collect())
    }

    /// The latest sessions of a game whose stutters and lows can be compared, oldest first. Before 1.3.0 every
    /// generated frame could count as a stutter; reports from since then have a `renderedFps` key.
    pub fn comparable_sessions(&self, game_exe: &str, limit: u32) -> rusqlite::Result<SessionList> {
        let mut stmt = self.conn.prepare(
            "SELECT id, report FROM sessions
             WHERE game_exe = ?1 AND kind = 'session' AND instr(report, '\"renderedFps\":') > 0
             ORDER BY started_ms DESC LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![game_exe.to_ascii_lowercase(), limit], row_to_report)?;
        let mut list: SessionList = rows.filter_map(Result::ok).flatten().collect();
        list.reverse();
        Ok(list)
    }

    pub fn session(&self, id: i64) -> rusqlite::Result<Option<SessionReport>> {
        self.conn
            .query_row("SELECT id, report FROM sessions WHERE id = ?1", params![id], row_to_report)
            .optional()
            .map(Option::flatten)
    }

    /// The run of the same game and kind just before this one.
    pub fn previous(&self, report: &SessionReport) -> rusqlite::Result<Option<SessionReport>> {
        self.conn
            .query_row(
                "SELECT id, report FROM sessions WHERE game_exe = ?1 AND kind = ?3 AND started_ms < ?2
                 ORDER BY started_ms DESC LIMIT 1",
                params![report.game_exe, report.started_ms, report.kind.as_str()],
                row_to_report,
            )
            .optional()
            .map(Option::flatten)
    }

    pub fn delete_session(&self, id: i64) -> rusqlite::Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute("DELETE FROM timelines WHERE session_id = ?1", params![id])?;
        tx.execute("DELETE FROM sessions WHERE id = ?1", params![id])?;
        tx.commit()
    }

    /// The DLSS comparison of one game, in the order the modes are shown.
    pub fn dlss_results(&self, game_exe: &str) -> rusqlite::Result<Vec<DlssResult>> {
        let mut stmt = self.conn.prepare("SELECT result FROM dlss_results WHERE game_exe = ?1")?;
        let rows = stmt.query_map(params![game_exe.to_ascii_lowercase()], |r| r.get::<_, String>(0))?;
        let found: Vec<DlssResult> =
            rows.filter_map(Result::ok).filter_map(|json| serde_json::from_str(&json).ok()).collect();
        Ok(DlssMode::ALL.iter().filter_map(|m| found.iter().find(|r| r.mode == *m).cloned()).collect())
    }

    /// Keeps the newest measurement of each mode.
    pub fn save_dlss_result(&self, game_exe: &str, result: &DlssResult) -> rusqlite::Result<()> {
        let json = to_json(result)?;
        self.conn
            .execute(
                "INSERT INTO dlss_results (game_exe, mode, result) VALUES (?1, ?2, ?3)
                 ON CONFLICT (game_exe, mode) DO UPDATE SET result = excluded.result",
                params![game_exe.to_ascii_lowercase(), result.mode.as_str(), json],
            )
            .map(|_| ())
    }

    pub fn clear_dlss_results(&self, game_exe: &str) -> rusqlite::Result<()> {
        self.conn
            .execute("DELETE FROM dlss_results WHERE game_exe = ?1", params![game_exe.to_ascii_lowercase()])
            .map(|_| ())
    }

    pub fn profiles(&self) -> rusqlite::Result<Vec<Profile>> {
        let mut stmt = self.conn.prepare("SELECT profile FROM profiles ORDER BY game_exe")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        Ok(rows
            .filter_map(Result::ok)
            .filter_map(|json| serde_json::from_str::<Profile>(&json).ok())
            .map(Profile::sanitized)
            .collect())
    }

    /// Saves a profile; an empty one is deleted instead, so it falls back to the default.
    pub fn save_profile(&self, profile: &Profile) -> rusqlite::Result<Profile> {
        let p = profile.clone().sanitized();
        if p.is_empty() {
            self.conn.execute("DELETE FROM profiles WHERE game_exe = ?1", params![p.game_exe])?;
            return Ok(p);
        }
        let json = to_json(&p)?;
        self.conn.execute(
            "INSERT INTO profiles (game_exe, profile) VALUES (?1, ?2)
             ON CONFLICT (game_exe) DO UPDATE SET profile = excluded.profile",
            params![p.game_exe, json],
        )?;
        Ok(p)
    }
}

fn to_json(value: &impl serde::Serialize) -> rusqlite::Result<String> {
    serde_json::to_string(value).map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))
}

/// A report that no longer parses (from a newer version, say) is skipped rather than failing the whole list.
fn row_to_report(r: &rusqlite::Row) -> rusqlite::Result<Option<SessionReport>> {
    let id: i64 = r.get(0)?;
    let json: String = r.get(1)?;
    Ok(serde_json::from_str::<SessionReport>(&json).ok().map(|rep| SessionReport { id, ..rep }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version(store: &Store) -> i32 {
        store.conn.pragma_query_value(None, "user_version", |r| r.get(0)).unwrap()
    }

    #[test]
    fn an_export_includes_what_is_still_in_the_write_ahead_log() {
        let dir = std::env::temp_dir().join(format!("frameculprit-store-export-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (from, to) = (dir.join("from.db"), dir.join("to.db"));
        // The first connection stays open, so its rows are in the write-ahead log and not in the main file:
        // the state the database is in while the app runs, and after it was killed.
        let open = Store::open(&from).unwrap();
        open.add_session(&report("a.exe", 1.0, 60.0), None).unwrap();
        open.add_session(&report("a.exe", 2.0, 70.0), None).unwrap();
        Store::export(&from, &to).unwrap();
        assert_eq!(Store::open(&to).unwrap().sessions(None, 10).unwrap().len(), 2);
        assert!(Store::export(&from, &to).is_err(), "an existing file is never overwritten");
        drop(open);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_half_finished_upgrade_is_completed_not_refused() {
        // What an older version left behind when it stopped between adding the column and counting the step:
        // every later start then failed on "duplicate column" and history was gone for good.
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE sessions (id INTEGER PRIMARY KEY, game_exe TEXT NOT NULL, started_ms REAL NOT NULL, report TEXT NOT NULL);
             CREATE TABLE profiles (game_exe TEXT PRIMARY KEY, profile TEXT NOT NULL);
             ALTER TABLE sessions ADD COLUMN kind TEXT NOT NULL DEFAULT 'session';
             PRAGMA user_version = 1;",
        )
        .unwrap();
        let store = Store::init(conn).expect("opens");
        assert_eq!(version(&store), SCHEMA_VERSION);
        store.add_session(&report("a.exe", 1.0, 60.0), None).expect("usable");
    }

    #[test]
    fn a_version_one_database_gains_the_kind_column() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE sessions (id INTEGER PRIMARY KEY, game_exe TEXT NOT NULL, started_ms REAL NOT NULL, report TEXT NOT NULL);
             CREATE TABLE profiles (game_exe TEXT PRIMARY KEY, profile TEXT NOT NULL);
             PRAGMA user_version = 1;",
        )
        .unwrap();
        let store = Store::init(conn).expect("opens");
        assert_eq!(version(&store), SCHEMA_VERSION);
        store.add_session(&report("a.exe", 1.0, 60.0), None).expect("the new column is there");
        assert_eq!(version(&Store::open_in_memory().unwrap()), SCHEMA_VERSION, "a new database starts current");
    }

    fn report(game: &str, started: f64, avg: f32) -> SessionReport {
        SessionReport {
            id: 0,
            game_exe: game.into(),
            game_name: game.into(),
            started_ms: started,
            ended_ms: started + 600_000.0,
            duration_s: 600.0,
            frames: 1000,
            avg_fps: Some(avg),
            low1_fps: None,
            low01_fps: None,
            stutters: 0,
            causes: vec![],
            cpu_peak_c: None,
            gpu_peak_c: None,
            ram_peak_mb: None,
            ram_peak_pct: None,
            game_ram_peak_mb: None,
            verdict: None,
            verdict_share: None,
            profile: None,
            ..Default::default()
        }
    }

    #[test]
    fn only_sessions_since_1_3_0_are_comparable() {
        let s = Store::open_in_memory().unwrap();
        let old = serde_json::to_string(&report("cs2.exe", 1.0, 60.0)).unwrap().replace("\"renderedFps\":null,", "");
        s.conn
            .execute("INSERT INTO sessions (game_exe, started_ms, report) VALUES ('cs2.exe', 1.0, ?1)", params![old])
            .unwrap();
        for t in [2.0, 3.0, 4.0] {
            s.add_session(&report("cs2.exe", t, 60.0), None).unwrap();
        }
        s.add_session(&report("r5apex.exe", 5.0, 60.0), None).unwrap();
        s.add_session(
            &SessionReport { kind: crate::session::ReportKind::Benchmark, ..report("cs2.exe", 6.0, 60.0) },
            None,
        )
        .unwrap();
        let times = |n| s.comparable_sessions("CS2.exe", n).unwrap().iter().map(|r| r.started_ms).collect::<Vec<_>>();
        assert_eq!(times(10), [2.0, 3.0, 4.0]);
        assert_eq!(times(2), [3.0, 4.0], "the latest ones, oldest first");
    }

    #[test]
    fn stores_sessions_and_finds_the_previous_one() {
        let s = Store::open_in_memory().unwrap();
        let a = s.add_session(&report("cs2.exe", 1000.0, 200.0), None).unwrap();
        s.add_session(&report("r5apex.exe", 2000.0, 140.0), None).unwrap();
        let c = s.add_session(&report("cs2.exe", 3000.0, 230.0), None).unwrap();
        assert!(c.id > a.id);

        assert_eq!(s.sessions(None, 10).unwrap().len(), 3);
        let cs2 = s.sessions(Some("CS2.exe"), 10).unwrap();
        assert_eq!(cs2.iter().map(|r| r.avg_fps).collect::<Vec<_>>(), vec![Some(230.0), Some(200.0)], "newest first");
        assert_eq!(s.previous(&c).unwrap().unwrap().id, a.id);
        assert!(s.previous(&a).unwrap().is_none());
        assert_eq!(s.session(c.id).unwrap().unwrap().avg_fps, Some(230.0));

        s.delete_session(a.id).unwrap();
        assert!(s.session(a.id).unwrap().is_none());
    }

    #[test]
    fn benchmark_runs_from_before_are_compared_with_each_other() {
        let s = Store::open_in_memory().unwrap();
        let bench =
            |t: f64| SessionReport { kind: crate::session::ReportKind::Benchmark, ..report("cs2.exe", t, 250.0) };
        let b1 = s.add_session(&bench(1000.0), None).unwrap();
        let session = s.add_session(&report("cs2.exe", 2000.0, 200.0), None).unwrap();
        let b2 = s.add_session(&bench(3000.0), None).unwrap();
        assert_eq!(s.previous(&b2).unwrap().unwrap().id, b1.id);
        assert!(s.previous(&session).unwrap().is_none(), "a session skips benchmarks");
        assert_eq!(s.session(b2.id).unwrap().unwrap().kind, crate::session::ReportKind::Benchmark);
    }

    #[test]
    fn upgrades_a_version_1_database() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE sessions (id INTEGER PRIMARY KEY, game_exe TEXT NOT NULL, started_ms REAL NOT NULL, report TEXT NOT NULL);
             CREATE TABLE profiles (game_exe TEXT PRIMARY KEY, profile TEXT NOT NULL);
             PRAGMA user_version = 1;",
        )
        .unwrap();
        let old = serde_json::to_string(&report("cs2.exe", 1.0, 100.0)).unwrap();
        conn.execute("INSERT INTO sessions (game_exe, started_ms, report) VALUES ('cs2.exe', 1.0, ?1)", params![old])
            .unwrap();
        let s = Store::init(conn).unwrap();
        let newer = s.add_session(&report("cs2.exe", 2.0, 120.0), None).unwrap();
        assert_eq!(s.previous(&newer).unwrap().unwrap().avg_fps, Some(100.0), "old rows count as sessions");
    }

    #[test]
    fn a_version_two_database_keeps_its_rows_and_gains_the_dlss_table() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE sessions (id INTEGER PRIMARY KEY, game_exe TEXT NOT NULL, started_ms REAL NOT NULL, report TEXT NOT NULL, kind TEXT NOT NULL DEFAULT 'session');
             CREATE TABLE profiles (game_exe TEXT PRIMARY KEY, profile TEXT NOT NULL);
             PRAGMA user_version = 2;",
        )
        .unwrap();
        // As 1.2.1 wrote it: no `renderedFps`.
        let mut old = serde_json::to_value(report("cs2.exe", 1.0, 100.0)).unwrap();
        old.as_object_mut().unwrap().remove("renderedFps").expect("the new field");
        conn.execute(
            "INSERT INTO sessions (game_exe, started_ms, report) VALUES ('cs2.exe', 1.0, ?1)",
            params![old.to_string()],
        )
        .unwrap();
        let s = Store::init(conn).unwrap();
        assert_eq!(version(&s), SCHEMA_VERSION);
        assert_eq!(s.sessions(None, 10).unwrap()[0].rendered_fps, None);
        assert!(s.dlss_results("cs2.exe").unwrap().is_empty());
    }

    #[test]
    fn a_version_three_database_gains_the_timelines() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE sessions (id INTEGER PRIMARY KEY, game_exe TEXT NOT NULL, started_ms REAL NOT NULL, report TEXT NOT NULL, kind TEXT NOT NULL DEFAULT 'session');
             CREATE TABLE profiles (game_exe TEXT PRIMARY KEY, profile TEXT NOT NULL);
             CREATE TABLE dlss_results (game_exe TEXT NOT NULL, mode TEXT NOT NULL, result TEXT NOT NULL, PRIMARY KEY (game_exe, mode));
             PRAGMA user_version = 3;",
        )
        .unwrap();
        let old = serde_json::to_string(&report("cs2.exe", 1.0, 100.0)).unwrap();
        conn.execute("INSERT INTO sessions (game_exe, started_ms, report) VALUES ('cs2.exe', 1.0, ?1)", params![old])
            .unwrap();
        let s = Store::init(conn).unwrap();
        assert_eq!(version(&s), SCHEMA_VERSION);
        let old = &s.sessions(None, 10).unwrap()[0];
        assert_eq!(s.timeline(old.id).unwrap(), None, "a session from before has none");
        s.add_session(&report("cs2.exe", 2.0, 100.0), Some(&Timeline::default())).unwrap();
    }

    #[test]
    fn a_timeline_is_saved_and_deleted_with_its_session() {
        let s = Store::open_in_memory().unwrap();
        let t = Timeline { step_s: 2, fps: vec![Some(60.5), None], ..Default::default() };
        let a = s.add_session(&report("a.exe", 1.0, 60.0), Some(&t)).unwrap();
        assert_eq!(s.timeline(a.id).unwrap(), Some(t.clone()));
        s.delete_session(a.id).unwrap();
        // SQLite gives the freed id to the next session, which must not inherit the timeline.
        let b = s.add_session(&report("a.exe", 2.0, 60.0), None).unwrap();
        assert_eq!((b.id, s.timeline(b.id).unwrap()), (a.id, None));

        // Deleted by 1.3.0, which doesn't know the table, and the id used again.
        let c = s.add_session(&report("a.exe", 3.0, 60.0), Some(&t)).unwrap();
        s.conn.execute("DELETE FROM sessions WHERE id = ?1", params![c.id]).unwrap();
        let d = s.add_session(&report("a.exe", 4.0, 60.0), None).unwrap();
        assert_eq!((d.id, s.timeline(d.id).unwrap()), (c.id, None));
    }

    #[test]
    fn dlss_results_are_kept_per_game_and_mode() {
        let s = Store::open_in_memory().unwrap();
        let result = |mode, fps| DlssResult {
            mode,
            measured_ms: 1.0,
            seconds: 30.0,
            fps,
            rendered_fps: None,
            low1_fps: None,
            doubt: None,
        };
        s.save_dlss_result("Game.exe", &result(DlssMode::FrameGen, 90.0)).unwrap();
        s.save_dlss_result("game.exe", &result(DlssMode::Off, 40.0)).unwrap();
        s.save_dlss_result("game.exe", &result(DlssMode::Off, 42.0)).unwrap();
        s.save_dlss_result("other.exe", &result(DlssMode::On, 60.0)).unwrap();
        let game = s.dlss_results("GAME.exe").unwrap();
        assert_eq!(
            game.iter().map(|r| (r.mode, r.fps)).collect::<Vec<_>>(),
            [(DlssMode::Off, 42.0), (DlssMode::FrameGen, 90.0)]
        );
        s.clear_dlss_results("game.exe").unwrap();
        assert!(s.dlss_results("game.exe").unwrap().is_empty());
        assert_eq!(s.dlss_results("other.exe").unwrap().len(), 1, "another game's stay");
    }

    #[test]
    fn profiles_save_update_and_empty_ones_are_removed() {
        let s = Store::open_in_memory().unwrap();
        s.save_profile(&Profile { fps_cap: Some(237), ..Profile::for_game("CS2.exe") }).unwrap();
        s.save_profile(&Profile { fps_cap: Some(240), ..Profile::for_game("cs2.exe") }).unwrap();
        s.save_profile(&Profile { lower_priority: vec!["chrome".into()], ..Profile::default() }).unwrap();
        let all = s.profiles().unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(all.iter().find(|p| p.game_exe == "cs2.exe").unwrap().fps_cap, Some(240));

        s.save_profile(&Profile::for_game("cs2.exe")).unwrap();
        assert_eq!(s.profiles().unwrap().len(), 1, "an empty profile falls back to the default");
    }

    #[test]
    fn reopening_a_file_keeps_data() {
        let dir = std::env::temp_dir().join(format!("frameculprit-store-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("hitchwise.db");
        Store::open(&path).unwrap().add_session(&report("cs2.exe", 1.0, 1.0), None).unwrap();
        assert_eq!(Store::open(&path).unwrap().sessions(None, 5).unwrap().len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
