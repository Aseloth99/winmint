//! What the running app keeps: the settings (`config.json`), the job and the update. Every change the window must see
//! bumps `rev`; the emitter (lib.rs) sends the new state. The job has a clock of its own (`Jobs::rev`).
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::SystemTime;

use app_shell::update::Updates;
use serde_json::{Map, Value, json};

use crate::config::{self, Config};
use crate::jobs::{Jobs, TOOL};
use crate::tray;

pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The app's identifier (single instance, WebView data): every test copy (`WINMINT_HOME`) has its own.
pub fn identifier() -> String {
    if !config::is_isolated() {
        return crate::IDENTIFIER.into();
    }
    let home = config::config_dir().display().to_string().to_lowercase();
    let sum = ring::digest::digest(&ring::digest::SHA256, home.as_bytes());
    let id: String = sum.as_ref()[..4].iter().map(|b| format!("{b:02x}")).collect();
    format!("{}.test-{id}", crate::IDENTIFIER)
}

pub struct AppState {
    config: Mutex<Config>,
    /// The settings file as we last read or wrote it.
    config_seen: Mutex<Option<SystemTime>>,
    pub jobs: Jobs,
    pub first_run: bool,
    pub rev: AtomicU64,
    /// Bumped by window shows, so the state goes out right away.
    pub kick: AtomicU64,
    pub quitting: AtomicBool,
    pub update: Updates,
    /// `%APPDATA%\WinMint`: the settings, the logs, the update check's time stamp.
    pub dir: PathBuf,
    pub toasts: app_shell::toast::Toasts,
}

/// The settings the window may change, by their names in config.json.
pub const KEYS: &[&str] = &["language", "theme", "accent", "design", "show_notifications", "auto_update_check", "auto_update_install", "dismissed_notice", "welcomed", "backup", "clean"];

/// Kept by "Varsayılanlara Dön": they say what happened, not what is liked.
const KEPT: &[&str] = &["dismissed_notice", "welcomed"];

/// The family's ten colours, in their order.
pub const ACCENTS: [&str; 10] = ["cyan", "blue", "teal", "indigo", "violet", "rose", "orange", "red", "green", "yellow"];

/// Checks a value for a setting; `Err` is a key of the UI's dictionary.
pub fn checked(key: &str, v: &Value) -> Result<Value, &'static str> {
    const BAD: &str = "invalid_value";
    let text = || v.as_str().map(str::trim).ok_or(BAD);
    let one_of = |list: &[&str]| text().and_then(|t| list.contains(&t).then(|| t.into()).ok_or(BAD));
    match key {
        "language" => one_of(&["auto", "tr", "en"]),
        "theme" => one_of(&["system", "dark", "light"]),
        "design" => one_of(&["neumorphic", "glass"]),
        "accent" => one_of(&ACCENTS),
        "dismissed_notice" => text().map(Value::from),
        // what was chosen on a page: the page checks it when it reads it, the job when it is asked for
        "backup" | "clean" => (v.is_object() && v.to_string().len() < 20_000).then(|| v.clone()).ok_or(BAD),
        _ if KEYS.contains(&key) => v.as_bool().map(Value::from).ok_or(BAD),
        _ => Err(BAD),
    }
}

fn modified(path: &Path) -> Option<SystemTime> {
    path.metadata().and_then(|m| m.modified()).ok()
}

fn say_in(language: &str) {
    let turkish = crate::lang::ui_turkish(language);
    crate::lang::set_turkish(turkish);
    wm_core::lang::set_english(!turkish);
}

impl AppState {
    pub fn load(update: Updates) -> AppState {
        let file = config::config_dir().join("config.json");
        let first_run = !file.exists();
        let config = Config::open();
        say_in(&config.text("language"));
        AppState {
            config_seen: Mutex::new(modified(&file)),
            config: Mutex::new(config),
            jobs: Jobs::default(),
            first_run,
            rev: AtomicU64::new(1),
            kick: AtomicU64::new(0),
            quitting: AtomicBool::new(false),
            update,
            dir: config::config_dir(),
            toasts: app_shell::toast::Toasts::new(),
        }
    }

    pub fn bump(&self) {
        self.rev.fetch_add(1, Ordering::Relaxed);
    }

    pub fn with_config<R>(&self, f: impl FnOnce(&Config) -> R) -> R {
        f(&lock(&self.config))
    }

    pub fn flag(&self, key: &str) -> bool {
        self.with_config(|c| c.flag(key))
    }

    /// Something is being worked on: updates and "Çıkış" wait or ask.
    pub fn busy(&self) -> bool {
        self.jobs.busy()
    }

    // ---------------------------------------------------------------- settings

    fn write(&self, changes: impl IntoIterator<Item = (String, Value)>) -> Result<(), String> {
        self.reload_external();
        {
            let mut c = lock(&self.config);
            let done = c.set(changes);
            *lock(&self.config_seen) = modified(c.path());
            if let Err(e) = done {
                crate::log_tagged(&self.dir, "settings", &format!("save failed: {e}"));
                return Err("save_failed".into());
            }
        }
        self.config_changed();
        Ok(())
    }

    /// One setting from the window or the tray; everything that uses it follows at once.
    pub fn set(&self, key: &str, value: &Value) -> Result<(), String> {
        self.set_all(&Map::from_iter([(key.to_string(), value.clone())]))
    }

    pub fn set_all(&self, changes: &Map<String, Value>) -> Result<(), String> {
        let m: Map<String, Value> = changes.iter().map(|(k, v)| checked(k, v).map(|v| (k.clone(), v))).collect::<Result<_, _>>()?;
        self.write(m)
    }

    /// Back to the defaults; where the backups lie and what was done so far stay.
    pub fn reset(&self) -> Result<(), String> {
        let d = config::defaults();
        self.write(KEYS.iter().filter(|k| !KEPT.contains(k)).filter_map(|k| Some((k.to_string(), d.get(*k)?.clone()))))
    }

    /// Without the checks of `set`: values the app itself keeps.
    pub fn set_raw(&self, key: &str, value: Value) {
        let mut c = lock(&self.config);
        let _ = c.set([(key.to_string(), value)]);
        *lock(&self.config_seen) = modified(c.path());
    }

    fn config_changed(&self) {
        say_in(&self.with_config(|c| c.text("language")));
        self.bump();
    }

    /// The file changed outside the app (an editor): used if it is readable, left alone if not.
    pub fn reload_external(&self) {
        {
            let mut c = lock(&self.config);
            let now = modified(c.path());
            let mut seen = lock(&self.config_seen);
            if now.is_none() || *seen == now {
                return;
            }
            let new = c.reload();
            *seen = now;
            if !new {
                return; // nothing new, or half written: looked at again when it changes again
            }
        }
        self.config_changed();
    }

    // ---------------------------------------------------------------- where the backups lie

    pub fn places(&self) -> Vec<PathBuf> {
        self.with_config(|c| c.get("places").as_array().into_iter().flatten().filter_map(|p| p.as_str()).map(PathBuf::from).filter(|p| p.is_absolute()).collect())
    }

    fn set_places(&self, all: &[PathBuf]) {
        self.set_raw("places", all.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().into());
        self.bump();
    }

    pub fn add_place(&self, folder: &Path) {
        let mut all = self.places();
        all.retain(|p| p != folder);
        all.insert(0, folder.into());
        all.truncate(12);
        self.set_places(&all);
    }

    pub fn forget_place(&self, folder: &Path) {
        let mut all = self.places();
        all.retain(|p| p != folder);
        self.set_places(&all);
    }

    pub fn menu_state(&self, window_visible: bool) -> tray::MenuState {
        let offer = self.update.offer().map(|o| o.version);
        self.with_config(|c| tray::menu_state(c, self.jobs.percent(), window_visible, offer))
    }

    // ---------------------------------------------------------------- the window's view

    /// Everything the window shows but the job (`AppView` in src/lib/api.ts).
    pub fn view(&self, autostart: bool) -> Value {
        let lang = if crate::lang::turkish() { "tr" } else { "en" };
        let d = config::defaults();
        let (settings, dismissed) = self.with_config(|c| {
            let settings: Map<String, Value> = KEYS.iter().map(|k| (k.to_string(), checked(k, c.get(k)).unwrap_or_else(|_| d.get(*k).cloned().unwrap_or(Value::Null)))).collect();
            (settings, c.text("dismissed_notice"))
        });
        let notice = crate::updater::last_notice()
            .and_then(|n| crate::remote_notice::parse_notice(&n, lang, chrono::Utc::now().timestamp()))
            .filter(|n| n.id != dismissed);
        json!({
            "rev": self.rev.load(Ordering::Relaxed),
            "version": env!("CARGO_PKG_VERSION"),
            "lang": lang,
            "settings": settings,
            "autostart": autostart,
            "places": self.places(),
            "past": self.jobs.past(&self.dir),
            "canDisc": !TOOL.is_empty(),
            "notice": notice,
            "dataDir": self.dir,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_setting_checks_its_value() {
        let d = config::defaults();
        for key in KEYS {
            let v = d.get(*key).unwrap_or_else(|| panic!("{key} has no default"));
            assert_eq!(checked(key, v).as_ref(), Ok(v), "{key}: its own default is refused");
            assert!(checked(key, &json!([1])).is_err(), "{key} takes a list");
        }
        for (key, bad) in [("theme", json!("blue")), ("backup", json!("x")), ("backup", json!({"a": "x".repeat(30_000)})), ("welcomed", json!("yes")), ("places", json!([])), ("nope", json!(true))] {
            assert!(checked(key, &bad).is_err(), "{key} {bad}");
        }
    }
}
