//! What the window asks for (contract: `src/lib/api.ts`). Errors are keys of the UI's dictionary, or a ready sentence
//! where the core says it better.
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{Map, Value};
use tauri::{AppHandle, State, WebviewWindow};
use wm_core::wire::Request;
use wm_core::{backup, machine, points};

use crate::appstate::AppState;
use crate::jobs::{self, LOGS, View};
use crate::lang::t;
use crate::{autostart, dialogs, pc as this_pc, system};

type S<'a> = State<'a, Arc<AppState>>;
type Answer<T = ()> = Result<T, String>;

/// Runs something slow away from the threads that answer the window.
async fn away<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Answer<T> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|_| "unexpected".into())
}

fn owner(window: &WebviewWindow) -> isize {
    window.hwnd().map(|h| h.0 as isize).unwrap_or(0)
}

// ------------------------------------------------------------------ state and settings

#[tauri::command(async)]
pub fn get_state(state: S) -> Value {
    state.view(autostart::is_enabled())
}

#[tauri::command(async)]
pub fn set_settings(app: AppHandle, state: S, values: Map<String, Value>) -> Answer {
    state.set_all(&values)?;
    app_shell::tray::update(&app);
    Ok(())
}

#[tauri::command(async)]
pub fn reset_settings(app: AppHandle, state: S) -> Answer {
    state.reset()?;
    app_shell::tray::update(&app);
    Ok(())
}

#[tauri::command(async)]
pub fn set_autostart(state: S, enabled: bool) -> Answer<bool> {
    let on = autostart::set_enabled(enabled, true)?;
    state.set_raw("start_with_windows", on.into());
    state.bump();
    Ok(on)
}

// ------------------------------------------------------------------ this computer

#[tauri::command]
pub async fn pc() -> Answer<Value> {
    away(this_pc::pc).await
}

/// The disks to choose from: for a backup (`file` = the image, `index` = its point), or for a USB drive (`file` = the ISO).
#[tauri::command]
pub async fn disks(usb: bool, file: Option<PathBuf>, index: u32) -> Answer<Vec<Value>> {
    away(move || this_pc::disks_for(usb, file.as_deref(), index)).await
}

/// The Ventoy drives that are plugged in; with `iso`, whether it fits onto them.
#[tauri::command]
pub async fn sticks(iso: Option<PathBuf>) -> Answer<Vec<Value>> {
    away(move || this_pc::sticks(iso.as_deref())).await
}

/// How the disks are, by what they say of themselves.
#[tauri::command]
pub async fn disk_health() -> Answer<Vec<wm_core::health::Health>> {
    away(wm_core::health::all).await
}

#[tauri::command]
pub async fn backups(state: S<'_>) -> Answer<Vec<points::Found>> {
    let places = state.places();
    away(move || jobs::backups(&places)).await
}

/// One file that was opened by hand: any Windows image will do, a setup disc's too.
#[tauri::command]
pub async fn look_into_backup(path: PathBuf) -> Answer<points::Found> {
    away(move || {
        let points = points::of(&path).map_err(|e| e.say())?;
        Ok(points::Found { size: path.metadata().map(|m| m.len()).unwrap_or(0), path, points, disc: false })
    })
    .await?
}

/// About how big a backup of this Windows gets, from and to.
#[tauri::command(async)]
pub fn guess(source: String, small: bool, files_out: bool) -> (u64, u64) {
    backup::guess(machine::to_read(&source), small, files_out)
}

#[tauri::command]
pub async fn look_into_iso(path: PathBuf) -> Answer<Value> {
    away(move || this_pc::look_into_iso(&path)).await?
}

/// (its id, its name, minutes east of Greenwich)
#[tauri::command(async)]
pub fn time_zones() -> Vec<(String, String, i32)> {
    machine::time_zones()
}

// ------------------------------------------------------------------ the job

#[tauri::command]
pub async fn start(app: AppHandle, window: WebviewWindow, state: S<'_>, request: Request) -> Answer {
    let (s, w) = (state.inner().clone(), owner(&window));
    away(move || jobs::start(&app, &s, Some(w), request)).await?
}

#[tauri::command(async)]
pub fn job(state: S) -> Option<View> {
    state.jobs.view()
}

#[tauri::command(async)]
pub fn job_lines(state: S, since: usize) -> (usize, Vec<String>) {
    state.jobs.lines(since)
}

#[tauri::command(async)]
pub fn stop_job(state: S) {
    state.jobs.stop();
}

#[tauri::command(async)]
pub fn close_job(state: S) {
    state.jobs.close();
}

// ------------------------------------------------------------------ files and folders

/// The Open dialog for a folder: "backup", "iso", "drivers", "scan", "save".
#[tauri::command]
pub async fn pick_folder(window: WebviewWindow, state: S<'_>, purpose: String) -> Answer<Option<String>> {
    let (w, s) = (owner(&window), state.inner().clone());
    let title = match purpose.as_str() {
        "drivers" => t("Sürücülerin Olduğu Klasörü Seçin", "Choose the Folder with the Drivers"),
        "scan" => t("Taranacak Klasörü Seçin", "Choose the Folder to Scan"),
        "backups" => t("Yedeklerin Olduğu Klasörü Seçin", "Choose the Folder with the Backups"),
        _ => t("Kaydedilecek Klasörü Seçin", "Choose Where to Save"),
    };
    let picked = away(move || dialogs::open(title, &[], w, true)).await?;
    if let Some(p) = picked.as_ref().filter(|_| purpose == "backups") {
        s.add_place(p);
    }
    Ok(picked.map(|p| p.display().to_string()))
}

/// The Open dialog for a file: "iso" or "wim".
#[tauri::command]
pub async fn pick_file(window: WebviewWindow, kind: String) -> Answer<Option<String>> {
    let w = owner(&window);
    away(move || {
        let (title, name, ends) = if kind == "wim" { (t("Yedek Dosyasını Seçin", "Choose the Backup File"), t("WinMint Yedeği", "WinMint Backup"), "*.wim") } else { (t("ISO Dosyasını Seçin", "Choose the ISO File"), t("ISO Dosyası", "ISO File"), "*.iso") };
        dialogs::open(title, &[(name, ends)], w, false).map(|p| p.display().to_string())
    })
    .await
}

/// A folder is no longer looked into for backups. The backups stay.
#[tauri::command(async)]
pub fn forget_place(state: S, path: PathBuf) {
    state.forget_place(&path);
}

#[tauri::command(async)]
pub fn open_folder(path: String) {
    let p = PathBuf::from(path);
    if p.is_absolute() && p.is_dir() {
        std::thread::spawn(move || system::open(&p));
    }
}

/// A file or folder, selected in Explorer.
#[tauri::command(async)]
pub fn show_file(path: String) -> Answer {
    let p = PathBuf::from(path);
    if !p.is_absolute() || !p.exists() {
        return Err("file_gone".into());
    }
    if p.is_dir() { system::open(&p).map_err(|_| "open_failed".into()) } else { Ok(system::select(&p)) }
}

/// Asked every few seconds by the page of a long job.
#[tauri::command(async)]
pub fn on_battery() -> bool {
    wm_core::care::on_battery()
}

/// The details of an earlier job, for the window to show (they opened in Notepad once).
#[tauri::command(async)]
pub fn read_log(state: S, name: String) -> Result<String, String> {
    log_text(&state.dir.join(LOGS), &name).ok_or_else(|| "file_gone".into())
}

/// The last half megabyte at most, from the start of a line.
fn log_text(dir: &Path, name: &str) -> Option<String> {
    const MOST: usize = 512 * 1024;
    if name.is_empty() || name.contains(['\\', '/', ':']) {
        return None;
    }
    let all = std::fs::read(dir.join(name)).ok()?;
    let from = all.len().saturating_sub(MOST);
    let from = if from == 0 { 0 } else { from + all[from..].iter().position(|b| *b == b'\n').map_or(0, |i| i + 1) };
    Some(String::from_utf8_lossy(&all[from..]).trim_start_matches('\u{feff}').trim_end().to_string())
}

#[tauri::command(async)]
pub fn open_tool(id: String) -> Answer {
    let what = this_pc::tool(&id).ok_or("invalid_value")?;
    system::open(&what).map_err(|_| "open_failed".into())
}

#[tauri::command(async)]
pub fn open_data_folder(state: S) {
    let _ = system::open(&state.dir);
}

#[tauri::command(async)]
pub fn open_link(url: String) -> bool {
    crate::updater::validate_url(&url) && system::open(Path::new(&url)).is_ok()
}

/// The user was asked and wants to quit although a job runs.
#[tauri::command]
pub fn quit_anyway(app: AppHandle) {
    crate::quit_now(&app);
}

// ------------------------------------------------------------------ the desktop notice (app_shell::toast)

#[tauri::command]
pub fn notice_state(app: AppHandle, state: S) -> Value {
    crate::notice_view(&app, &state)
}

#[tauri::command]
pub fn notice_size(app: AppHandle, window: WebviewWindow, height: u32) {
    if window.label() == app_shell::toast::TOAST_LABEL {
        app_shell::toast::set_height(&app, height);
    }
}

#[tauri::command]
pub fn notice_hide(app: AppHandle, state: S, window: WebviewWindow) {
    if window.label() == app_shell::toast::TOAST_LABEL {
        state.toasts.clear();
        crate::notice_follows(&app, &state);
    }
}

/// The notice's button: "update" opens the update, "folder" what was made, "show" the window.
#[tauri::command]
pub fn notice_action(app: AppHandle, state: S, window: WebviewWindow, action: String) {
    if window.label() != app_shell::toast::TOAST_LABEL {
        return;
    }
    let path = state.toasts.current().map(|t| t.path).unwrap_or_default();
    state.toasts.clear();
    crate::notice_follows(&app, &state);
    match action.as_str() {
        "update" => crate::open_update(&app),
        "folder" => open_folder(path),
        _ => crate::show_window(&app),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_details_of_a_job_are_read_from_its_own_folder_only() {
        let dir = std::env::temp_dir().join(format!("wm_log_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.txt"), "\u{feff}ilk ğüş\r\nson\r\n").unwrap();
        assert_eq!(log_text(&dir, "a.txt").unwrap(), "ilk ğüş\r\nson");
        std::fs::write(dir.join("b.txt"), "satır\r\n".repeat(200_000) + "son").unwrap();
        let long = log_text(&dir, "b.txt").unwrap();
        assert!(long.len() <= 512 * 1024 && long.starts_with("satır\r\n") && long.ends_with("son"));
        for name in ["", "yok.txt", r"..\a.txt", "../a.txt", r"C:\Windows\win.ini", "a.txt:x"] {
            assert!(log_text(&dir, name).is_none(), "{name}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
