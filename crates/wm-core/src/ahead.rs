//! Opens the files of a snapshot before the capture comes to them, several at a time.
//!
//! An antivirus looks into every file the moment it is opened, and Windows' library opens them one after the other: with
//! Defender that was 34 files a second, more than an hour for a plain Windows before the first byte was packed. Opened by
//! several hands it looks into as many at a time, and a file it has just seen is let through at once. It still sees all.
//!
//! The library goes through the files twice, to look and to pack, and by then the antivirus has forgotten most of what it
//! saw. So they are opened ahead a second time (`again`), always just in front of the one who packs.
use std::collections::HashMap;
use std::ffi::OsString;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use crate::exclude::Exclude;

/// Not on this disk (offline, recall on open, recall on access): opening it could fetch it.
const AWAY: u32 = 0x1000 | 0x4_0000 | 0x40_0000;
const FOLDER: u32 = 0x10;
/// FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT
const AS_IT_IS: u32 = 0x0220_0000;
/// Names handed on in one go.
const HANDFUL: usize = 32;
/// How many files further than the packing the second round goes.
const IN_FRONT: usize = 1500;

struct Handful {
    folder: Arc<Path>,
    names: Vec<OsString>,
    /// How many files come before these.
    at: usize,
}

#[derive(Default)]
struct Shared {
    stop: AtomicBool,
    listed: AtomicBool,
    all: AtomicUsize,
    opened: AtomicUsize,
    /// The second round only: the number of the first file of every folder, and where the packing is.
    folders: Mutex<HashMap<String, usize>>,
    packed: AtomicUsize,
}

/// Works until it is dropped.
pub struct Ahead {
    root: PathBuf,
    out: Arc<Exclude>,
    many: usize,
    shared: Arc<Shared>,
    /// The folder the packing was in last, and whether it is one of the listed ones.
    last: Mutex<(String, bool)>,
    hands: Vec<JoinHandle<()>>,
}

/// A few are left for the one who goes on working meanwhile. A disk with moving parts only runs to and fro between many.
fn hands(cores: usize, spins: bool) -> usize {
    (cores - cores / 4).clamp(2, if spins { 3 } else { 12 })
}

impl Ahead {
    /// `root` with its last backslash; `out` in the words of the image, as for the capture.
    pub fn start(root: PathBuf, out: Arc<Exclude>, spins: bool) -> Ahead {
        Ahead::round(root, out, hands(std::thread::available_parallelism().map_or(2, Into::into), spins), false)
    }

    /// The same files once more, for the packing: it says with `packs` where it is.
    pub fn again(&self) -> Ahead {
        Ahead::round(self.root.clone(), self.out.clone(), self.many, true)
    }

    fn round(root: PathBuf, out: Arc<Exclude>, many: usize, second: bool) -> Ahead {
        crate::hive::privileges(); // (Windows' own files are read by the backup right)
        let shared = Arc::new(Shared::default());
        let (to, from) = channel();
        let from = Arc::new(Mutex::new(from));
        // (it is only a help: where Windows has no thread to give, the capture goes on by itself)
        let mut all = Vec::new();
        let (s, r, o) = (shared.clone(), root.clone(), out.clone());
        all.extend(std::thread::Builder::new().spawn(move || list(r, &o, &s, &to, second)).ok());
        for _ in 0..many {
            let (s, from) = (shared.clone(), from.clone());
            all.extend(std::thread::Builder::new().spawn(move || open(&from, &s, second)).ok());
        }
        Ahead { root, out, many, shared, last: Mutex::default(), hands: all }
    }

    /// `at`: the path in the image of the file that is packed next.
    pub fn packs(&self, at: &str) {
        let folder = at.rsplit_once('\\').map_or("", |x| x.0);
        let mut last = self.last.lock().unwrap_or_else(|e| e.into_inner());
        if last.0 == folder {
            if last.1 {
                self.shared.packed.fetch_add(1, Ordering::Relaxed);
            }
            return;
        }
        // (a folder that is not listed yet: the packing is in front, and the hands go on as fast as they can)
        let at = self.shared.folders.lock().unwrap_or_else(|e| e.into_inner()).get(&folder.to_lowercase()).copied();
        if let Some(n) = at {
            self.shared.packed.store(n, Ordering::Relaxed);
        }
        *last = (folder.into(), at.is_some());
    }

    /// How many files and folders there are, once every folder has been looked at.
    pub fn all(&self) -> Option<usize> {
        self.shared.listed.load(Ordering::Acquire).then(|| self.shared.all.load(Ordering::Relaxed))
    }

    /// Found and opened so far (trials).
    #[doc(hidden)]
    pub fn so_far(&self) -> (usize, usize) {
        (self.shared.all.load(Ordering::Relaxed), self.shared.opened.load(Ordering::Relaxed))
    }
}

impl Drop for Ahead {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        for h in self.hands.drain(..) {
            let _ = h.join();
        }
    }
}

fn list(root: PathBuf, out: &Exclude, s: &Shared, to: &Sender<Handful>, second: bool) {
    let mut files = 0;
    let start = root.to_string_lossy().trim_end_matches('\\').len();
    let mut open = vec![root];
    while let Some(folder) = open.pop() {
        if s.stop.load(Ordering::Relaxed) {
            return;
        }
        let here: Arc<Path> = folder.as_path().into();
        if second {
            let name = folder.to_string_lossy().trim_end_matches('\\').get(start..).unwrap_or("").to_lowercase();
            s.folders.lock().unwrap_or_else(|e| e.into_inner()).insert(name, files);
        }
        let (mut below, mut names) = (Vec::new(), Vec::new());
        for e in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
            let path = e.path();
            if path.to_string_lossy().get(start..).is_none_or(|at| out.has(at)) {
                continue;
            }
            s.all.fetch_add(1, Ordering::Relaxed);
            // (what the folder says of the file: nothing is opened for it)
            let a = e.metadata().map_or(AWAY, |m| m.file_attributes());
            // (a folder of OneDrive is no link, though it looks like one: its files are here as well)
            if a & AWAY != 0 || e.file_type().is_ok_and(|t| t.is_symlink()) {
                continue;
            }
            if a & FOLDER != 0 {
                below.push(path);
                continue;
            }
            names.push(e.file_name());
            files += 1;
            if names.len() == HANDFUL && to.send(Handful { folder: here.clone(), names: std::mem::take(&mut names), at: files - HANDFUL }).is_err() {
                return;
            }
        }
        let at = files - names.len();
        if !names.is_empty() && to.send(Handful { folder: here, names, at }).is_err() {
            return;
        }
        // (the first folder next, as the capture goes)
        open.extend(below.into_iter().rev());
    }
    s.listed.store(true, Ordering::Release);
}

fn open(from: &Mutex<Receiver<Handful>>, s: &Shared, second: bool) {
    loop {
        let got = from.lock().unwrap_or_else(|e| e.into_inner()).recv();
        let Ok(Handful { folder, names, at }) = got else { return };
        if second {
            while at > s.packed.load(Ordering::Relaxed) + IN_FRONT && !s.stop.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(4));
            }
            // (already behind the packing)
            if at + names.len() <= s.packed.load(Ordering::Relaxed) {
                continue;
            }
        }
        for n in names {
            if s.stop.load(Ordering::Relaxed) {
                return;
            }
            let _ = std::fs::OpenOptions::new().read(true).custom_flags(AS_IT_IS).open(folder.join(n));
            s.opened.fetch_add(1, Ordering::Relaxed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_counts_what_goes_into_the_image_and_ends_by_itself() {
        let d = std::env::temp_dir().join(format!("wm_ahead_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join(r"Users\Ada\AppData")).unwrap();
        std::fs::create_dir_all(d.join(r"Windows\Temp\x")).unwrap();
        for i in 0..100 {
            std::fs::write(d.join(format!(r"Users\Ada\{i}.txt")), "x").unwrap();
        }
        std::fs::write(d.join(r"Windows\Temp\x\y.tmp"), "x").unwrap();
        std::fs::write(d.join("pagefile.sys"), "x").unwrap();
        let root = PathBuf::from(format!("{}\\", d.display()));
        let mut a = Ahead::start(root, Arc::new(Exclude::new([r"\Windows\Temp\*", r"\pagefile.sys"])), false);
        for h in a.hands.drain(..) {
            h.join().unwrap();
        }
        // Users, Ada, AppData, 100 files, Windows, Temp
        assert_eq!(a.all(), Some(105));
        drop(a);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn it_can_be_ended_in_the_middle() {
        let a = Ahead::start(PathBuf::from(r"C:\Windows\"), Arc::default(), false);
        std::thread::sleep(Duration::from_millis(60));
        let b = a.again();
        std::thread::sleep(Duration::from_millis(60));
        let t = std::time::Instant::now();
        drop((a, b));
        assert!(t.elapsed().as_secs() < 5, "{:?}", t.elapsed());
    }

    #[test]
    fn the_second_round_stays_just_in_front_of_the_packing() {
        let d = std::env::temp_dir().join(format!("wm_ahead2_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        // a: 2000 files, b: 2000, c: 100
        for (f, n) in [("a", 2000), ("B", 2000), ("c", 100)] {
            std::fs::create_dir_all(d.join(f)).unwrap();
            (0..n).for_each(|i| std::fs::write(d.join(f).join(i.to_string()), "").unwrap());
        }
        let a = Ahead::start(PathBuf::from(format!("{}\\", d.display())), Arc::default(), false).again();
        // gets as far as `want` however busy the computer is, and stays there
        let near = |want: usize| {
            let t = std::time::Instant::now();
            while a.so_far().1 < want && t.elapsed().as_secs() < 30 {
                std::thread::sleep(Duration::from_millis(20));
            }
            std::thread::sleep(Duration::from_millis(400));
            let n = a.so_far().1;
            assert!((want..=want + HANDFUL).contains(&n), "{n}, not {want}");
        };
        near(IN_FRONT);
        for i in 0..500 {
            a.packs(&format!(r"\a\{i}"));
        }
        near(IN_FRONT + 499);
        // into another folder, whatever was not asked about before it
        a.packs(r"\b\0");
        near(2000 + IN_FRONT);
        // (a folder that is not on the list does not count)
        for i in 0..900 {
            a.packs(&format!(r"\nowhere\{i}"));
        }
        near(2000 + IN_FRONT);
        a.packs(r"\c\0");
        // (what lies behind the packing by now is not opened any more: 500 files)
        near(3600);
        drop(a);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn some_cores_stay_free() {
        assert_eq!([1, 2, 4, 6, 8, 16, 64].map(|n| hands(n, false)), [2, 2, 3, 5, 6, 12, 12]);
        assert_eq!([1, 4, 64].map(|n| hands(n, true)), [2, 3, 3]);
    }
}
