//! Looks for backups on everything that is connected: the disc this system was started from, and image files anywhere
//! near the top of a disk.
use std::path::{Path, PathBuf};

use wm_core::disks::{self, Home};
use wm_core::points::{self, Point};
use wm_core::start::{self, IMAGE_ON_DISC};

#[derive(Debug, Clone, PartialEq)]
pub struct Backup {
    pub file: PathBuf,
    pub point: Point,
    /// From the disc that was started.
    pub on_disc: bool,
    /// The disk that has to stay for it.
    pub home: Home,
}

fn roots() -> Vec<PathBuf> {
    (b'C'..=b'Z').map(|c| PathBuf::from(format!("{}:\\", c as char))).filter(|p| p.read_dir().is_ok()).collect()
}

fn of(file: &Path, on_disc: bool, all: &mut Vec<Backup>) {
    if all.iter().any(|b| b.file == file) {
        return;
    }
    if let Ok(l) = points::of(file) {
        let home = disks::home(file);
        all.extend(l.into_iter().filter(|p| p.ours).map(|point| Backup { file: file.into(), point, on_disc, home: home.clone() }));
    }
}

/// The newest first; what is on the started disc before everything else.
pub fn backups() -> Vec<Backup> {
    let mut all = Vec::new();
    let roots = roots();
    for r in &roots {
        let f = r.join(IMAGE_ON_DISC);
        // (another drive with such a folder is a drive like any other)
        if f.is_file() && start::is_our_disc(r) {
            of(&f, true, &mut all);
        }
    }
    for r in &roots {
        let mut dirs = vec![r.clone()];
        dirs.extend(r.read_dir().into_iter().flatten().flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir() && !t.is_symlink())).map(|e| e.path()).filter(|p| {
            let n = p.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
            !["windows", "program files", "program files (x86)", "programdata", "users", "$recycle.bin", "system volume information", "sources", "recovery", "perflogs"].contains(&n.as_str())
        }).take(200));
        for d in dirs {
            for e in d.read_dir().into_iter().flatten().flatten() {
                let p = e.path();
                if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("wim")) && e.file_type().is_ok_and(|t| t.is_file()) {
                    of(&p, false, &mut all);
                }
            }
        }
    }
    all.sort_by(|a, b| b.on_disc.cmp(&a.on_disc).then_with(|| b.point.date.cmp(&a.point.date)));
    all
}

#[derive(Debug, Clone, PartialEq)]
pub struct DriverFolder {
    pub path: PathBuf,
    pub count: usize,
    /// Those for disks and their controllers: they can be loaded at once.
    pub disks: Vec<PathBuf>,
}

/// Is this .inf for a disk controller?
fn for_disks(text: &[u8]) -> bool {
    let s: String = if text.starts_with(&[0xFF, 0xFE]) {
        String::from_utf16_lossy(&text[2..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>())
    } else {
        String::from_utf8_lossy(text).into_owned()
    };
    s.lines().filter_map(|l| l.split_once('=')).filter(|(k, _)| k.trim().eq_ignore_ascii_case("class")).any(|(_, v)| {
        let v = v.split(';').next().unwrap_or("").trim().trim_matches('"').to_lowercase();
        v == "scsiadapter" || v == "hdc"
    })
}

fn infs(dir: &Path, deep: usize, all: &mut Vec<PathBuf>) {
    for e in dir.read_dir().into_iter().flatten().flatten() {
        let Ok(t) = e.file_type() else { continue };
        if t.is_dir() && !t.is_symlink() && deep > 0 {
            infs(&e.path(), deep - 1, all);
        } else if e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("inf")) && all.len() < 3000 {
            all.push(e.path());
        }
    }
}

/// Folders with drivers right under the root of a disk.
pub fn drivers() -> Vec<DriverFolder> {
    let mut found = Vec::new();
    for r in roots() {
        if r.join("Windows").is_dir() {
            continue; // a Windows disk, or this system itself
        }
        for e in r.read_dir().into_iter().flatten().flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())) {
            let mut all = Vec::new();
            infs(&e.path(), 4, &mut all);
            if !all.is_empty() {
                let disks = all.iter().filter(|f| std::fs::read(f).is_ok_and(|b| for_disks(&b))).cloned().collect();
                found.push(DriverFolder { path: e.path(), count: all.len(), disks });
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_disk_driver_is_told_from_others() {
        assert!(for_disks(b"[Version]\r\nClass = SCSIAdapter ; disk\r\n"));
        assert!(for_disks(b"[Version]\r\nclass=\"HDC\"\r\n"));
        assert!(!for_disks(b"[Version]\r\nClass=Net\r\nClassGuid={x}\r\n"));
        let wide: Vec<u8> = [0xFF, 0xFE].into_iter().chain("Class=hdc\r\n".encode_utf16().flat_map(u16::to_le_bytes)).collect();
        assert!(for_disks(&wide));
    }
}
