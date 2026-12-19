//! The DLSS comparison: passes a finished measurement from the capture to the history database, and keeps the results
//! of the running game (or the last one) at hand for the snapshots.

use std::sync::Mutex;

use frameculprit_core::dlss::{DlssMode, DlssResult, DlssStatus};
use frameculprit_core::model::GameView;
use frameculprit_core::store::{Store, StoreResult};

use crate::gamesession::GameSessions;
use crate::presentmon::FrameCapture;

#[derive(Default)]
pub struct DlssComparison {
    /// Everything but `measuring`, which the capture knows.
    shown: Mutex<DlssStatus>,
}

impl DlssComparison {
    /// Another game started: shows what was measured for it before. A game that ended keeps its results on show.
    pub fn set_game(&self, game: Option<&GameView>, capture: &FrameCapture, sessions: &GameSessions) {
        let stopped = capture.cancel_measure();
        let Ok(mut shown) = self.shown.lock() else { return };
        let message = stopped.then(|| "Nothing saved: the game closed while it was being measured.".to_string());
        match game {
            Some(g) => {
                *shown = DlssStatus {
                    results: with_store(sessions, |s| s.dlss_results(&g.exe)).unwrap_or_default(),
                    game_exe: Some(g.exe.clone()),
                    game_name: Some(g.name.clone()),
                    message,
                    ..Default::default()
                }
            }
            None => shown.message = message,
        }
    }

    pub fn start(&self, mode: DlssMode, capture: &FrameCapture) -> Result<(), String> {
        capture.measure(mode)?;
        if let Ok(mut shown) = self.shown.lock() {
            shown.message = None;
        }
        Ok(())
    }

    /// Once a second: saves a measurement that just finished.
    pub fn tick(&self, capture: &FrameCapture, sessions: &GameSessions) -> DlssStatus {
        let (measuring, done) = capture.tick_measure();
        let Ok(mut shown) = self.shown.lock() else { return DlssStatus::default() };
        match done {
            Some(Ok(result)) => {
                log::info!("dlss comparison: {result:?}");
                let exe = shown.game_exe.clone();
                shown.message = save(&mut shown.results, exe, result, sessions).err();
            }
            Some(Err(why)) => shown.message = Some(why),
            None => {}
        }
        DlssStatus { measuring, ..shown.clone() }
    }

    /// Forgets the results on show.
    pub fn clear(&self, sessions: &GameSessions) -> Result<(), String> {
        let mut shown = self.shown.lock().map_err(|e| e.to_string())?;
        if let Some(exe) = &shown.game_exe {
            with_store(sessions, |s| s.clear_dlss_results(exe))?;
        }
        shown.results.clear();
        shown.message = None;
        Ok(())
    }
}

/// Adds the result to the ones on show even when it can't be kept, so the half minute wasn't for nothing.
fn save(
    results: &mut Vec<DlssResult>,
    exe: Option<String>,
    result: DlssResult,
    sessions: &GameSessions,
) -> Result<(), String> {
    results.retain(|r| r.mode != result.mode);
    results.push(result.clone());
    results.sort_by_key(|r| r.mode as u8);
    let exe = exe.ok_or("The result isn't saved: there is no game.")?;
    with_store(sessions, |s| s.save_dlss_result(&exe, &result))
        .map_err(|e| format!("The result can't be kept for next time: {e}"))
}

fn with_store<T>(sessions: &GameSessions, f: impl FnOnce(&Store) -> StoreResult<T>) -> Result<T, String> {
    let store = sessions.store.lock().map_err(|e| e.to_string())?;
    let store = store.as_ref().ok_or("the history database couldn't be opened")?;
    f(store).map_err(|e| {
        log::warn!("dlss comparison: {e}");
        e.to_string()
    })
}
