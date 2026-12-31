mod activity;
mod appctl;
mod clips;
mod collector;
mod commands;
mod dashboard;
mod diag;
mod dlss;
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
use frameculprit_core::model::Snapshot;
use frameculprit_core::settings::Settings;
use frameculprit_core::store::Store;
use tauri::window::Color;
use tauri::{AppHandle, Manager, Runtime, Theme, WebviewUrl, WebviewWindowBuilder};

use activity::ActivitySampler;
use appctl::AppControl;
use gamesession::GameSessions;
use overlay::Overlay;
use ping::Pinger;
use presentmon::FrameCapture;
use sidecar::Sidecar;
use updater::Updater;
use win::hotkey::HotkeyListener;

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
    /// FPS without DLSS, with it, and with Frame Generation.
    pub dlss: dlss::DlssComparison,
    /// Fan curves and graphics card tuning.
    pub tuning: tuning::Tuning,
    pub updater: Updater,
    pub latest: Mutex<Option<Snapshot>>,
    /// Things that went wrong before the window could show them (settings that couldn't be read, history that
    /// couldn't be opened). The dashboard collects them once it has loaded.
    pub notices: Mutex<Vec<String>>,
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
    let now =
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64() * 1000.0);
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
                dlss: Default::default(),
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
            commands::app::get_snapshot,
            commands::app::get_settings,
            commands::app::set_settings,
            commands::app::take_notices,
            commands::app::log_ui_error,
            commands::app::allow_frame_capture,
            commands::app::relaunch_as_admin,
            commands::app::overlay_resize,
            commands::app::check_for_updates,
            commands::app::install_update,
            commands::app::diagnostics,
            commands::app::open_link,
            commands::app::available_links,
            commands::app::open_logs_folder,
            commands::apps::close_apps,
            commands::apps::reopen_closed_apps,
            commands::apps::running_apps,
            commands::history::list_sessions,
            commands::history::session_report,
            commands::history::session_timeline,
            commands::history::game_insights,
            commands::history::delete_session,
            commands::history::compare_reports,
            commands::history::reveal_report_file,
            commands::history::save_share_card,
            commands::history::get_profiles,
            commands::history::save_profile,
            commands::history::list_power_plans,
            commands::recording::save_replay,
            commands::recording::toggle_recording,
            commands::recording::dismiss_clip,
            commands::recording::pick_clips_folder,
            commands::recording::reveal_clips,
            commands::recording::list_recordings,
            commands::recording::open_recording,
            commands::recording::reveal_recording,
            commands::recording::delete_recording,
            commands::dlss::dlss_measure,
            commands::dlss::dlss_cancel,
            commands::dlss::dlss_clear,
            commands::tuning::tuning_apply,
            commands::tuning::tuning_keep,
            commands::tuning::tuning_revert,
            commands::tuning::tuning_reset,
            commands::tuning::tuning_options,
            commands::tuning::tuning_delete_set,
            commands::tuning::tuning_dismiss_notice,
            commands::tuning::driver_cap_status,
            commands::tuning::set_driver_cap,
            commands::check::run_setup_check,
            commands::check::open_settings_page
        ])
        .build(tauri::generate_context!())
        .expect("error while building FrameCulprit")
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                shutdown(app);
            }
        });
}
