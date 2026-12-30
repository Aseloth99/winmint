//! `config.json`: unknown keys stay, every save leaves a `.bak`, a damaged file is put aside.
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::{env, fs};

use serde_json::{Map, Value, json};

const APP_ID: &str = "WinMint";

pub fn defaults() -> Map<String, Value> {
    match json!({
        "language": "auto", "theme": "system", "design": "neumorphic", "accent": "green", "start_with_windows": false, "show_notifications": true,
        "auto_update_check": true, "auto_update_install": true, "dismissed_notice": "", "declined_update_version": null, "last_update_check": null,
        "welcomed": false, "window": null,
        // what was chosen on the pages last time
        "backup": {}, "clean": {},
        // folders with backups, the newest first
        "places": [],
    }) {
        Value::Object(m) => m,
        _ => unreachable!("an object literal"),
    }
}

/// Writes through a temporary file next to the target, so a crash leaves the old or the new content, never half.
pub fn atomic_write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    use std::sync::atomic::{AtomicU32, Ordering};
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".{}.{}.tmp", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    let temp = path.with_file_name(name);
    let mut result = fs::File::create(&temp).and_then(|mut f| {
        f.write_all(bytes)?;
        f.sync_all()
    });
    // antivirus and indexers hold fresh files for a moment
    for wait in [20, 50, 100, 200, 400, 0] {
        if result.is_err() {
            break;
        }
        match fs::rename(&temp, path) {
            Ok(()) => return Ok(()),
            Err(e) if wait == 0 => result = Err(e),
            Err(_) => std::thread::sleep(std::time::Duration::from_millis(wait)),
        }
    }
    let _ = fs::remove_file(&temp);
    result
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(suffix);
    name.into()
}

fn parse(text: &str) -> Option<Map<String, Value>> {
    match serde_json::from_str(text.trim_start_matches('\u{feff}')) {
        Ok(Value::Object(map)) => Some(map),
        _ => None,
    }
}

/// Folder for tests and portable copies.
fn home() -> Option<PathBuf> {
    env::var_os("WINMINT_HOME").filter(|h| !h.is_empty()).map(PathBuf::from)
}

/// True for a copy with a folder of its own (tests): it must not touch what belongs to the installed app.
pub fn is_isolated() -> bool {
    home().is_some()
}

/// Settings and logs: `%APPDATA%\WinMint`.
pub fn config_dir() -> PathBuf {
    home().map(|h| h.join("config")).unwrap_or_else(|| base("APPDATA", "Roaming").join(APP_ID))
}

fn base(var: &str, below: &str) -> PathBuf {
    env::var_os(var).filter(|v| !v.is_empty()).map(PathBuf::from).unwrap_or_else(|| {
        PathBuf::from(env::var_os("USERPROFILE").unwrap_or_default()).join("AppData").join(below)
    })
}

pub struct Config {
    path: PathBuf,
    values: Map<String, Value>,
    /// The file is damaged and could not be put aside, or cannot be read: it is never overwritten.
    read_only: bool,
}

impl Config {
    pub fn open() -> Config {
        Self::load(&config_dir().join("config.json"))
    }

    pub fn load(path: &Path) -> Config {
        let mut c = Config { path: path.into(), values: defaults(), read_only: false };
        if let Some(dir) = path.parent() {
            let _ = fs::create_dir_all(dir);
        }
        match fs::read_to_string(path) {
            Ok(text) => match parse(&text) {
                Some(m) => c.adopt(m),
                None => c.recover(),
            },
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                let _ = c.save();
            }
            Err(e) if e.kind() == io::ErrorKind::InvalidData => c.recover(),
            Err(_) => c.read_only = true,
        }
        c
    }

    fn adopt(&mut self, file: Map<String, Value>) {
        self.values = defaults();
        for (k, v) in file {
            // a null where there is none by default is a damaged value; the default stays
            if v.is_null() && self.values.get(&k).is_some_and(|d| !d.is_null()) {
                continue;
            }
            self.values.insert(k, v);
        }
    }

    fn recover(&mut self) {
        let mut name = self.path.file_name().unwrap_or_default().to_os_string();
        name.push(format!(".corrupt-{}", chrono::Local::now().format("%Y%m%d-%H%M%S")));
        if fs::rename(&self.path, self.path.with_file_name(name)).is_err() {
            self.read_only = true;
            return;
        }
        if let Some(m) = fs::read_to_string(with_suffix(&self.path, ".bak")).ok().and_then(|t| parse(&t)) {
            self.adopt(m);
        }
        let _ = self.save();
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn values(&self) -> &Map<String, Value> {
        &self.values
    }

    pub fn get(&self, key: &str) -> &Value {
        self.values.get(key).unwrap_or(&Value::Null)
    }

    pub fn flag(&self, key: &str) -> bool {
        self.get(key).as_bool().unwrap_or(false)
    }

    pub fn text(&self, key: &str) -> String {
        self.get(key).as_str().unwrap_or("").to_string()
    }

    /// Changes values and saves when something is new; true when it did.
    pub fn set(&mut self, changes: impl IntoIterator<Item = (String, Value)>) -> io::Result<bool> {
        let mut changed = false;
        for (k, v) in changes {
            if self.values.get(&k) != Some(&v) {
                self.values.insert(k, v);
                changed = true;
            }
        }
        if changed {
            self.save()?;
        }
        Ok(changed)
    }

    /// Reads the file again (the command line may have written it); true when something changed.
    pub fn reload(&mut self) -> bool {
        let Some(m) = fs::read_to_string(&self.path).ok().and_then(|t| parse(&t)) else { return false };
        let before = self.values.clone();
        self.adopt(m);
        before != self.values
    }

    pub fn save(&self) -> io::Result<()> {
        if self.read_only {
            return Err(io::Error::other("the settings file cannot be read; it is left as it is"));
        }
        let mut out = vec![];
        let format = serde_json::ser::PrettyFormatter::with_indent(b"    ");
        let mut w = serde_json::Serializer::with_formatter(&mut out, format);
        serde::Serialize::serialize(&self.values, &mut w).map_err(io::Error::other)?;
        // the last good file becomes the backup (a damaged one never replaces a good backup)
        if fs::read_to_string(&self.path).is_ok_and(|t| parse(&t).is_some()) {
            let _ = fs::copy(&self.path, with_suffix(&self.path, ".bak"));
        }
        atomic_write(&self.path, &out)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("wm_config_{}_{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir.join("config.json")
    }

    #[test]
    fn a_damaged_file_is_put_aside_and_the_last_good_one_comes_back() {
        let path = temp("damaged");
        let mut c = Config::load(&path);
        c.set([("theme".to_string(), "dark".into())]).unwrap();
        c.set([("future".to_string(), 7.into())]).unwrap();
        fs::write(&path, b"{ \"theme\": ").unwrap();
        let c = Config::load(&path);
        assert_eq!(c.text("theme"), "dark");
        assert!(fs::read_dir(path.parent().unwrap()).unwrap().flatten().any(|f| f.file_name().to_string_lossy().contains(".corrupt-")));
        fs::write(&path, r#"{"theme": null, "future": 7}"#).unwrap();
        let c = Config::load(&path);
        assert_eq!((c.text("theme").as_str(), c.get("future")), ("system", &json!(7)), "unknown keys stay, a null is no value");
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }
}
