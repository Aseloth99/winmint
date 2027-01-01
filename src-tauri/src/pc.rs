//! What the pages ask about this computer. Everything here only reads.
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use wm_core::disks::Home;
use wm_core::fail::Fail;
use wm_core::points::Point;
use wm_core::{care, clean, deploy, disks, machine, points, traces, undo, usb, ventoy};

/// `Pc` in api.ts.
pub fn pc() -> Value {
    let drives: Vec<Value> = machine::drives()
        .into_iter()
        .map(|d| {
            let read = if d.windows { machine::to_read(&d.letter) } else { 0 };
            let bus = disks::home(Path::new(&format!("{}\\", d.letter))).first();
            let mut v = serde_json::to_value(&d).unwrap_or_default();
            v["read"] = read.into();
            v["disk"] = bus.into();
            v
        })
        .collect();
    let root = PathBuf::from(format!("{}\\", machine::system_drive()));
    json!({
        "model": machine::model(),
        "name": machine::name(),
        "windows": machine::windows(),
        "system": machine::system_drive(),
        "uefi": deploy::uefi(),
        "drives": drives,
        "now": care::now(),
        "people": traces::accounts(&root),
        "folders": traces::other_folders(&root),
        "region": machine::region(),
        "timeZone": machine::time_zone(),
        "left": undo::something_left(),
    })
}

/// Why a disk cannot be chosen, in words; None = it can.
fn why_not(d: &disks::Disk, usb_only: bool, needs: u64, kept: &[Home]) -> Option<String> {
    if let Some(no) = disks::refusal(d, kept, if usb_only { "disk_iso" } else { "disk_image" }) {
        Some(no.say())
    } else if usb_only && !usb::fits(d) {
        Some(Fail::key("disk_not_usb").say())
    } else if d.size < needs {
        Some(Fail::about(if usb_only { "usb_small" } else { "disk_small" }, wm_core::tf!("en az {} gerekiyor", "at least {} needed", wm_core::lang::bytes(needs))).say())
    } else {
        None
    }
}

/// The disks for a backup's point (`file` = the image) or for a USB drive (`file` = the disc).
pub fn disks_for(usb_only: bool, file: Option<&Path>, index: u32) -> Vec<Value> {
    let needs = match file {
        Some(f) if usb_only => usb::needs(f.metadata().map(|m| m.len()).unwrap_or(0)),
        Some(f) => points::of(f).ok().and_then(|l| l.into_iter().find(|p| p.index == index)).map_or(0, |p: Point| deploy::needs(&p)),
        None => 0,
    };
    let kept: Vec<Home> = file.map(disks::home).into_iter().collect();
    disks::list()
        .into_iter()
        .filter(|d| !usb_only || usb::fits(d))
        .map(|d| {
            let why = why_not(&d, usb_only, needs, &kept);
            let mut v = serde_json::to_value(&d).unwrap_or_default();
            v["why"] = why.into();
            v
        })
        .collect()
}

/// The Ventoy drives that are plugged in, and how this disc and each of them go together (`Stick` in api.ts).
pub fn sticks(iso: Option<&Path>) -> Vec<Value> {
    let size = iso.map(|i| i.metadata().ok().filter(|m| m.is_file()).map(|m| m.len()));
    ventoy::sticks()
        .into_iter()
        .map(|mut s| {
            let root = PathBuf::from(format!("{}\\", s.drive.letter));
            // (a copy that was cut off is thrown away when the next one begins: its room is free)
            s.drive.free += undo::left_in(&root).iter().map(|f| f.1).sum::<u64>();
            let mut v = serde_json::to_value(&s).unwrap_or_default();
            if size == Some(None) {
                v["fit"] = json!(ventoy::Fit::Gone);
            }
            if let (Some(iso), Some(Some(size))) = (iso, size) {
                let here = disks::same_volume(iso, &root);
                let old = ventoy::there(iso, &root).1;
                v["fit"] = json!(ventoy::fit(size, old.as_ref().map(|m| m.len()), &s.drive, here));
                v["need"] = size.into();
                v["old"] = old.filter(|_| !here).map(|m| json!({"size": m.len(), "when": m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as u64)})).into();
            }
            v
        })
        .collect()
}

pub fn look_into_iso(iso: &Path) -> Result<Value, String> {
    let (windows, language) = clean::look_into(iso).map_err(|e| e.say())?;
    Ok(json!({"path": iso, "windows": windows, "language": language, "size": iso.metadata().map(|m| m.len()).unwrap_or(0)}))
}

/// Windows' own places the pages lead to; nothing else is opened.
pub fn tool(id: &str) -> Option<PathBuf> {
    let system = |name: &str| wm_core::tools::system(name);
    Some(match id {
        "security" => "windowsdefender:".into(),
        // (its settings: the switch that turns it off is there)
        "defender" => "windowsdefender://threatsettings".into(),
        "update" => "ms-settings:windowsupdate".into(),
        "recovery" => "ms-settings:recovery".into(),
        "apps" => "ms-settings:appsfeatures".into(),
        "storage" => "ms-settings:storagesense".into(),
        "restore" => system("rstrui.exe"),
        "devices" => system("devmgmt.msc"),
        "disks" => system("diskmgmt.msc"),
        "iso11" => "https://www.microsoft.com/software-download/windows11".into(),
        "iso10" => "https://www.microsoft.com/software-download/windows10ISO".into(),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use wm_core::disks::Disk;

    #[test]
    fn this_computer_can_be_described() {
        let v = pc();
        let windows = v["drives"].as_array().unwrap().iter().find(|d| d["letter"] == v["system"]).unwrap().clone();
        assert!(windows["windows"] == true && windows["read"].as_u64().unwrap() > 1 << 30, "{windows}");
        assert!(!v["windows"]["name"].as_str().unwrap().is_empty() && v["now"]["defender"].is_boolean() && v["left"].is_boolean());
        assert!(disks_for(false, None, 0).iter().any(|d| d["ours"] == true && d["why"].is_string()));
    }

    #[test]
    fn a_disk_says_why_it_cannot_be_chosen() {
        let d = |bus, size, ours| Disk { number: 4, model: "x".into(), bus, size, parts: vec![], blank: false, ours, mark: "m".into(), signature: None };
        let on = |n| [Home::On(vec![n])];
        assert!(why_not(&d("NVMe", 100, false), false, 50, &on(1)).is_none());
        assert!(why_not(&d("NVMe", 100, true), false, 50, &[]).is_some());
        assert!(why_not(&d("NVMe", 100, false), false, 50, &on(4)).is_some());
        assert!(why_not(&d("NVMe", 100, false), false, 150, &[]).is_some());
        assert!(why_not(&d("NVMe", 100, false), true, 0, &[]).is_some());
        assert!(why_not(&d("USB", 100, false), true, 50, &[]).is_none());
    }

    #[test]
    fn only_windows_own_places_are_opened() {
        for id in ["security", "update", "recovery", "apps", "storage", "restore", "devices", "disks", "iso11", "iso10"] {
            assert!(tool(id).is_some(), "{id}");
        }
        assert!(tool("C:\\x.exe").is_none() && tool("").is_none());
    }
}
