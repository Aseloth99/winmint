//! Puts a disc (a backup disc, a clean install ISO, or Microsoft's own) onto a USB drive that starts a computer. Two
//! partitions: a small FAT32 one every firmware can start from, and an NTFS one for what is over 4 GB.
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::disks::{self, Chosen, Disk};
use crate::fail::{Fail, Res, io};
use crate::iso::Disc;
use crate::job::{Run, Step, step};
use crate::lang::{bytes, t};
use crate::undo::{Undo, WORK};
use crate::{deploy, machine, safe, tf};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Ask {
    pub iso: PathBuf,
    pub disk: Chosen,
}

/// A file of the disc: where it is on it, and how big.
type Files = Vec<(String, u64)>;

#[derive(Default)]
struct Work {
    disc: Option<Disc>,
    dir: PathBuf,
    files: Files,
    letters: Option<(char, char)>,
    boot_mb: u64,
}

pub struct State {
    ask: Ask,
    work: Work,
}

impl State {
    pub fn new(ask: Ask) -> State {
        State { ask, work: Work::default() }
    }
}

/// What the firmware and the boot loader read: it goes to the FAT32 partition too.
fn starts(at: &str) -> bool {
    let at = at.to_lowercase();
    at == r"sources\boot.wim" || at.starts_with(r"boot\") || at.starts_with(r"efi\") || !at.contains('\\')
}

fn walk(root: &Path, at: &Path, all: &mut Files) -> std::io::Result<()> {
    for e in std::fs::read_dir(at)? {
        let e = e?;
        if e.file_type()?.is_dir() {
            walk(root, &e.path(), all)?;
        } else if let Ok(rest) = e.path().strip_prefix(root) {
            all.push((rest.to_string_lossy().into_owned(), e.metadata()?.len()));
        }
    }
    Ok(())
}

fn sum(files: &Files, which: impl Fn(&str) -> bool) -> u64 {
    files.iter().filter(|f| which(&f.0)).map(|f| f.1).sum()
}

/// The FAT32 partition, in MB: what starts and a quarter more, never under a gigabyte.
fn boot_mb(files: &Files) -> u64 {
    (sum(files, starts) * 5 / 4).div_ceil(1 << 20).max(1024).next_multiple_of(128)
}

/// What the drive has to hold.
pub fn needs(iso: u64) -> u64 {
    iso + iso / 50 + (1400 << 20)
}

/// Can this one be chosen at all?
pub fn fits(d: &Disk) -> bool {
    matches!(d.bus, "USB" | "SD") && !d.ours
}

fn the_drive(a: &Ask) -> Res<Disk> {
    let d = deploy::the_disk(disks::list(), &a.disk, &[disks::home(&a.iso)], "disk_iso")?;
    if fits(&d) { Ok(d) } else { Err(Fail::key("disk_not_usb").with(d.model)) }
}

fn look(a: &Ask, w: &mut Work, run: &Run) -> Res<()> {
    let d = the_drive(a)?;
    let disc = Disc::open(&a.iso)?;
    let root = disc.root().to_path_buf();
    if !root.join(r"sources\boot.wim").is_file() || !root.join(r"efi\boot\bootx64.efi").is_file() && !root.join(r"efi\boot\bootaa64.efi").is_file() {
        return Err(Fail::key("iso_not_windows"));
    }
    walk(&root, &root, &mut w.files).map_err(|e| io("file_read")(e).with(a.iso.display()))?;
    w.boot_mb = boot_mb(&w.files);
    let need = sum(&w.files, |_| true) * 51 / 50 + ((w.boot_mb + 64) << 20);
    if d.size < need {
        return Err(Fail::about("usb_small", tf!("{} gerekiyor, USB {}", "{} needed, the drive has {}", bytes(need), bytes(d.size))));
    }
    w.disc = Some(disc);
    w.dir = PathBuf::from(format!("{}\\{WORK}", machine::system_drive()));
    run.undo.later(Undo::WorkDir { path: w.dir.clone() })?;
    safe::work_folder(&w.dir)?;
    run.note(format!("{} · {}", d.model, bytes(d.size)));
    Ok(())
}

/// What diskpart is told. (MBR: old and new firmware start from it.)
fn script(disk: u32, boot_mb: u64, boot: char, data: char) -> String {
    format!(
        "select disk {disk}\r\nattributes disk clear readonly noerr\r\nonline disk noerr\r\nclean\r\nconvert mbr noerr\r\n\
         create partition primary size={boot_mb}\r\nformat quick fs=fat32 label=\"WINMINT\"\r\nactive\r\nassign letter={boot}\r\n\
         create partition primary\r\nformat quick fs=ntfs label=\"WinMint\"\r\nassign letter={data}\r\nexit\r\n"
    )
}

fn erase(a: &Ask, w: &mut Work, run: &Run) -> Res<()> {
    let (boot, data) = deploy::two_letters().ok_or(Fail::key("bad_request"))?;
    let file = w.dir.join("disk.txt");
    std::fs::write(&file, script(a.disk.number, w.boot_mb, boot, data)).map_err(io("work_dir"))?;
    run.if_cut(t("USB bellek yarım kaldı; kullanmadan önce yeniden hazırlayın.", "The USB drive is unfinished; prepare it again before you use it."));
    let code = deploy::diskpart(run, a.disk.number, &file, &|| the_drive(a).map(|_| ()))?;
    if code != 0 || [boot, data].iter().any(|c| machine::volume_of(&format!("{c}:\\")).is_none()) {
        return Err(Fail::code("disk_prepare", code));
    }
    w.letters = Some((boot, data));
    Ok(())
}

pub(crate) fn open(f: &Path) -> Res<std::fs::File> {
    std::fs::File::open(f).map_err(|e| io("file_read")(e).with(f.display()))
}

/// Copies, and says what was read.
pub(crate) fn copy(f: &mut std::fs::File, from: &Path, to: &Path, seen: &mut dyn FnMut(u64) -> Res<()>) -> Res<Vec<u8>> {
    if let Some(d) = to.parent() {
        std::fs::create_dir_all(d).map_err(io("disk_write"))?;
    }
    let bad = |e: std::io::Error| io("disk_write")(e).with(to.display());
    let mut out = std::fs::File::create(to).map_err(bad)?;
    let mut sum = ring::digest::Context::new(&ring::digest::SHA256);
    let mut buf = vec![0u8; 4 << 20];
    let mut waiting = 0;
    loop {
        // (Windows would take gigabytes of it into its memory at once, and then neither the bar nor "Stop" means anything;
        // no more than a slow drive writes while the app is being closed)
        if waiting >= 64 << 20 {
            out.sync_data().map_err(bad)?;
            waiting = 0;
        }
        let n = f.read(&mut buf).map_err(|e| io("file_read")(e).with(from.display()))?;
        waiting += n;
        if n == 0 {
            break;
        }
        sum.update(&buf[..n]);
        out.write_all(&buf[..n]).map_err(bad)?;
        seen(n as u64)?;
    }
    out.sync_all().map_err(bad)?;
    Ok(sum.finish().as_ref().to_vec())
}

/// Reads a file from the drive itself, not from what Windows still remembers of it: a worn or a counterfeit drive
/// shows here.
pub(crate) fn read_back(file: &Path, seen: &mut dyn FnMut(u64) -> Res<()>) -> Res<Vec<u8>> {
    use std::os::windows::fs::OpenOptionsExt;
    const NO_BUFFERING: u32 = 0x2000_0000;
    const BLOCK: usize = 4 << 20;
    let bad = |e: std::io::Error| io("copy_broken")(e).with(file.display());
    let mut f = std::fs::OpenOptions::new().read(true).custom_flags(NO_BUFFERING).open(file).map_err(bad)?;
    // (such a read wants its buffer at the start of a sector)
    let mut room = vec![0u8; BLOCK + 4096];
    let skip = room.as_ptr().align_offset(4096);
    let buf = &mut room[skip..skip + BLOCK];
    let mut sum = ring::digest::Context::new(&ring::digest::SHA256);
    loop {
        let n = f.read(buf).map_err(bad)?;
        if n == 0 {
            return Ok(sum.finish().as_ref().to_vec());
        }
        sum.update(&buf[..n]);
        seen(n as u64)?;
    }
}

fn write(w: &mut Work, run: &Run) -> Res<()> {
    let (boot, data) = w.letters.ok_or(Fail::key("bad_request"))?;
    let root = w.disc.as_ref().ok_or(Fail::key("bad_request"))?.root().to_path_buf();
    // the small ones that start go to both, everything goes to the big one; each is read back
    let jobs: Vec<(&str, char)> = w.files.iter().flat_map(|(f, _)| [starts(f).then_some((f.as_str(), boot)), Some((f.as_str(), data))]).flatten().collect();
    let all = 2 * (sum(&w.files, starts) + sum(&w.files, |_| true));
    let mut done = 0u64;
    let mut seen = |n: u64| {
        done += n;
        run.part(done, all);
        run.check()
    };
    for (f, letter) in jobs {
        let to = PathBuf::from(format!("{letter}:\\")).join(f);
        if copy(&mut open(&root.join(f))?, &root.join(f), &to, &mut seen)? != read_back(&to, &mut seen)? {
            return Err(Fail::key("copy_broken").with(to.display()));
        }
    }
    run.made(format!("{data}:\\"));
    Ok(())
}

pub fn steps() -> Vec<Step<State>> {
    vec![
        step(t("Ön kontrol", "First checks"), 2.0, |s: &mut State, r| look(&s.ask, &mut s.work, r)),
        step(t("USB bellek hazırlanıyor", "Preparing the USB drive"), 3.0, |s: &mut State, r| erase(&s.ask, &mut s.work, r)),
        step(t("Dosyalar yazılıyor ve denetleniyor", "Writing and checking the files"), 95.0, |s: &mut State, r| write(&mut s.work, r)),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_starts_goes_to_the_small_partition() {
        for f in [r"sources\boot.wim", r"boot\bcd", r"EFI\Boot\bootx64.efi", "bootmgr", "autounattend.xml"] {
            assert!(starts(f), "{f}");
        }
        for f in [r"sources\install.wim", r"WinMint\yedek.wim", r"$WinPEDriver$\1\a.inf", r"support\boot\x"] {
            assert!(!starts(f), "{f}");
        }
        let files: Files = vec![(r"sources\boot.wim".into(), 700 << 20), (r"sources\install.wim".into(), 6 << 30), ("bootmgr".into(), 1 << 20)];
        assert_eq!(boot_mb(&files), 1024);
        assert_eq!(boot_mb(&vec![(r"sources\boot.wim".into(), 1000 << 20)]), 1280);
    }

    #[test]
    fn the_script_touches_one_disk() {
        let s = script(7, 1024, 'W', 'S');
        assert_eq!(s.matches("select disk").count(), 1);
        assert!(s.starts_with("select disk 7\r\n") && s.contains("size=1024") && s.contains("fat32") && s.contains("ntfs"));
        assert!(!s.contains("gpt"));
    }

    #[test]
    fn a_file_is_copied_and_read_back() {
        let dir = std::env::temp_dir().join(format!("wm_usb_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let from = dir.join("a");
        // (not a whole number of sectors)
        std::fs::write(&from, (0..5_000_123u32).map(|i| (i % 251) as u8).collect::<Vec<_>>()).unwrap();
        let (to, mut n) = (dir.join(r"b\c"), 0);
        let one = copy(&mut open(&from).unwrap(), &from, &to, &mut |x| { n += x; Ok(()) }).unwrap();
        assert_eq!(one, read_back(&to, &mut |x| { n += x; Ok(()) }).unwrap());
        assert_eq!(n, 2 * 5_000_123);
        assert!(copy(&mut open(&from).unwrap(), &from, &to, &mut |_| Err(Fail::Stopped)).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn only_drives_that_can_be_taken_along() {
        let d = |bus, ours| Disk { number: 1, model: "x".into(), bus, size: 1, parts: vec![], blank: false, ours, mark: "m".into(), signature: None };
        assert!(fits(&d("USB", false)) && fits(&d("SD", false)));
        assert!(!fits(&d("NVMe", false)) && !fits(&d("USB", true)) && !fits(&d("", false)));
    }
}
