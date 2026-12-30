//! "Yedeğim": this Windows as it is, into an image file (every backup in it is a point to go back to) or onto a disc
//! that starts by itself. The image is taken of a snapshot, so the computer goes on being used, and nothing of the
//! running Windows is changed.
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use windows::Win32::Storage::FileSystem::{GetFileAttributesW, INVALID_FILE_ATTRIBUTES, MOVEFILE_WRITE_THROUGH, MoveFileExW};
use windows::core::HSTRING;

use crate::ahead::Ahead;
use crate::exclude::Exclude;
use crate::fail::{Fail, Res, io, os};
use crate::job::{Run, Step, step};
use crate::lang::{bytes, t};
use crate::points::{self, Facts};
use crate::undo::{Later, PART, Undo, WORK};
use crate::wim::{Pack, Watch, Wim};
use crate::{disks, iso, machine, safe, shadow, start, tf, traces, winre};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Make {
    /// `….wim`
    Image,
    /// `….iso` that starts a computer and puts the backup on it.
    Disc,
}

/// What the user chose on the page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Ask {
    /// The Windows to save: "C:".
    pub source: String,
    pub folder: PathBuf,
    /// The file's name without its end.
    pub file: String,
    pub make: Make,
    /// Into the image file of that name, as one more point (only what is new takes room).
    pub add: bool,
    /// What the point is called.
    pub name: String,
    pub small: bool,
    /// Read everything back at the end.
    pub check: bool,
    /// The recovery environment too.
    pub recovery: bool,
    /// The kinds of personal things that stay out (`traces::ALL`).
    pub leave_out: Vec<String>,
    /// An install ISO to start from, for a Windows that has lost its recovery environment.
    pub setup: Option<PathBuf>,
}

/// A name Windows takes for a file, and nothing that leads elsewhere.
pub fn good_name(name: &str) -> bool {
    let base = name.split('.').next().unwrap_or("").trim().to_uppercase();
    let device = ["CON", "PRN", "AUX", "NUL"].contains(&base.as_str()) || (base.len() == 4 && (base.starts_with("COM") || base.starts_with("LPT")) && base.ends_with(|c: char| c.is_ascii_digit()));
    !name.trim().is_empty() && name.chars().count() <= 100 && !device && !name.ends_with(['.', ' ']) && !name.starts_with(' ') && !name.chars().any(|c| c.is_control() || "<>:\"/\\|?*".contains(c))
}

/// Is there room for it? An image is a third to three quarters of what is read; what is left out makes it smaller.
#[derive(Debug, PartialEq)]
enum Room {
    Enough,
    Tight,
    No,
}

fn room(read: u64, free: u64, ask: &Ask) -> Room {
    let files_out = ask.leave_out.iter().any(|k| k == "files");
    let least = read / if ask.add { 100 } else if files_out { 12 } else { 4 };
    let likely = if ask.add { read / 6 } else { read / 10 * if files_out { 4 } else { 7 } };
    if free < least { Room::No } else if free < likely { Room::Tight } else { Room::Enough }
}

/// About how big the image gets, from and to; for the page.
pub fn guess(read: u64, small: bool, files_out: bool) -> (u64, u64) {
    let part = |tenths: u64| read / 100 * if files_out { tenths * 5 / 10 } else { tenths };
    if small { (part(38), part(62)) } else { (part(50), part(75)) }
}

/// The path in the image of a file the capture asks about: Windows names it by the link, or by what the link leads to.
/// None = from nowhere we know.
fn inside<'a>(roots: &[String], path: &'a str) -> Option<&'a str> {
    let begins = |p: &str, r: &str| p.len() >= r.len() && p.is_char_boundary(r.len()) && p[..r.len()].eq_ignore_ascii_case(r);
    let bare = path.strip_prefix(r"\\?\").unwrap_or(path);
    roots.iter().find_map(|r| [path, bare].into_iter().find(|p| begins(p, r)).map(|p| &p[r.len()..]))
}

/// Films, pictures and archives are packed already.
fn packed_already(path: &str) -> bool {
    const ENDS: &[&str] = &[
        "jpg", "jpeg", "png", "gif", "webp", "heic", "avif", "mp4", "mkv", "mov", "webm", "avi", "m4v", "mp3", "m4a", "aac", "ogg", "opus", "flac", "wma", "zip", "7z", "rar", "gz", "xz", "zst", "bz2", "cab", "wim",
        "esd", "msix", "appx", "msixbundle", "docx", "xlsx", "pptx", "jar", "apk", "whl", "nupkg",
    ];
    path.rsplit_once('.').is_some_and(|(_, e)| e.len() <= 10 && ENDS.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

/// A file of a cloud folder that is on this disk too: to Windows it is a kind of link, and what an image keeps of those
/// has to be looked at (`clouds`).
fn cloud_link(path: &str) -> bool {
    use windows::Win32::Storage::FileSystem::{FindClose, FindFirstFileW, WIN32_FIND_DATAW};
    let mut d = WIN32_FIND_DATAW::default();
    // SAFETY: a string that lives until the call returns; the search is closed.
    unsafe {
        let Ok(h) = FindFirstFileW(&HSTRING::from(path), &mut d) else { return false };
        let _ = FindClose(h);
    }
    // IO_REPARSE_TAG_CLOUD … CLOUD_F
    d.dwFileAttributes & (LINK | FOLDER) == LINK && d.dwReserved0 & 0xFFFF_0FFF == 0x9000_001A
}

const LINK: u32 = 0x400;
const FOLDER: u32 = 0x10;
const OFFLINE: u32 = 0x1000;
const RECALL_ON_OPEN: u32 = 0x4_0000;
const RECALL_ON_DATA_ACCESS: u32 = 0x40_0000;

/// Only a name here, its content is in the cloud: it cannot be read from a snapshot, and comes down again by itself.
fn only_in_the_cloud(a: u32) -> bool {
    a & (OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS) != 0
}

fn attributes(path: &str) -> u32 {
    // SAFETY: a string that lives until the call returns.
    let a = unsafe { GetFileAttributesW(&HSTRING::from(path)) };
    if a == INVALID_FILE_ATTRIBUTES { 0 } else { a }
}

struct Taking<'a> {
    run: &'a Run,
    roots: Vec<String>,
    out: &'a Exclude,
    cloud: AtomicUsize,
    /// Files of a cloud folder that are on this disk.
    here: Mutex<Vec<String>>,
    lost: Mutex<Vec<String>>,
    /// A path from nowhere we know: what stays out could not be told from what goes in.
    strange: Mutex<Option<String>>,
    /// Before the first byte is packed Windows' library goes through all the files once: minutes with an antivirus, in which
    /// nothing else would be seen. How many it has been through, and when that was told last.
    seen: Mutex<(usize, Option<Instant>)>,
    /// The first look is over. (While it packs it asks for every file once more.)
    packs_now: AtomicBool,
    ahead: Option<Ahead>,
    /// The second round, while it packs.
    again: OnceLock<Ahead>,
    antivirus: bool,
    began: Instant,
    /// How long the packing will take, roughly.
    packing: Duration,
    /// What this first look gets of the step's bar.
    first: OnceLock<f64>,
}

/// The part of the bar (in hundredths) for the first look at `all` files that goes at the speed of `seen` in `took`.
fn first_look(all: usize, seen: usize, took: Duration, packing: Duration) -> f64 {
    let look = took.as_secs_f64() * all as f64 / seen.max(1) as f64;
    (look / (look + packing.as_secs_f64()).max(1.0) * 100.0).clamp(3.0, 70.0)
}

impl<'a> Taking<'a> {
    fn new(run: &'a Run, roots: Vec<String>, out: &'a Exclude, ahead: Option<Ahead>, packing: Duration) -> Taking<'a> {
        Taking {
            run,
            roots,
            out,
            cloud: AtomicUsize::new(0),
            here: Mutex::default(),
            lost: Mutex::default(),
            strange: Mutex::default(),
            seen: Mutex::default(),
            packs_now: AtomicBool::new(false),
            ahead,
            again: OnceLock::new(),
            antivirus: machine::antivirus(),
            began: Instant::now(),
            packing,
            first: OnceLock::new(),
        }
    }

    fn first_look_over(&self) {
        if !self.packs_now.swap(true, Ordering::Relaxed) {
            self.run.doing("");
            if let Some(a) = &self.ahead {
                self.again.get_or_init(|| a.again());
            }
        }
    }

    fn count(&self, at: &str) {
        if self.packs_now.load(Ordering::Relaxed) {
            if let Some(a) = self.again.get() {
                a.packs(at);
            }
            return;
        }
        let mut s = self.seen.lock().unwrap_or_else(|e| e.into_inner());
        s.0 += 1;
        if s.1.is_some_and(|t| t.elapsed() < Duration::from_millis(700)) {
            return;
        }
        s.1 = Some(Instant::now());
        let seen = s.0;
        let Some(all) = self.ahead.as_ref().and_then(Ahead::all) else {
            return self.run.doing(tf!("Dosyalar gözden geçiriliyor: {}", "Going through the files: {}", crate::lang::count(seen)));
        };
        let seen = seen.min(all);
        let text = tf!("Dosyalar gözden geçiriliyor: {} / {}", "Going through the files: {} of {}", crate::lang::count(seen), crate::lang::count(all));
        // (the speed of the first seconds says little)
        let took = self.began.elapsed();
        if self.first.get().is_none() && took < Duration::from_secs(20) {
            return self.run.doing(text);
        }
        let first = *self.first.get_or_init(|| first_look(all, seen, took, self.packing));
        self.run.doing(if first < 20.0 || !self.antivirus { text } else { format!("{text} · {}", t("virüsten koruma her birine bakıyor", "the antivirus looks at each")) });
        self.run.percent(first * seen as f64 / all.max(1) as f64);
    }
}

impl Watch for Taking<'_> {
    fn packing(&self) {
        self.first_look_over();
    }

    fn percent(&self, done: u32) {
        if done > 0 {
            self.first_look_over();
        }
        let first = self.first.get().copied().unwrap_or(0.0);
        self.run.percent(first + (100.0 - first) * f64::from(done) / 100.0);
    }

    fn takes(&self, path: &str) -> bool {
        let Some(at) = inside(&self.roots, path) else {
            *self.strange.lock().unwrap_or_else(|e| e.into_inner()) = Some(path.into());
            return false;
        };
        if self.out.has(at) {
            return false;
        }
        self.count(at);
        if at.len() > 7 && at[..at.char_indices().nth(7).map_or(at.len(), |c| c.0)].eq_ignore_ascii_case(r"\Users\") {
            let a = attributes(path);
            if only_in_the_cloud(a) {
                self.cloud.fetch_add(1, Ordering::Relaxed);
                return false;
            }
            // (once: while it packs it asks for every file again)
            if a & LINK != 0 && a & FOLDER == 0 && !self.packs_now.load(Ordering::Relaxed) && cloud_link(path) {
                self.here.lock().unwrap_or_else(|e| e.into_inner()).push(at.to_string());
            }
        }
        true
    }

    fn packs(&self, path: &str) -> bool {
        !packed_already(path)
    }

    /// A person's file that cannot be read is no reason to have no backup at all; one of Windows' own is.
    fn trouble(&self, path: &str, code: u32) -> bool {
        let at = inside(&self.roots, path).unwrap_or(path).to_lowercase();
        let needed = at.starts_with(r"\windows\");
        self.run.line(format!("  ! {path} ({code})"));
        if !needed {
            self.lost.lock().unwrap_or_else(|e| e.into_inner()).push(at);
        }
        !needed
    }

    fn stop(&self) -> bool {
        self.run.control.stopped() || self.strange.lock().is_ok_and(|s| s.is_some())
    }
}

/// A part of the step's bar.
pub(crate) struct Bar<'a>(pub(crate) &'a Run, pub(crate) f64, pub(crate) f64);

impl Watch for Bar<'_> {
    fn percent(&self, done: u32) {
        self.0.percent(self.1 + (self.2 - self.1) * f64::from(done) / 100.0);
    }

    /// (the job ends with it; the details say which file it was)
    fn trouble(&self, path: &str, code: u32) -> bool {
        self.0.line(format!("  ! {path} ({code})"));
        false
    }

    fn stop(&self) -> bool {
        self.0.control.stopped()
    }
}

#[derive(Default)]
struct Work {
    /// For administrators only; on a disk that can show an image as a folder (NTFS).
    dir: PathBuf,
    /// The finished file.
    target: PathBuf,
    /// The image file while it is made: the target's own under another name, or the disc's in the working folder.
    image: PathBuf,
    image_later: Option<Later>,
    /// The number of the new point in it, and of the recovery environment that belongs to it.
    index: u32,
    recovery: u32,
    windows: String,
    people: Vec<String>,
    /// The registry without what stays out: (path in the image, the clean file).
    registry: Vec<(String, PathBuf)>,
    shadow: Option<Later>,
    root: PathBuf,
    device: String,
    id: String,
    date: String,
}

/// "2026-12-30T11:05:00", as the clock on the wall says.
pub fn now() -> String {
    use windows::Win32::System::SystemInformation::GetLocalTime;
    // SAFETY: a plain call.
    let n = unsafe { GetLocalTime() };
    format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}", n.wYear, n.wMonth, n.wDay, n.wHour, n.wMinute, n.wSecond)
}

/// `Yedek.wim`, or `Yedek (2).wim` where that is taken.
pub(crate) fn free_name(folder: &Path, file: &str, end: &str) -> PathBuf {
    (1..).map(|n| folder.join(if n == 1 { format!("{file}.{end}") } else { format!("{file} ({n}).{end}") })).find(|p| p.symlink_metadata().is_err()).expect("an endless row of names")
}

/// Gives the finished file its name; never in the place of another.
pub(crate) fn finish(from: &Path, to: &Path) -> Res<()> {
    // SAFETY: strings that live until the call returns.
    unsafe { MoveFileExW(&HSTRING::from(from), &HSTRING::from(to), MOVEFILE_WRITE_THROUGH) }.map_err(|e| os("disk_write")(e).with(to.display()))
}

pub(crate) fn letter_of(p: &Path) -> Res<String> {
    let s = p.to_string_lossy();
    if s.len() >= 3 && s.as_bytes()[1] == b':' && s.as_bytes()[0].is_ascii_alphabetic() { Ok(s[..2].to_uppercase()) } else { Err(Fail::key("bad_request")) }
}

/// The disk for the working folder: the one the file goes to where that is possible, else the one with the most room.
fn work_disk(target: &machine::Drive, all: &[machine::Drive], need: u64) -> Option<String> {
    let able = |d: &machine::Drive| d.format.eq_ignore_ascii_case("NTFS") && !d.removable;
    if able(target) && target.free >= need {
        return Some(target.letter.clone());
    }
    all.iter().filter(|d| able(d) && d.letter != target.letter && d.free >= need).max_by_key(|d| d.free).map(|d| d.letter.clone())
}

fn look(a: &Ask, w: &mut Work, run: &Run) -> Res<()> {
    if !good_name(&a.file) || a.name.trim().is_empty() || a.source.len() != 2 || !a.leave_out.iter().all(|k| traces::ALL.contains(&k.as_str())) {
        return Err(Fail::key(if good_name(&a.file) { "bad_request" } else { "name_bad" }));
    }
    if a.make == Make::Disc && machine::arm() {
        return Err(Fail::key("disc_arm"));
    }
    let from = machine::drive(&a.source).filter(|d| d.windows).ok_or(Fail::key("not_found").with(&a.source))?;
    let to = machine::drive(&letter_of(&a.folder)?).ok_or(Fail::key("disk_gone"))?;
    let read = machine::to_read(&a.source);
    run.line(format!("  {} {} · {}", from.letter, bytes(from.size - from.free), machine::windows().name));
    if to.format.eq_ignore_ascii_case("FAT32") || to.format.eq_ignore_ascii_case("FAT") {
        return Err(Fail::key("disk_fat32").with(&to.letter));
    }
    if !a.folder.is_dir() {
        std::fs::create_dir_all(&a.folder).map_err(|e| io("disk_write")(e).with(a.folder.display()))?;
    }
    let end = if a.make == Make::Disc { "iso" } else { "wim" };
    w.target = if a.add && a.make == Make::Image { a.folder.join(format!("{}.wim", a.file)) } else { free_name(&a.folder, &a.file, end) };
    if a.add && a.make == Make::Image {
        // (says so when it is no image file, or a damaged one)
        if points::of(&w.target)?.iter().any(|p| a.leave_out.iter().any(|k| k != "temp" && k != "logs" && !p.left_out.contains(k))) {
            run.warn(t("Bu dosyadaki daha eski yedeklerde kişisel veriler duruyor.", "Older backups in this file still have the personal things in them."));
        }
    }
    match room(read, to.free, a) {
        Room::No => return Err(Fail::about("disk_full", tf!("{} {} boş", "{} {} free", to.letter, bytes(to.free)))),
        Room::Tight => run.warn(tf!("{} diskinde {} boş, yetmeyebilir.", "{} has {} free, which may not be enough.", to.letter, bytes(to.free))),
        Room::Enough => run.note(tf!("{} diskinde {} boş", "{} has {} free", to.letter, bytes(to.free))),
    }
    if machine::restart_pending() {
        run.warn(t("Windows bir güncelleme için yeniden başlatılmayı bekliyor. Önce yeniden başlatmak daha sağlam bir yedek verir.", "Windows is waiting for a restart to finish an update. Restarting first gives a sounder backup."));
    }
    // A disc needs its image as a file of its own first.
    let need = if a.make == Make::Disc { (read / 2).max(2 << 30) } else { 2 << 30 };
    let mut to_after = to.clone();
    if a.make == Make::Disc {
        to_after.free = to.free.saturating_sub(read / 2);
    }
    let disk = work_disk(&to_after, &machine::drives(), need).ok_or(Fail::key("disk_full"))?;
    w.dir = PathBuf::from(format!("{disk}\\{WORK}"));
    run.undo.later(Undo::WorkDir { path: w.dir.clone() })?;
    safe::work_folder(&w.dir)?;
    std::fs::create_dir(w.dir.join("temp")).map_err(io("work_dir"))?;
    w.date = now();
    w.id = format!("{:x}{:x}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis());
    if a.make == Make::Disc {
        w.image = w.dir.join("yedek.wim");
    } else if a.add {
        w.image = w.target.clone();
        // the old backups in it stay whatever happens from here on
        let as_now = Undo::image(&w.image)?;
        if run.undo.waits_for(&as_now) {
            return Err(Fail::key("work_left").with(w.image.display()));
        }
        w.image_later = Some(run.undo.later(as_now.clone())?);
        crate::undo::put_mark(&w.image, as_now.mark())?;
    } else {
        w.image = PathBuf::from(format!("{}{PART}", w.target.display()));
        w.image_later = Some(run.undo.later(Undo::File { path: w.image.clone() })?);
    }
    crate::undo::sweep(&a.folder);
    Ok(())
}

fn snapshot(a: &Ask, w: &mut Work, run: &Run) -> Res<()> {
    w.device = match shadow::create(&format!("{}\\", a.source)) {
        Ok(s) => {
            w.shadow = Some(run.undo.later(Undo::Shadow { id: s.id.clone() })?);
            s.device
        }
        // a Windows that is not running stands still by itself
        Err(e) if !machine::system_drive().eq_ignore_ascii_case(&a.source) => {
            run.line(format!("  ! {}", e.say()));
            a.source.clone()
        }
        Err(e) => return Err(e),
    };
    w.root = w.dir.join("kaynak");
    run.undo.later(Undo::Link { path: w.root.clone() })?;
    std::os::windows::fs::symlink_dir(format!("{}\\", w.device), &w.root).map_err(io("shadow"))?;
    w.people = traces::people(&w.root)?;
    Ok(())
}

/// The traces that lie in the registry: its files go into the image as clean copies, the old ones never do.
fn sort_out(a: &Ask, w: &mut Work, run: &Run) -> Res<()> {
    w.registry = traces::clean_copies(&w.root, &a.leave_out, &w.people, &w.dir.join("kayitlar"), run)?;
    Ok(())
}

/// Backups in the same folder do not go into the new one.
fn exclude(a: &Ask, w: &Work, run: &Run) -> Exclude {
    let mut more: Vec<String> = Vec::new();
    if a.leave_out.iter().any(|k| k == "files") {
        more = traces::loose(&w.root, &w.people);
        more.iter().for_each(|p| run.line(format!("    – {p}")));
    }
    if letter_of(&a.folder).is_ok_and(|l| l.eq_ignore_ascii_case(&a.source)) {
        let own = points::in_folder(&a.folder).into_iter().map(|f| f.path).chain([w.target.clone()]);
        more.extend(own.map(|p| p.to_string_lossy()[2..].to_string()));
    }
    traces::exclude(&a.leave_out, &w.people).and(more)
}

fn capture(a: &Ask, w: &mut Work, run: &Run) -> Res<()> {
    let out = Arc::new(exclude(a, w, run));
    let link = w.root.display().to_string();
    let ahead = Ahead::start(PathBuf::from(format!("{}\\", w.device)), out.clone(), disks::spins(&a.source));
    let packing = Duration::from_secs(machine::to_read(&a.source) / if a.small { 50 << 20 } else { 150 << 20 });
    let watch = Taking::new(run, vec![link, w.device.clone(), w.device.replace(r"\\?\", r"\\.\")], &out, Some(ahead), packing);
    let temp = w.dir.join("temp");
    let wim = if a.add && a.make == Make::Image { Wim::open_to_change(&w.image, &temp)? } else { Wim::create(&w.image, if a.small { Pack::Small } else { Pack::Fast }, &temp)? };
    // (from the first moment: it holds everything of a Windows)
    safe::read_only_for_others(&w.image);
    // (with the last backslash the content of the snapshot is meant, not the link)
    let image = wim.capture(Path::new(&format!("{}\\", w.root.display())), a.check, &watch).map_err(|e| match watch.strange.lock().unwrap_or_else(|e| e.into_inner()).take() {
        Some(p) => Fail::about("wim_capture", p),
        None => e,
    })?;
    w.index = wim.count();
    w.windows = if machine::system_drive().eq_ignore_ascii_case(&a.source) {
        let win = machine::windows();
        format!("{} {} ({})", win.name, win.release, win.build)
    } else {
        points::windows_of(&image.xml()?)
    };
    say(a, w, &image, false)?;
    clouds(&watch, &image, w, run)?;
    let cloud = watch.cloud.load(Ordering::Relaxed);
    if cloud > 0 {
        run.warn(tf!("Yalnız bulutta duran {} dosya yedeğe girmedi; OneDrive onları yeniden indirir.", "{} files that are only in the cloud are not in the backup; OneDrive brings them down again.", cloud));
    }
    let lost = watch.lost.into_inner().unwrap_or_else(|e| e.into_inner());
    if !lost.is_empty() {
        run.warn(tf!("Okunamayan {} dosya yedeğe girmedi. İlki: {}", "{} files could not be read and are not in the backup. The first: {}", lost.len(), lost[0]));
    }
    Ok(())
}

/// Files of OneDrive and its like that are on this disk: are they in the image with what is in them, or only as links?
/// A few are taken out again and compared, so that nobody finds out years later.
fn clouds(watch: &Taking, image: &crate::wim::Image, w: &Work, run: &Run) -> Res<()> {
    let here = std::mem::take(&mut *watch.here.lock().unwrap_or_else(|e| e.into_inner()));
    let size = |at: &str| w.root.join(&at[1..]).symlink_metadata().map_or(0, |m| m.len());
    let probe = w.dir.join("temp").join("deneme.tmp");
    let some = here.iter().filter(|at| (1..=8 << 20).contains(&size(at))).step_by((here.len() / 5).max(1)).take(5);
    let mut empty = 0;
    for at in some {
        run.check()?;
        let _ = std::fs::remove_file(&probe);
        let same = image.extract(at, &probe).is_ok() && matches!((std::fs::read(&probe), std::fs::read(w.root.join(&at[1..]))), (Ok(a), Ok(b)) if a == b);
        if !same {
            run.line(format!("  ! {at}"));
            empty += 1;
        }
    }
    let _ = std::fs::remove_file(&probe);
    if empty > 0 {
        run.warn(tf!("OneDrive gibi bulut klasörlerindeki {} dosyanın içeriği yedeğe girmemiş olabilir. Bulutta durdukları sürece yeniden inerler.", "The content of {} files in cloud folders such as OneDrive may not be in the backup. As long as they are in the cloud they come down again.", here.len()));
    }
    Ok(())
}

/// What the point is called and what it holds. Only at the very end it says that it is finished.
fn say(a: &Ask, w: &Work, image: &crate::wim::Image, finished: bool) -> Res<()> {
    points::say(image, &Facts { id: &w.id, recovery: false, name: &a.name, date: &w.date, computer: &machine::model(), windows: &w.windows, left_out: &a.leave_out, finished })
}

fn seal(a: &Ask, w: &Work) -> Res<()> {
    let wim = Wim::open_to_change(&w.image, &w.dir.join("temp"))?;
    say(a, w, &wim.image(w.index)?, true)
}

/// The clean registry files: the image is shown as a folder once for them.
fn put_in(w: &mut Work, run: &Run) -> Res<()> {
    let mount = w.dir.join("imaj");
    std::fs::create_dir(&mount).map_err(io("work_dir"))?;
    let wim = Wim::open_to_change(&w.image, &w.dir.join("temp"))?;
    let image = wim.image(w.index)?;
    let later = run.undo.later(Undo::Mounted { dir: mount.clone() })?;
    image.mount(&mount, true, &Bar(run, 0.0, 25.0))?;
    run.check()?;
    traces::put_in(&w.root, &mount, &w.registry)?;
    image.commit(&Bar(run, 25.0, 90.0))?;
    image.unmount(&Bar(run, 90.0, 100.0))?;
    run.undo.forget(later)
}

fn recovery(a: &Ask, w: &mut Work, run: &Run) -> Res<()> {
    let dir = w.dir.join("kurtarma");
    std::fs::create_dir_all(&dir).map_err(io("work_dir"))?;
    let to = dir.join("Winre.wim");
    let from = winre::find(run)?;
    std::fs::File::open(&from).and_then(|mut f| std::io::copy(&mut f, &mut std::fs::File::create(&to)?)).map_err(|e| io("file_read")(e).with(from.display()))?;
    run.percent(30.0);
    let wim = Wim::open_to_change(&w.image, &w.dir.join("temp"))?;
    let image = wim.capture(&dir, a.check, &Bar(run, 30.0, 100.0))?;
    points::say(&image, &Facts { id: &w.id, recovery: true, name: &a.name, date: &w.date, computer: "", windows: "", left_out: &[], finished: true })?;
    w.recovery = wim.count();
    Ok(())
}

/// Everything of a file is on the disk, and Windows forgets what it remembers of it: what is read after this comes from
/// the disk itself. (Opening a file unbuffered that nobody else has open empties its cache.)
pub(crate) fn onto_the_disk(file: &Path) -> Res<()> {
    use std::os::windows::fs::OpenOptionsExt;
    const NO_BUFFERING: u32 = 0x2000_0000;
    let bad = |e: std::io::Error| io("disk_write")(e).with(file.display());
    std::fs::OpenOptions::new().read(true).write(true).open(file).and_then(|f| f.sync_all()).map_err(bad)?;
    std::fs::OpenOptions::new().read(true).custom_flags(NO_BUFFERING).open(file).map(|_| ()).map_err(bad)
}

fn check(w: &Work, run: &Run) -> Res<()> {
    onto_the_disk(&w.image)?;
    if !read_whole(&w.image, run)? {
        run.warn(t("Bu tür imaj dosyası denetlenemiyor.", "This kind of image file cannot be checked."));
    }
    Ok(())
}

/// Every part of an image file, the older points in it too. False: a kind of file that cannot be read this way.
pub(crate) fn read_whole(file: &Path, run: &Run) -> Res<bool> {
    crate::check::whole(file, &mut |p| {
        run.percent(p);
        !run.to_stop()
    })
}

/// The installer that goes onto the disc: it is inside the app itself.
pub type Tool = &'static [u8];

fn disc(a: &Ask, w: &mut Work, tool: Tool, run: &Run) -> Res<()> {
    seal(a, w)?;
    let ground = w.dir.join("disk");
    start::lay_out(&ground)?;
    let exe = w.dir.join(start::TOOL);
    std::fs::write(&exe, tool).map_err(io("work_dir"))?;
    // the started system knows its own disc by a word that is on both
    let id = start::new_id()?;
    std::fs::create_dir_all(ground.join("WinMint")).and_then(|()| std::fs::write(ground.join(start::ID_ON_DISC), &id)).map_err(io("work_dir"))?;
    let boot = ground.join(r"sources\boot.wim");
    std::fs::create_dir_all(ground.join("sources")).map_err(io("work_dir"))?;
    let made = match winre::find(run) {
        Ok(f) => start::system(&f, &exe, &id, &boot, &w.dir, run),
        Err(e) => match &a.setup {
            None => Err(e),
            Some(iso) => {
                let d = iso::Disc::open(iso)?;
                start::system(&d.root().join(r"sources\boot.wim"), &exe, &id, &boot, &w.dir, run)
            }
        },
    };
    made?;
    run.percent(10.0);
    let part = PathBuf::from(format!("{}{PART}", w.target.display()));
    let later = run.undo.later(Undo::File { path: part.clone() })?;
    let _com = iso::Com::start();
    let parts = iso::Parts { ground: &ground, without: Vec::new(), with: vec![(start::IMAGE_ON_DISC.into(), w.image.clone())], label: iso::OURS.into() };
    let sum = iso::write(&parts, &part, &|done, all| {
        run.percent(10.0 + if a.check { 50.0 } else { 90.0 } * done as f64 / all.max(1) as f64);
        !run.control.stopped()
    })?;
    safe::read_only_for_others(&part);
    if a.check {
        onto_the_disk(&part)?;
    }
    if a.check && sum_of(&part, &|d| run.percent(60.0 + 40.0 * d), run)? != sum {
        return Err(Fail::key("copy_broken"));
    }
    finish(&part, &w.target)?;
    run.undo.forget(later)
}

/// The SHA-256 of a file on the disk.
pub fn sum_of(file: &Path, seen: &dyn Fn(f64), run: &Run) -> Res<Vec<u8>> {
    use std::io::Read;
    let bad = |e: std::io::Error| io("file_read")(e).with(file.display());
    let mut f = std::fs::File::open(file).map_err(bad)?;
    let all = f.metadata().map_err(bad)?.len().max(1);
    let mut sum = ring::digest::Context::new(&ring::digest::SHA256);
    let (mut buf, mut done) = (vec![0u8; 4 << 20], 0u64);
    loop {
        run.check()?;
        let n = f.read(&mut buf).map_err(bad)?;
        if n == 0 {
            return Ok(sum.finish().as_ref().to_vec());
        }
        sum.update(&buf[..n]);
        done += n as u64;
        seen(done as f64 / all as f64);
    }
}

fn close(a: &Ask, w: &mut Work, run: &Run) -> Res<()> {
    if a.make == Make::Image {
        seal(a, w)?;
        onto_the_disk(&w.image)?;
        if !a.add {
            finish(&w.image, &w.target)?;
        }
        if a.add {
            crate::undo::take_mark(&w.image);
        }
        if let Some(l) = w.image_later.take() {
            run.undo.forget(l)?;
        }
    }
    safe::read_only_for_others(&w.target);
    let size = w.target.metadata().map(|m| m.len()).unwrap_or(0);
    run.note(format!("{} · {}", w.target.file_name().unwrap_or_default().to_string_lossy(), bytes(size)));
    run.made(&w.target);
    Ok(())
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

/// The steps of the job. `tool`: the installer for a disc.
pub fn steps(a: &Ask, tool: Tool) -> Vec<Step<State>> {
    let mut all = vec![
        step(t("Ön kontrol", "First checks"), 1.0, |s: &mut State, r| look(&s.ask, &mut s.work, r)),
        step(t("Windows'un anlık kopyası", "Snapshot of Windows"), 2.0, |s: &mut State, r| snapshot(&s.ask, &mut s.work, r)),
    ];
    let registry = traces::in_registry(&a.leave_out);
    if registry {
        all.push(step(t("Kişisel izler ayıklanıyor", "Sorting out personal traces"), 2.0, |s: &mut State, r| sort_out(&s.ask, &mut s.work, r)));
    }
    all.push(step(t("Yedek alınıyor", "Making the backup"), if a.small { 90.0 } else { 60.0 }, |s: &mut State, r| capture(&s.ask, &mut s.work, r)));
    if registry {
        all.push(step(t("Temizlenen kayıtlar ekleniyor", "Putting in the cleaned registry"), 6.0, |s: &mut State, r| put_in(&mut s.work, r)));
    }
    if a.recovery {
        // (a computer without one still gets its backup)
        all.push(step(t("Kurtarma ortamı", "Recovery environment"), 3.0, |s: &mut State, r| recovery(&s.ask, &mut s.work, r)).optional());
    }
    if a.check {
        all.push(step(t("Yedek denetleniyor", "Checking the backup"), 18.0, |s: &mut State, r| check(&s.work, r)));
    }
    if a.make == Make::Disc {
        all.push(step(t("Açılır disk yazılıyor", "Writing the disc"), 25.0, move |s: &mut State, r| disc(&s.ask, &mut s.work, tool, r)));
    }
    all.push(step(t("Toparlanıyor", "Tidying up"), 1.0, |s: &mut State, r| close(&s.ask, &mut s.work, r)));
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask() -> Ask {
        Ask {
            source: "C:".into(), folder: r"D:\Yedek".into(), file: "Yedek".into(), make: Make::Image, add: false, name: "Yedek".into(), small: false, check: true, recovery: true,
            leave_out: vec![], setup: None,
        }
    }

    #[test]
    fn names_that_lead_elsewhere_are_refused() {
        for good in ["Yedek", "Yedek 30 Aralık 2026", "Lenovo Yoga (iş)", "v1.2"] {
            assert!(good_name(good), "{good}");
        }
        for bad in ["", " ", r"..\x", "a/b", "C:x", "con", "NUL.wim", "COM1", "x.", "x ", "a?b", "a\"b", "a\nb"] {
            assert!(!good_name(bad), "{bad}");
        }
    }

    #[test]
    fn room_is_judged_by_what_goes_in() {
        const GB: u64 = 1 << 30;
        let a = ask();
        assert_eq!(room(100 * GB, 20 * GB, &a), Room::No);
        assert_eq!(room(100 * GB, 50 * GB, &a), Room::Tight);
        assert_eq!(room(100 * GB, 80 * GB, &a), Room::Enough);
        assert_eq!(room(100 * GB, 20 * GB, &Ask { add: true, ..ask() }), Room::Enough);
        assert_eq!(room(100 * GB, 20 * GB, &Ask { leave_out: vec!["files".into()], ..ask() }), Room::Tight);
    }

    #[test]
    fn a_path_is_the_same_by_the_link_and_by_the_snapshot() {
        let roots = vec![r"D:\WinMint_Work\kaynak".to_string(), r"\\?\GLOBALROOT\Device\HarddiskVolumeShadowCopy3".to_string()];
        assert_eq!(inside(&roots, r"D:\winmint_work\KAYNAK\Users\Ada"), Some(r"\Users\Ada"));
        assert_eq!(inside(&roots, r"\\?\D:\WinMint_Work\kaynak\Users\Ada"), Some(r"\Users\Ada"));
        assert_eq!(inside(&roots, r"\\?\GLOBALROOT\Device\HarddiskVolumeShadowCopy3\pagefile.sys"), Some(r"\pagefile.sys"));
        assert_eq!(inside(&roots, r"E:\Users\Çağrı"), None);
    }

    #[test]
    fn what_is_left_out_and_what_is_forgiven() {
        let (run, _h) = crate::job::tests::a_run();
        let out = traces::exclude(&["browsers".into()], &["Ada".into()]);
        let w = Taking::new(&run, vec![r"D:\WinMint_Work\kaynak".into()], &out, None, Duration::ZERO);
        assert!(!w.takes(r"D:\WinMint_Work\kaynak\pagefile.sys"));
        assert!(!w.takes(r"D:\WinMint_Work\kaynak\Users\Ada\AppData\Local\Google\Chrome\User Data"));
        assert!(w.takes(r"D:\WinMint_Work\kaynak\Users\Ada\AppData\Local\Google\Chrome"));
        assert!(w.takes(r"D:\WinMint_Work\kaynak\Users\Şü"));
        assert!(w.trouble(r"D:\WinMint_Work\kaynak\Users\Ada\bozuk.txt", 1392));
        assert!(!w.trouble(r"D:\WinMint_Work\kaynak\Windows\System32\config\SYSTEM", 5));
        assert_eq!(*w.lost.lock().unwrap(), [r"\users\ada\bozuk.txt"]);
        assert!(!w.packs(r"\Users\Ada\film.MP4") && w.packs(r"\Windows\System32\ntdll.dll") && w.packs(r"\Users\a.zip\b"));
    }

    #[test]
    fn the_first_look_gets_the_part_of_the_bar_it_needs() {
        let s = Duration::from_secs;
        // 5000 files a second: nothing to speak of
        assert_eq!(first_look(150_000, 100_000, s(20), s(600)).round(), 5.0);
        // with an antivirus: as long as the packing
        assert_eq!(first_look(150_000, 5_000, s(20), s(600)).round(), 50.0);
        assert_eq!(first_look(150_000, 1, s(20), s(600)), 70.0);
        assert_eq!(first_look(0, 0, s(20), s(0)), 3.0);
    }

    #[test]
    fn a_name_that_is_taken_gets_a_number() {
        let dir = std::env::temp_dir().join(format!("wm-backup-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(free_name(&dir, "Yedek", "wim"), dir.join("Yedek.wim"));
        std::fs::write(dir.join("Yedek.wim"), b"eski").unwrap();
        assert_eq!(free_name(&dir, "Yedek", "wim"), dir.join("Yedek (2).wim"));
        // and a finished file never takes the place of another
        std::fs::write(dir.join("yeni.winmint"), b"yeni").unwrap();
        assert!(finish(&dir.join("yeni.winmint"), &dir.join("Yedek.wim")).is_err());
        assert_eq!(std::fs::read(dir.join("Yedek.wim")).unwrap(), b"eski");
        finish(&dir.join("yeni.winmint"), &dir.join("Yedek (2).wim")).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_working_folder_goes_where_there_is_room() {
        let d = |l: &str, format: &str, free: u64, removable| machine::Drive { letter: l.into(), label: String::new(), format: format.into(), removable, free, size: free * 2, windows: l == "C:" };
        let all = [d("C:", "NTFS", 50, false), d("D:", "NTFS", 500, false), d("E:", "exFAT", 900, true)];
        assert_eq!(work_disk(&all[1], &all, 100).as_deref(), Some("D:"));
        assert_eq!(work_disk(&all[2], &all, 100).as_deref(), Some("D:"));
        assert_eq!(work_disk(&all[0], &all, 100).as_deref(), Some("D:"));
        assert_eq!(work_disk(&all[2], &all, 5000), None);
    }

    #[test]
    fn the_steps_follow_the_choices() {
        assert_eq!(steps(&Ask { check: false, recovery: false, ..ask() }, b"").len(), 4);
        assert_eq!(steps(&ask(), b"").len(), 6);
        assert_eq!(steps(&Ask { make: Make::Disc, leave_out: vec!["history".into()], ..ask() }, b"").len(), 9);
    }

    #[test]
    fn the_date_is_the_clocks() {
        let n = now();
        assert_eq!((n.len(), &n[4..5], &n[10..11], &n[16..17]), (19, "-", "T", ":"));
    }
}
