//! Session history and profiles in SQLite (`hitchwise.db` in the app's local data folder).

use std::path::Path;

use rusqlite::{Connection, OptionalExtension, params};

use crate::profile::Profile;
use crate::session::SessionReport;

const SCHEMA_VERSION: i32 = 2;

pub struct Store {
    conn: Connection,
}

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
            let has_kind = conn.prepare("SELECT 1 FROM pragma_table_info('sessions') WHERE name = 'kind'")?.exists([])?;
            let add = if has_kind { "" } else { "ALTER TABLE sessions ADD COLUMN kind TEXT NOT NULL DEFAULT 'session';" };
            conn.execute_batch(&format!("BEGIN IMMEDIATE; {add} PRAGMA user_version = {SCHEMA_VERSION}; COMMIT;"))?;
        }
        Ok(Self { conn })
    }

    /// Saves a finished session and returns it with its id.
    pub fn add_session(&self, report: &SessionReport) -> rusqlite::Result<SessionReport> {
        let json = serde_json::to_string(report).map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
        self.conn.execute(
            "INSERT INTO sessions (game_exe, started_ms, report, kind) VALUES (?1, ?2, ?3, ?4)",
            params![report.game_exe, report.started_ms, json, report.kind.as_str()],
        )?;
        Ok(SessionReport { id: self.conn.last_insert_rowid(), ..report.clone() })
    }

    /// Newest first, optionally for one game.
    pub fn sessions(&self, game_exe: Option<&str>, limit: u32) -> rusqlite::Result<SessionList> {
        let mut stmt = self.conn.prepare(
            "SELECT id, report FROM sessions WHERE (?1 IS NULL OR game_exe = ?1) ORDER BY started_ms DESC LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![game_exe.map(str::to_ascii_lowercase), limit], row_to_report)?;
        Ok(rows.filter_map(Result::ok).flatten().collect())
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
        self.conn.execute("DELETE FROM sessions WHERE id = ?1", params![id]).map(|_| ())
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
        let json = serde_json::to_string(&p).map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
        self.conn.execute(
            "INSERT INTO profiles (game_exe, profile) VALUES (?1, ?2)
             ON CONFLICT (game_exe) DO UPDATE SET profile = excluded.profile",
            params![p.game_exe, json],
        )?;
        Ok(p)
    }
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
        open.add_session(&report("a.exe", 1.0, 60.0)).unwrap();
        open.add_session(&report("a.exe", 2.0, 70.0)).unwrap();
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
        store.add_session(&report("a.exe", 1.0, 60.0)).expect("usable");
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
        store.add_session(&report("a.exe", 1.0, 60.0)).expect("the new column is there");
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
    fn stores_sessions_and_finds_the_previous_one() {
        let s = Store::open_in_memory().unwrap();
        let a = s.add_session(&report("cs2.exe", 1000.0, 200.0)).unwrap();
        s.add_session(&report("r5apex.exe", 2000.0, 140.0)).unwrap();
        let c = s.add_session(&report("cs2.exe", 3000.0, 230.0)).unwrap();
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
        let bench = |t: f64| SessionReport { kind: crate::session::ReportKind::Benchmark, ..report("cs2.exe", t, 250.0) };
        let b1 = s.add_session(&bench(1000.0)).unwrap();
        let session = s.add_session(&report("cs2.exe", 2000.0, 200.0)).unwrap();
        let b2 = s.add_session(&bench(3000.0)).unwrap();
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
        conn.execute("INSERT INTO sessions (game_exe, started_ms, report) VALUES ('cs2.exe', 1.0, ?1)", params![old]).unwrap();
        let s = Store::init(conn).unwrap();
        let newer = s.add_session(&report("cs2.exe", 2.0, 120.0)).unwrap();
        assert_eq!(s.previous(&newer).unwrap().unwrap().avg_fps, Some(100.0), "old rows count as sessions");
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
        Store::open(&path).unwrap().add_session(&report("cs2.exe", 1.0, 1.0)).unwrap();
        assert_eq!(Store::open(&path).unwrap().sessions(None, 5).unwrap().len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
