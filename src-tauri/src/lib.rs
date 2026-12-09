mod activity;
mod appctl;
mod clips;
mod collector;
mod dashboard;
mod diag;
mod gamesession;
mod limiter;
mod logging;
mod migrate;
mod overlay;
mod ping;
mod presentmon;
mod runenv;
mod settings_store;
mod setup;
mod sidecar;
mod tuning;
mod updater;
mod widget_feed;
mod win;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use frameculprit_core::hotkey;
use frameculprit_core::links::Link;
use frameculprit_core::model::{CloseMode, CloseOutcome, PowerPlan, Snapshot};
use frameculprit_core::profile::Profile;
use frameculprit_core::session::{SessionReport, SessionReportView};
use frameculprit_core::setup::{SettingsPage, SetupReport};
use frameculprit_core::store::Store;
use frameculprit_core::settings::Settings;
use tauri::window::Color;
use tauri::{AppHandle, Emitter, Manager, Runtime, State, Theme, WebviewUrl, WebviewWindowBuilder};

use activity::ActivitySampler;
use appctl::AppControl;
use gamesession::GameSessions;
use overlay::Overlay;
use win::hotkey::HotkeyListener;
use ping::Pinger;
use presentmon::FrameCapture;
use sidecar::Sidecar;
use updater::Updater;

pub struct AppState {
    pub settings: Mutex<Settings>,
    pub sidecar: Sidecar,
    pub capture: FrameCapture,
    pub activity: ActivitySampler,
    pub apps: AppControl,
    pub ping: Pinger,
    pub overlay: Overlay,
    pub hotkey: HotkeyListener,
    pub alerts: Mutex<frameculprit_core::alerts::AlertEngine>,
    /// Feeds the Xbox Game Bar widget, when it's installed.
    pub widget: widget_feed::WidgetFeedWriter,
    /// Instant replay and recording.
    pub clips: clips::Clips,
    pub clip_save_hotkey: HotkeyListener,
    pub clip_record_hotkey: HotkeyListener,
    pub sessions: GameSessions,
    /// Fan curves and graphics card tuning.
    pub tuning: tuning::Tuning,
    pub updater: Updater,
    pub latest: Mutex<Option<Snapshot>>,
    /// Things that went wrong before the window could show them (settings that couldn't be read, history that
    /// couldn't be opened). The dashboard collects them once it has loaded.
    pub notices: Mutex<Vec<String>>,
}

#[tauri::command]
fn get_snapshot(state: State<'_, Arc<AppState>>) -> Option<Snapshot> {
    collector::latest(&state)
}

#[tauri::command]
fn get_settings(state: State<'_, Arc<AppState>>) -> Settings {
    state.settings.lock().map(|s| s.clone()).unwrap_or_default()
}

/// Saves the settings the UI edited. Off the main thread: turning the kernel driver on or off restarts the sensor
/// helper, which can take a few seconds.
#[tauri::command]
async fn set_settings(app: AppHandle, settings: Settings) -> Result<Settings, String> {
    tauri::async_runtime::spawn_blocking(move || apply_settings(&app, settings)).await.map_err(|e| e.to_string())?
}

fn apply_settings(app: &AppHandle, incoming: Settings) -> Result<Settings, String> {
    let state = app.state::<Arc<AppState>>();
    let incoming = incoming.sanitized();
    let was_on = state.settings.lock().map(|s| s.start_with_windows).unwrap_or(false);
    if incoming.start_with_windows != was_on {
        win::autostart::set(incoming.start_with_windows, true)?;
    }
    let settings = settings_store::update(app, &state, |current| {
        // Tuning settings change through the tuning commands only (and by themselves, after a crash or a driver
        // reset), so the UI's copy, which may be older, never overwrites them.
        let tuning = std::mem::take(&mut current.tuning);
        *current = incoming;
        current.tuning = tuning;
    })?;
    state.sidecar.set_no_driver(settings.disable_driver);
    state.hotkey.set(hotkey::parse(&settings.overlay.hotkey).ok());
    state.clip_save_hotkey.set(hotkey::parse(&settings.clips.save_hotkey).ok());
    state.clip_record_hotkey.set(hotkey::parse(&settings.clips.record_hotkey).ok());
    // The overlay window reads the preset and temperature unit from here.
    let _ = app.emit("settings", &settings);
    Ok(settings)
}

/// What went wrong before the window was there to show it. Each notice is handed over once.
#[tauri::command]
fn take_notices(state: State<'_, Arc<AppState>>) -> Vec<String> {
    state.notices.lock().map(|mut n| std::mem::take(&mut *n)).unwrap_or_default()
}

/// The window's own errors (a command that failed, a page that crashed), so they reach the log file that a bug
/// report includes.
#[tauri::command]
fn log_ui_error(message: String) {
    let text: String = message.chars().take(2000).collect();
    log::error!("window: {text}");
}

/// Adds the user to "Performance Log Users" (one UAC prompt) so frame capture works without admin after the
/// next sign-in. Runs off the main thread because it waits for the prompt.
#[tauri::command]
async fn allow_frame_capture(app: AppHandle) -> Result<Settings, String> {
    tauri::async_runtime::spawn_blocking(win::perf_log_users::request_membership)
        .await
        .map_err(|e| e.to_string())??;
    let state = app.state::<Arc<AppState>>();
    settings_store::update(&app, &state, |s| s.perf_log_users_requested = true)
}

/// Closes background apps the user confirmed. Waits while they shut down, so it runs off the main thread.
#[tauri::command]
async fn close_apps(app: AppHandle, keys: Vec<String>, mode: CloseMode) -> Result<Vec<CloseOutcome>, String> {
    tauri::async_runtime::spawn_blocking(move || app.state::<Arc<AppState>>().apps.close(&keys, mode))
        .await
        .map_err(|e| e.to_string())
}

/// Reopens apps closed "until the game ends" right away.
#[tauri::command]
async fn reopen_closed_apps(app: AppHandle) -> Result<Vec<CloseOutcome>, String> {
    tauri::async_runtime::spawn_blocking(move || app.state::<Arc<AppState>>().apps.reopen_all())
        .await
        .map_err(|e| e.to_string())
}

/// The overlay page reports its content height. Async so it never runs on the main thread, which the overlay
/// manager may be waiting on while it creates the window.
#[tauri::command]
async fn overlay_resize(state: State<'_, Arc<AppState>>, height: f64) -> Result<(), String> {
    state.overlay.set_height(height);
    Ok(())
}

#[tauri::command]
async fn list_sessions(state: State<'_, Arc<AppState>>, game_exe: Option<String>, limit: Option<u32>) -> Result<Vec<SessionReport>, String> {
    let store = state.sessions.store.lock().map_err(|e| e.to_string())?;
    let store = store.as_ref().ok_or("Session history isn't available (the database couldn't be opened).")?;
    store.sessions(game_exe.as_deref(), limit.unwrap_or(200)).map_err(|e| e.to_string())
}

#[tauri::command]
async fn session_report(state: State<'_, Arc<AppState>>, id: i64) -> Result<Option<SessionReportView>, String> {
    let store = state.sessions.store.lock().map_err(|e| e.to_string())?;
    let store = store.as_ref().ok_or("Session history isn't available.")?;
    let Some(report) = store.session(id).map_err(|e| e.to_string())? else { return Ok(None) };
    let previous = store.previous(&report).map_err(|e| e.to_string())?;
    Ok(Some(SessionReportView::new(report, previous)))
}

#[tauri::command]
async fn delete_session(state: State<'_, Arc<AppState>>, id: i64) -> Result<(), String> {
    let store = state.sessions.store.lock().map_err(|e| e.to_string())?;
    store.as_ref().ok_or("Session history isn't available.")?.delete_session(id).map_err(|e| e.to_string())
}

/// Report `a` with `b` alongside, for A/B: any two reports.
#[tauri::command]
async fn compare_reports(state: State<'_, Arc<AppState>>, a: i64, b: i64) -> Result<Option<SessionReportView>, String> {
    let store = state.sessions.store.lock().map_err(|e| e.to_string())?;
    let store = store.as_ref().ok_or("Session history isn't available.")?;
    let (Some(a), Some(b)) = (store.session(a).map_err(|e| e.to_string())?, store.session(b).map_err(|e| e.to_string())?) else {
        return Ok(None);
    };
    Ok(Some(SessionReportView::new(a, Some(b))))
}

/// Saves the last seconds of the game (instant replay). Returns the file.
#[tauri::command]
async fn save_replay(app: AppHandle) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || app.state::<Arc<AppState>>().clips.save_replay()).await.map_err(|e| e.to_string())?
}

/// Starts recording the game, or stops the recording in progress.
#[tauri::command]
async fn toggle_recording(app: AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<Arc<AppState>>();
        let game = collector::latest(&state).and_then(|s| s.game);
        let cfg = state.settings.lock().map(|s| s.clips.clone()).unwrap_or_default();
        state.clips.toggle_record(game.as_ref(), &cfg)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
fn dismiss_clip(state: State<'_, Arc<AppState>>) {
    state.clips.dismiss();
}

/// Shows the newest clip in Explorer, or opens the clips folder when there isn't one.
/// Lets the user choose where clips are saved, with Windows' folder dialog. `None` when they cancelled. The
/// window saves the answer with the rest of the settings.
#[tauri::command]
async fn pick_clips_folder(app: AppHandle) -> Result<Option<String>, String> {
    let state = app.state::<Arc<AppState>>();
    let current = state.settings.lock().ok().and_then(|s| s.clips.folder.clone()).map(std::path::PathBuf::from);
    let start = current.filter(|dir| dir.is_dir()).or_else(|| win::folders::videos().ok());
    let owner = app.get_webview_window(dashboard::LABEL).and_then(|w| w.hwnd().ok()).map(|h| h.0 as isize);
    let picked =
        tauri::async_runtime::spawn_blocking(move || win::folders::pick(owner, "Where should FrameCulprit save clips?", start.as_deref()))
            .await
            .map_err(|e| e.to_string())??;
    Ok(picked.map(|p| p.to_string_lossy().into_owned()))
}

#[tauri::command]
async fn reveal_clips(app: AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<Arc<AppState>>();
        match state.clips.last_saved() {
            Some(p) if std::path::Path::new(&p).exists() => win::folders::reveal(&p),
            _ => {
                let folder = state.settings.lock().ok().and_then(|s| s.clips.folder.clone());
                let dir = match folder {
                    Some(f) => std::path::PathBuf::from(f),
                    None => win::folders::videos()?,
                };
                // The folder is text the user typed. Only an existing folder is handed to the shell, which would
                // otherwise run whatever that text names.
                if !dir.is_dir() {
                    return Err(format!("The clips folder ({}) doesn't exist.", dir.display()));
                }
                win::shell_launch::launch(&dir.to_string_lossy(), "")
            }
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Shows one of a report's CSV files in Explorer. Takes the report and an index, never a path from the UI.
#[tauri::command]
async fn reveal_report_file(state: State<'_, Arc<AppState>>, id: i64, index: usize) -> Result<(), String> {
    let path = {
        let store = state.sessions.store.lock().map_err(|e| e.to_string())?;
        let store = store.as_ref().ok_or("Session history isn't available.")?;
        let report = store.session(id).map_err(|e| e.to_string())?.ok_or("That report was deleted.")?;
        report.files.get(index).cloned().ok_or("That file isn't part of the report.")?
    };
    if !std::path::Path::new(&path).exists() {
        return Err("The file was moved or deleted.".into());
    }
    tauri::async_runtime::spawn_blocking(move || win::folders::reveal(&path)).await.map_err(|e| e.to_string())?
}

/// Saves a share image the UI drew (PNG bytes) to Pictures\FrameCulprit and shows it in Explorer.
#[tauri::command]
async fn save_share_card(png: Vec<u8>, name: String) -> Result<String, String> {
    if png.len() < 8 || png[..8] != [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A] || png.len() > 20_000_000 {
        return Err("That isn't a PNG image.".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let stem = frameculprit_core::csv::file_stem(&name, &frameculprit_core::diagnostics::file_timestamp(
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()),
        ), "FrameCulprit");
        let path = win::folders::pictures()?.join(format!("{stem}.png"));
        std::fs::write(&path, png).map_err(|e| e.to_string())?;
        let shown = path.to_string_lossy().into_owned();
        let _ = win::folders::reveal(&shown);
        Ok(shown)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Tries new tuning settings; they're undone after 15 s unless kept.
#[tauri::command]
fn tuning_apply(
    state: State<'_, Arc<AppState>>,
    gpu: frameculprit_core::tuning::GpuTune,
    fans_on: bool,
    set: frameculprit_core::tuning::FanSet,
) -> Result<(), String> {
    state.tuning.apply(gpu, fans_on, set)
}

#[tauri::command]
fn tuning_keep(app: AppHandle, state: State<'_, Arc<AppState>>) -> Result<Settings, String> {
    state.tuning.keep(&app, &state)
}

#[tauri::command]
fn tuning_revert(state: State<'_, Arc<AppState>>) {
    state.tuning.revert();
}

#[tauri::command]
fn tuning_reset(app: AppHandle, state: State<'_, Arc<AppState>>) -> Result<Settings, String> {
    state.tuning.reset(&app, &state)
}

/// Off the main thread: turning tuning on or off restarts the sensor helper, which can take a few seconds.
#[tauri::command]
async fn tuning_options(app: AppHandle, enabled: bool, apply_at_start: bool) -> Result<Settings, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<Arc<AppState>>();
        state.tuning.set_options(&app, &state, enabled, apply_at_start)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
fn tuning_delete_set(app: AppHandle, state: State<'_, Arc<AppState>>, name: String) -> Result<Settings, String> {
    state.tuning.delete_set(&app, &state, &name)
}

#[tauri::command]
fn tuning_dismiss_notice(state: State<'_, Arc<AppState>>) {
    state.tuning.dismiss_notice();
}

/// Whether this game can have a driver FPS cap (NVIDIA), and the cap the driver applies now.
#[tauri::command]
async fn driver_cap_status(state: State<'_, Arc<AppState>>, exe: String) -> Result<frameculprit_core::limiter::DriverCapStatus, String> {
    let vendor = collector::latest(&state).and_then(|s| s.gpu.map(|g| g.vendor));
    tauri::async_runtime::spawn_blocking(move || limiter::status(&exe, vendor.as_deref())).await.map_err(|e| e.to_string())
}

/// Writes (or removes, with `None`) the game's FPS cap in the NVIDIA driver. May show one UAC prompt.
#[tauri::command]
async fn set_driver_cap(exe: String, fps: Option<u32>) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || limiter::set(&exe, fps)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn get_profiles(state: State<'_, Arc<AppState>>) -> Result<Vec<Profile>, String> {
    Ok(state.sessions.profiles())
}

/// Saves a profile. It takes effect the next time that game starts.
#[tauri::command]
async fn save_profile(state: State<'_, Arc<AppState>>, profile: Profile) -> Result<Profile, String> {
    let store = state.sessions.store.lock().map_err(|e| e.to_string())?;
    store.as_ref().ok_or("Profiles aren't available (the database couldn't be opened).")?.save_profile(&profile).map_err(|e| e.to_string())
}

#[tauri::command]
async fn list_power_plans() -> Result<Vec<PowerPlan>, String> {
    Ok(win::power::list())
}

/// The PC check. Read-only; about 50 ms, so off the main thread.
#[tauri::command]
async fn run_setup_check() -> Result<SetupReport, String> {
    tauri::async_runtime::spawn_blocking(setup::run).await.map_err(|e| e.to_string())
}

/// Opens the Windows Settings page a check names.
#[tauri::command]
async fn open_settings_page(page: SettingsPage) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || setup::open(page)).await.map_err(|e| e.to_string())?
}

/// Process names of the apps running now, to suggest in the profile editor.
#[tauri::command]
fn running_apps(state: State<'_, Arc<AppState>>) -> Vec<String> {
    state.apps.running_names()
}

/// Looks for a new version now (Settings → About). The result arrives with the next snapshot.
#[tauri::command]
async fn check_for_updates(app: AppHandle) -> Result<(), String> {
    updater::check(&app).await;
    Ok(())
}

/// Installs the downloaded update: FrameCulprit closes, the installer runs and starts the new version.
#[tauri::command]
async fn install_update(app: AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<Arc<AppState>>();
        let game_running = collector::latest(&state).is_some_and(|s| s.game.is_some());
        updater::install(&state, game_running)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Text for a bug report: versions, hardware, permissions and the last crash, without the user's name.
#[tauri::command]
async fn diagnostics(app: AppHandle) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || diag::collect(&app.state::<Arc<AppState>>())).await.map_err(|e| e.to_string())
}

/// Opens one of FrameCulprit's own web pages in the browser.
#[tauri::command]
async fn open_link(link: Link) -> Result<(), String> {
    let url = link.url().ok_or("That page doesn't exist yet.")?;
    tauri::async_runtime::spawn_blocking(move || win::shell_launch::launch(&url, "")).await.map_err(|e| e.to_string())?
}

/// The links that lead somewhere, so the UI can leave out a button for a page that doesn't exist yet.
#[tauri::command]
fn available_links() -> Vec<Link> {
    Link::ALL.into_iter().filter(|l| l.url().is_some()).collect()
}

#[tauri::command]
async fn open_logs_folder() -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(logging::open_dir).await.map_err(|e| e.to_string())?
}

#[tauri::command]
fn relaunch_as_admin(app: AppHandle, state: State<'_, Arc<AppState>>) -> Result<(), String> {
    let elevated = win::elevation::relaunch_as_admin()?;

    // `tauri dev` stops the dev server as soon as this process exits, which would leave the elevated copy
    // with nothing to load. In debug builds, hand over and stay alive (hidden) until the elevated copy exits.
    if let (true, Some(elevated)) = (cfg!(debug_assertions), elevated) {
        win::instance::release();
        state.sidecar.stop();
        state.capture.stop();
        state.activity.stop();
        state.ping.stop();
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.hide();
        }
        std::thread::spawn(move || {
            elevated.wait();
            app.exit(0);
        });
        return Ok(());
    }

    app.exit(0);
    Ok(())
}

const TITLE: &str = "FrameCulprit";
/// The window title until 1.1.0. A copy from before shares the single-instance lock, so it can be the one running.
const FORMER_TITLE: &str = "Hitchwise";
/// The session history and game profiles, in the app's local data folder. Named before the app was FrameCulprit.
const DATABASE: &str = "hitchwise.db";

/// Keeps WebView2 from phoning home (no network calls is a hard rule) and lowers its memory use.
/// The first flag repeats Tauri's defaults, which this setting replaces.
const BROWSER_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection \
    --disable-background-networking --disable-component-update --disable-sync --disable-default-apps \
    --no-first-run --js-flags=--lite-mode";

/// Options every FrameCulprit WebView must share: WebView2 refuses a second window in the same profile with
/// different browser arguments.
pub(crate) fn webview_options<'a, R: Runtime, M: Manager<R>>(
    app: &M,
    builder: WebviewWindowBuilder<'a, R, M>,
) -> WebviewWindowBuilder<'a, R, M> {
    let builder = builder.additional_browser_args(BROWSER_ARGS);
    // Files an elevated WebView2 writes can't be opened by a later non-elevated run, so elevated runs get
    // their own profile.
    match app.path().app_local_data_dir() {
        Ok(dir) if win::elevation::is_elevated() => builder.data_directory(dir.join("webview-admin")),
        _ => builder,
    }
}

/// `minimized`: the sign-in launch, which starts on the taskbar without taking focus (and so asleep).
fn create_main_window(app: &tauri::App, minimized: bool) -> tauri::Result<()> {
    let builder = WebviewWindowBuilder::new(app, dashboard::LABEL, WebviewUrl::default())
        .title(TITLE)
        .inner_size(1360.0, 880.0)
        // Narrow enough to sit beside a game on a second screen; the side menu folds to icons below 1100.
        .min_inner_size(880.0, 600.0)
        .center()
        .theme(Some(Theme::Dark))
        // `--bg` in src/styles/tokens.css, so nothing flashes while the page loads (tokens.test.ts checks it).
        .background_color(Color(11, 12, 14, 255))
        .visible(!minimized)
        // The builder's default focuses the window when it's created, even hidden, which would take the keyboard
        // from whatever the user opened first after signing in.
        .focused(!minimized);
    let window = webview_options(app, builder).build()?;
    if minimized {
        if let Ok(hwnd) = window.hwnd() {
            unsafe {
                let _ = windows::Win32::UI::WindowsAndMessaging::ShowWindow(
                    hwnd,
                    windows::Win32::UI::WindowsAndMessaging::SW_SHOWMINNOACTIVE,
                );
            }
        }
        dashboard::sync(&window);
    }
    Ok(())
}

/// Saves a running game's session, undoes its profile and stops what FrameCulprit started. Runs when FrameCulprit
/// quits, and before an update's installer replaces it.
pub(crate) fn shutdown(app: &AppHandle) {
    let Some(state) = app.try_state::<Arc<AppState>>() else { return };
    log::info!("shutting down");
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64() * 1000.0);
    state.sessions.end(state.capture.take_session(), now);
    state.tuning.shutdown(app, &state);
    state.clips.shutdown();
    state.capture.shutdown();
    state.ping.stop();
    win::etw::stop_session(win::netetw::SESSION);
    // Don't leave a sync client closed just because FrameCulprit quit before the game did.
    state.apps.reopen_all();
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    logging::install_panic_hook();
    // The elevated one-off helper for the driver's FPS cap: does that and exits, no window.
    let args: Vec<String> = std::env::args().collect();
    if let Some(code) = limiter::run_helper(&args) {
        std::process::exit(code);
    }
    let relaunched = std::env::args().any(|a| a == win::elevation::RELAUNCHED_ARG);
    let autostart = frameculprit_core::startup::is_autostart(std::env::args());
    let wait = if relaunched { Duration::from_secs(10) } else { Duration::ZERO };
    if !win::instance::acquire(wait) {
        win::instance::focus_existing(TITLE);
        win::instance::focus_existing(FORMER_TITLE);
        return;
    }
    // Before anything opens the settings, the log or the database: take over from the app's former names.
    let renamed = migrate::from_hitchwise(logging::IDENTIFIER);
    let moved = migrate::run(logging::IDENTIFIER, DATABASE);

    tauri::Builder::default()
        .plugin(logging::plugin())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_notification::init())
        .setup(move |app| {
            log::info!("FrameCulprit {} starting (admin: {})", env!("CARGO_PKG_VERSION"), win::elevation::is_elevated());
            create_main_window(app, autostart)?;
            let settings_store::Loaded { mut settings, problem } = settings_store::load(app.handle());
            let mut notices: Vec<String> = problem.into_iter().collect();
            for line in &renamed.lines {
                log::info!("taking over from the name Hitchwise: {line}");
            }
            notices.extend(renamed.notice.clone());
            if let Some(moved) = &moved {
                for line in &moved.lines {
                    log::info!("moving from the former name: {line}");
                }
                notices.extend(moved.notice.clone());
            }
            let admin = win::elevation::is_elevated();
            let tuning_marker = app.path().app_config_dir().ok().map(|d| d.join("tuning-applied"));
            let crashed = tuning::crashed_last_time(tuning_marker.as_ref());
            if crashed {
                log::warn!("FrameCulprit or Windows stopped while tuning was applied; apply-at-start turned off");
                settings.tuning.apply_at_start = false;
                settings.tuning.proven = false;
                let _ = settings_store::save(app.handle(), &settings);
            }
            // Keep the sign-in entry pointing at this copy (it may have been reinstalled elsewhere). Only release
            // builds do this, so running a development build never takes over the installed app's entry.
            if !cfg!(debug_assertions) {
                let _ = win::autostart::set(settings.start_with_windows, false);
            }
            let state = Arc::new(AppState {
                sidecar: Sidecar::start(settings.disable_driver, settings.tuning.enabled),
                capture: FrameCapture::start(),
                activity: ActivitySampler::start(),
                ping: Pinger::start(),
                overlay: Overlay::new(app.handle().clone()),
                hotkey: {
                    let handle = app.handle().clone();
                    let listener = HotkeyListener::start(move || {
                        if let Some(state) = handle.try_state::<Arc<AppState>>() {
                            state.overlay.toggle();
                        }
                    });
                    listener.set(hotkey::parse(&settings.overlay.hotkey).ok());
                    listener
                },
                alerts: Mutex::default(),
                widget: Default::default(),
                // This folder is emptied at every start, so the fallback is a folder of FrameCulprit's own too, never a
                // "replay" folder that happens to be in the temporary directory.
                clips: clips::Clips::new(
                    app.path()
                        .app_local_data_dir()
                        .unwrap_or_else(|_| std::env::temp_dir().join(&app.config().identifier))
                        .join("replay"),
                ),
                clip_save_hotkey: {
                    let handle = app.handle().clone();
                    let listener = HotkeyListener::start(move || {
                        let handle = handle.clone();
                        // Saving waits for the encoder, so not on the hotkey thread.
                        std::thread::spawn(move || {
                            if let Some(state) = handle.try_state::<Arc<AppState>>() {
                                let _ = state.clips.save_replay();
                            }
                        });
                    });
                    listener.set(hotkey::parse(&settings.clips.save_hotkey).ok());
                    listener
                },
                clip_record_hotkey: {
                    let handle = app.handle().clone();
                    let listener = HotkeyListener::start(move || {
                        if let Some(state) = handle.try_state::<Arc<AppState>>() {
                            let game = collector::latest(&state).and_then(|s| s.game);
                            let cfg = state.settings.lock().map(|s| s.clips.clone()).unwrap_or_default();
                            if let Err(e) = state.clips.toggle_record(game.as_ref(), &cfg) {
                                log::info!("record hotkey: {e}");
                            }
                        }
                    });
                    listener.set(hotkey::parse(&settings.clips.record_hotkey).ok());
                    listener
                },
                sessions: {
                    let data = app.path().app_local_data_dir().ok();
                    let store = data.as_ref().and_then(|d| {
                        let opened = std::fs::create_dir_all(d).map_err(|e| e.to_string()).and_then(|_| {
                            Store::open(&d.join(DATABASE)).map_err(|e| e.to_string())
                        });
                        match opened {
                            Ok(store) => Some(store),
                            Err(e) => {
                                log::error!("history: the database couldn't be opened: {e}");
                                notices.push(format!(
                                    "Session history and game profiles aren't available: the database couldn't be opened ({e})."
                                ));
                                None
                            }
                        }
                    });
                    GameSessions::new(store, app.path().app_config_dir().ok().map(|d| d.join("revert-after-game.json")))
                },
                tuning: tuning::Tuning::new(tuning_marker, crashed, admin),
                updater: Updater::new(),
                apps: AppControl::new(app.path().app_config_dir().ok().map(|d| d.join("reopen-after-game.json"))),
                settings: Mutex::new(settings),
                latest: Mutex::new(None),
                notices: Mutex::new(notices),
            });
            app.manage(state.clone());
            collector::spawn(app.handle().clone(), state);
            tuning::Tuning::spawn(app.handle().clone());
            // Windows ending the session skips Tauri's exit event: put tuning back and remove its marker then.
            let handle = app.handle().clone();
            win::session_end::watch(move || {
                if let Some(state) = handle.try_state::<Arc<AppState>>() {
                    state.tuning.shutdown(&handle, &state);
                }
            });
            updater::spawn(app.handle().clone());
            // Development builds can test the crash file: FRAMECULPRIT_CRASH_TEST=1 panics on a worker thread.
            if cfg!(debug_assertions) && std::env::var_os("FRAMECULPRIT_CRASH_TEST").is_some() {
                std::thread::spawn(|| panic!("crash test requested with FRAMECULPRIT_CRASH_TEST"));
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() != dashboard::LABEL {
                return;
            }
            match event {
                // Closing the dashboard quits FrameCulprit, even while the overlay window is open.
                tauri::WindowEvent::Destroyed => window.app_handle().exit(0),
                // Minimising and restoring both resize the window.
                tauri::WindowEvent::Resized(_) | tauri::WindowEvent::Focused(_) => {
                    if let Some(w) = window.app_handle().get_webview_window(dashboard::LABEL) {
                        dashboard::sync(&w);
                    }
                }
                _ => {}
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_snapshot,
            get_settings,
            set_settings,
            take_notices,
            log_ui_error,
            relaunch_as_admin,
            allow_frame_capture,
            close_apps,
            reopen_closed_apps,
            overlay_resize,
            list_sessions,
            session_report,
            delete_session,
            get_profiles,
            save_profile,
            list_power_plans,
            running_apps,
            run_setup_check,
            open_settings_page,
            check_for_updates,
            install_update,
            diagnostics,
            open_link,
            available_links,
            open_logs_folder,
            compare_reports,
            reveal_report_file,
            save_share_card,
            driver_cap_status,
            set_driver_cap,
            save_replay,
            toggle_recording,
            dismiss_clip,
            reveal_clips,
            pick_clips_folder,
            tuning_apply,
            tuning_keep,
            tuning_revert,
            tuning_reset,
            tuning_options,
            tuning_delete_set,
            tuning_dismiss_notice
        ])
        .build(tauri::generate_context!())
        .expect("error while building FrameCulprit")
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                shutdown(app);
            }
        });
}
