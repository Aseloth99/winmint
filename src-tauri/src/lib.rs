//! WinMint: the window, the tray, the notices and the update around the core (wm-core). The UI (Svelte, `src/`) talks to
//! the app through the commands in commands.rs (contract: `src/lib/api.ts`). What needs administrator rights is done by
//! a second WinMint (`--isci`, wire.rs in the core); the window itself never has them.
mod appstate;
mod cli;
mod commands;
mod config;
mod jobs;
#[cfg(test)]
mod kit_tests;
mod pc;
mod shell;
mod system;
mod tray;

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, Manager};

pub use appstate::AppState;

pub const NAME: &str = "WinMint";
/// tauri.conf.json's identifier (the single instance, the web view's data folder, the autostart value's name).
pub const IDENTIFIER: &str = "com.winmint.app";

// The parts all the apps share: crates/app-kit, and what needs Tauri in crates/app-shell. The names are used as if they
// were this crate's own.
pub(crate) use app_kit::log::tagged as log_tagged;
pub(crate) use app_kit::{autostart, cli_io, dialogs, lang, remote_notice, tektik, tf, updater};
use app_shell::{start, toast, update, window};
pub(crate) use app_shell::window::{
    hide as hide_window, open_settings, open_update, set_webview_visible, show as show_window, toggle as toggle_window,
    visible as window_visible,
};

app_kit::app! {
    name: "WinMint",
    version: env!("CARGO_PKG_VERSION"),
    identifier: IDENTIFIER,
    shortcut_id: "WinMint.App",
    env: "WINMINT",
    events: "wm",
    language: || app_kit::lang::setting_in(&config::config_dir().join("config.json"), &["language"]),
}

/// The window's state (`AppView` in api.ts), whenever it changed.
pub const STATE_EVENT: &str = "wm://state";
/// Everything about updates (`UpdateStatus`), whenever it changed.
pub const UPDATE_EVENT: &str = "wm://update";
/// The job (`JobView` or null), whenever it changed.
pub const JOB_EVENT: &str = "wm://job";
/// The tray's "Yedek Al": the window shows this page (payload: its name).
pub const OPEN_PAGE_EVENT: &str = "wm://open-page";
/// A message for the window's own toast (payload: `toast::Toast`).
pub const NOTIFY_EVENT: &str = "wm://notify";

// ------------------------------------------------------------------ windows

/// One setting from outside the window (the tray's theme list).
pub fn set_setting(app: &AppHandle, key: &str, value: &Value) {
    if let Some(s) = app.try_state::<Arc<AppState>>() {
        let _ = s.set(key, value);
        app_shell::tray::update(app);
    }
}

/// A message for the user: in the window's own toast while the window is open, else the desktop notice (only with
/// "Bildirimler" on, unless `force`). The same message twice in a row shows once.
pub fn notify(app: &AppHandle, kind: &'static str, key: &str, arg: &str, action: &'static str, force: bool) {
    notify_path(app, kind, key, arg, action, "", force);
}

pub(crate) fn notify_path(app: &AppHandle, kind: &'static str, key: &str, arg: &str, action: &'static str, path: &str, force: bool) {
    let Some(state) = app.try_state::<Arc<AppState>>() else { return };
    let Some(mut t) = state.toasts.make(kind, key, arg, action, Instant::now()) else { return };
    t.path = path.into();
    if window_visible(app) {
        let _ = app.emit_to("main", NOTIFY_EVENT, &t);
    } else if force || state.flag("show_notifications") {
        state.toasts.set(Some(t));
        notice_follows(app, &state);
    }
}

/// What the notice window shows now.
pub fn notice_view(app: &AppHandle, state: &AppState) -> Value {
    let visible = window_visible(app);
    let look = state.menu_state(visible);
    json!({"toast": if visible { None } else { state.toasts.current() }, "theme": look.theme, "style": look.style, "lang": look.lang, "accent": look.accent})
}

/// Shows, updates or closes the notice window after a message was set or the main window was shown.
pub fn notice_follows(app: &AppHandle, state: &AppState) {
    let view = notice_view(app, state);
    if view["toast"].is_null() { toast::hide(app) } else { toast::show(app, &view) }
}

/// The window, on one of its pages.
pub fn open_page(app: &AppHandle, page: &str) {
    show_window(app);
    let _ = app.emit_to("main", OPEN_PAGE_EVENT, page);
}

/// "Çıkış". While a job runs the window asks first.
pub fn quit(app: &AppHandle) {
    if app.try_state::<Arc<AppState>>().is_some_and(|s| s.busy()) {
        show_window(app);
        let _ = app.emit_to("main", NOTIFY_EVENT, json!({"seq": 0, "kind": "warn", "key": "quit_busy", "arg": "", "action": "", "path": "", "ms": 0}));
        return;
    }
    quit_now(app);
}

/// Ends the app; a job that runs is stopped and taken back.
pub fn quit_now(app: &AppHandle) {
    let Some(s) = app.try_state::<Arc<AppState>>() else {
        app.exit(0);
        return;
    };
    if s.quitting.swap(true, Ordering::Relaxed) {
        return;
    }
    let (state, h) = (s.inner().clone(), app.clone());
    if let Some(w) = app.get_webview_window(app_shell::window::MAIN).filter(|_| state.jobs.busy()) {
        let _ = w.hide();
    }
    std::thread::spawn(move || {
        // if something does not end (a stuck web view), the process still does
        let patience = Duration::from_secs(8) + if state.jobs.busy() { jobs::OWN_END } else { Duration::ZERO };
        std::thread::spawn(move || {
            std::thread::sleep(patience);
            std::process::exit(0);
        });
        state.jobs.end();
        h.exit(0);
    });
}

// ------------------------------------------------------------------ background loops

/// Ten times a second: sends the state and the job to the window whenever they changed, and keeps the tray and the
/// taskbar button current.
fn emitter(app: AppHandle, state: Arc<AppState>) {
    let mut last = (u64::MAX, u64::MAX);
    let mut last_update: Option<Value> = None;
    let (mut last_offer, mut last_run) = (None, None);
    let mut last_visible = false;
    let mut last_job = u64::MAX;
    while !state.quitting.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(100));
        app_shell::tray::tick(&app);
        let v = (state.rev.load(Ordering::Relaxed), state.kick.load(Ordering::Relaxed));
        let visible = window_visible(&app);
        let shown = visible != last_visible || v.1 != last.1;
        if visible != last_visible {
            if visible {
                state.toasts.clear();
            }
            notice_follows(&app, &state);
        }
        if v != last || shown {
            app_shell::tray::update(&app);
            if visible {
                let _ = app.emit_to("main", STATE_EVENT, state.view(autostart::is_enabled()));
            }
            if shown {
                last_update = None; // a window show sends the update status again too
            }
            (last, last_visible) = (v, visible);
        }
        let job = state.jobs.rev.load(Ordering::Relaxed);
        if visible && (shown || job != last_job) {
            last_job = job;
            let _ = app.emit_to("main", JOB_EVENT, state.jobs.view());
        }
        let run = state.jobs.percent();
        if run != last_run {
            last_run = run;
            app_shell::tray::update(&app);
            taskbar(&app, run);
        }
        let offer = state.update.offer().map(|o| o.version);
        if offer != last_offer {
            app_shell::tray::update(&app);
            last_offer = offer;
        }
        let up = serde_json::to_value(update::status(&*state, visible)).ok();
        if up != last_update {
            if let Some(u) = &up {
                let _ = app.emit(UPDATE_EVENT, u);
            }
            last_update = up;
        }
    }
}

/// The bar on the taskbar button.
fn taskbar(app: &AppHandle, percent: Option<u32>) {
    use tauri::window::{ProgressBarState, ProgressBarStatus};
    if let Some(w) = app.get_webview_window("main") {
        let status = if percent.is_some() { ProgressBarStatus::Normal } else { ProgressBarStatus::None };
        let _ = w.set_progress_bar(ProgressBarState { status: Some(status), progress: Some(u64::from(percent.unwrap_or(0))) });
    }
}

/// Every second: a settings file changed outside the app is taken, and a helper nobody needs any more goes.
fn watcher(state: Arc<AppState>) {
    while !state.quitting.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_secs(1));
        state.reload_external();
        state.jobs.rest();
    }
}

pub fn run() {
    if let Some(code) = jobs::helper() {
        std::process::exit(code);
    }
    if let Some(code) = cli::from_env() {
        std::process::exit(code);
    }
    // Unattended install: an exe named "...Katılımsız..." installs itself for this user and starts the installed copy;
    // `--kaldir` removes the installed copy (tektik.rs). Before the update probation and the single instance.
    if let Some(code) = tektik::handle() {
        std::process::exit(code);
    }
    start::begin();
    start::wait_for_previous_instance();
    let args: Vec<String> = std::env::args().collect();
    let minimized = args.iter().any(|a| a == "--minimized");
    // At sign-in (the Run value) the desktop is busy for a moment (not after an update).
    if minimized && updater::updated_from(&args).is_none() {
        std::thread::sleep(Duration::from_secs(2));
    }
    if !cfg!(debug_assertions) && updater::startup_guard(&appstate::identifier()) {
        return;
    }
    start::set_app_id();
    let mut context = tauri::generate_context!();
    let dir = config::config_dir();
    // A copy with a folder of its own is another app: the single instance must not hand it to the installed one.
    context.config_mut().identifier = appstate::identifier();
    let _ = std::fs::create_dir_all(&dir);
    app_kit::log::panics_go_to(&dir);

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            // a second start from the Run value stays quiet; any other start shows the window
            if !args.iter().any(|a| a == "--minimized") {
                show_window(app);
            }
        }))
        .invoke_handler(tauri::generate_handler![
            commands::get_state,
            commands::set_settings,
            commands::reset_settings,
            commands::set_autostart,
            commands::pc,
            commands::disks,
            commands::sticks,
            commands::disk_health,
            commands::backups,
            commands::look_into_backup,
            commands::guess,
            commands::look_into_iso,
            commands::time_zones,
            commands::start,
            commands::job,
            commands::job_lines,
            commands::stop_job,
            commands::close_job,
            commands::pick_folder,
            commands::pick_file,
            commands::forget_place,
            commands::open_folder,
            commands::show_file,
            commands::read_log,
            commands::on_battery,
            commands::open_tool,
            commands::open_data_folder,
            commands::open_link,
            commands::quit_anyway,
            commands::notice_state,
            commands::notice_size,
            commands::notice_hide,
            commands::notice_action,
            window::window_minimize,
            window::window_toggle_maximize,
            window::window_hide,
            window::window_start_drag,
            window::quit_app,
            update::get_update,
            update::check_update_now,
            update::start_update,
            update::install_update_now,
            update::cancel_update,
            update::decline_update,
            app_shell::tray::tray_menu_state,
            app_shell::tray::tray_menu_action,
            app_shell::tray::tray_menu_size,
            app_shell::tray::tray_menu_hide
        ])
        .setup(move |app| {
            let update = update::Updates::restore(&dir, &dir);
            let updated = !update.updated_from.is_empty();
            let state = Arc::new(AppState::load(update));
            app_shell::manage(app.handle(), &state);
            // the windows are created only now (`"create": false`): their first commands find the state managed
            for cfg in app.config().app.windows.clone() {
                match cfg.label.as_str() {
                    // the tray's menu (hidden until a right click); without it the tray falls back to the native menu
                    app_shell::tray::MENU_LABEL => app_shell::tray::make_menu_from(app.handle(), &cfg),
                    // the desktop notice is made only when there is something to say
                    toast::TOAST_LABEL => {}
                    _ => {
                        window::make(app.handle(), &cfg)?;
                    }
                }
            }
            if let Some(w) = app.get_webview_window("main") {
                window::stays_in_tray(&w);
            }
            app_shell::tray::create(app.handle())?;

            // "Açılışta Başlat" stays off until the user turns it on.
            // A Run value that points at another exe (moved, or installed by Katılımsız) follows this one (a development
            // build never touches it).
            if !cfg!(debug_assertions) {
                autostart::repair();
            }

            // Hidden only with `--minimized`; a first run or `--show-window` always shows the window.
            if state.first_run || !minimized || args.iter().any(|a| a == "--show-window") {
                show_window(app.handle());
            } else if let Some(w) = app.get_webview_window("main") {
                set_webview_visible(&w, false);
            }
            if updated {
                let h = app.handle().clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(2500));
                    notify(&h, "success", "updated_to", env!("CARGO_PKG_VERSION"), "", false);
                });
            }
            // an earlier job was cut off (a power cut): the page offers to clean up (`Pc.left`)
            let (h, st) = (app.handle().clone(), state.clone());
            std::thread::Builder::new().name("WinMint-emitter".into()).spawn(move || emitter(h, st))?;
            let st = state.clone();
            std::thread::Builder::new().name("WinMint-settings".into()).spawn(move || watcher(st))?;

            std::thread::spawn(updater::remove_stale_download);
            start::confirm_after_a_minute();
            update::spawn_loop(app.handle());
            Ok(())
        })
        .build(context)
        .expect("WinMint could not start");
    app.run(|h, e| match e {
        tauri::RunEvent::ExitRequested { api, code, .. } => {
            // closing the last window must not end the app (it lives in the tray); `exit(0)` from quit() does
            if code.is_none() {
                api.prevent_exit();
            } else if let Some(s) = h.try_state::<Arc<AppState>>() {
                s.quitting.store(true, Ordering::Relaxed);
            }
        }
        tauri::RunEvent::Exit => {
            start::confirm_on_exit();
        }
        _ => {}
    });
}

