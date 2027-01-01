//! What a job has to take back before it ends: a link, a snapshot, a mounted image, the recovery environment it switched
//! off. The list is on the disk before anything is done, so what a power cut leaves is taken back at the next start.
//!
//! The file is read by the part of WinMint with administrator rights. It lies in a folder only administrators can write
//! to, and every entry is held to what WinMint itself makes (`lawful`): a forged list could not delete anything else.
use std::os::windows::fs::FileTypeExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

use crate::fail::{Fail, Res, io};
use crate::{hive, safe, shadow, tools};

/// The working folder's name, on whichever disk it is.
pub const WORK: &str = "WinMint_Work";
/// The end of the name of a file that is still being written.
pub const PART: &str = ".winmint";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "what", rename_all = "camelCase")]
pub enum Undo {
    /// The recovery environment was switched off for a moment.
    RecoveryOn,
    /// A scheduled task of ours.
    Task { name: String },
    /// A snapshot of a disk.
    Shadow { id: String },
    /// A link to a folder: only the link goes.
    Link { path: PathBuf },
    /// An image shown as a folder.
    Mounted { dir: PathBuf },
    /// A registry file loaded under HKLM.
    Hive { name: String },
    /// The working folder with everything in it.
    WorkDir { path: PathBuf },
    /// A half written file.
    File { path: PathBuf },
    /// A drive letter given for the time of a job, on this disk (`disks::make_of`).
    Letter { letter: char, disk: String },
    /// An image file something is being added to: new things go behind its old end, so with the old head (where the
    /// lists are) and the old length it is again what it was, to the byte. `mark` lies beside the file (`put_mark`)
    /// for as long as that is true.
    Image { path: PathBuf, length: u64, head: String, mark: String },
}

/// The head of an image file (wimgapi.h: 208 bytes).
const HEAD: usize = 208;
const MAGIC: &[u8] = b"MSWIM\0\0\0";

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    (s.len() == HEAD * 2 && s.is_ascii()).then(|| (0..HEAD).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).ok()).collect()).flatten()
}

/// Beside an image file while something is being added to it. Whoever adds next, on this computer or another, puts a
/// mark of its own there: an old list that comes back to the file (after a disk was away, say) then leaves it alone.
fn mark_of(image: &Path) -> PathBuf {
    let mut s = image.as_os_str().to_owned();
    s.push(".adding");
    s.into()
}

/// After it is on the list, before the first change.
pub fn put_mark(image: &Path, mark: &str) -> Res<()> {
    use std::io::Write;
    use std::os::windows::fs::OpenOptionsExt;
    const HIDDEN: u32 = 2;
    let at = mark_of(image);
    let _ = std::fs::remove_file(&at);
    std::fs::OpenOptions::new().write(true).create_new(true).attributes(HIDDEN).open(&at).and_then(|mut f| f.write_all(mark.as_bytes()).and_then(|()| f.sync_all())).map_err(|e| io("disk_write")(e).with(at.display()))
}

/// The file is finished, or is again what it was.
pub fn take_mark(image: &Path) {
    let _ = std::fs::remove_file(mark_of(image));
}

impl Undo {
    /// Before anything is added to this image file.
    pub fn image(path: &Path) -> Res<Undo> {
        use std::io::Read;
        let bad = |e: std::io::Error| io("file_read")(e).with(path.display());
        let mut f = std::fs::File::open(path).map_err(bad)?;
        let mut head = [0u8; HEAD];
        f.read_exact(&mut head).map_err(bad)?;
        if !head.starts_with(MAGIC) {
            return Err(Fail::key("wim_image").with(path.display()));
        }
        // (by the disk's own name: after a restart an external disk may have another letter)
        let s = path.to_string_lossy();
        let named = s.get(..3).and_then(crate::machine::volume_of).map(|v| PathBuf::from(format!("{v}{}", &s[3..])));
        let mut mark = [0u8; 16];
        ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut mark).map_err(|_| Fail::key("work_dir"))?;
        Ok(Undo::Image { path: named.unwrap_or_else(|| path.into()), length: f.metadata().map_err(bad)?.len(), head: hex(&head), mark: hex(&mark) })
    }

    pub fn mark(&self) -> &str {
        if let Undo::Image { mark, .. } = self { mark } else { "" }
    }
}

fn as_it_was(path: &Path, length: u64, head: &[u8], mark: &str) -> Res<()> {
    use std::io::{Read, Seek, Write};
    let bad = |e: std::io::Error| io("disk_write")(e).with(path.display());
    let mut f = match std::fs::OpenOptions::new().read(true).write(true).open(path) {
        Ok(f) => f,
        // (gone for good, or on a disk that is not connected now?)
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let root = path.ancestors().last().unwrap_or(path);
            return if root.is_dir() { Ok(()) } else { Err(Fail::key("disk_gone").with(path.display())) };
        }
        Err(e) => return Err(bad(e)),
    };
    // nothing was begun, or something else was added since and is finished
    match std::fs::read(mark_of(path)) {
        Ok(m) if m == mark.as_bytes() => {}
        Ok(_) => return Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(bad(e)),
    }
    let mut now = [0u8; 8];
    f.read_exact(&mut now).map_err(bad)?;
    if now != MAGIC || f.metadata().map_err(bad)?.len() < length {
        return Ok(()); // another file by now
    }
    f.set_len(length).map_err(bad)?;
    f.rewind().map_err(bad)?;
    f.write_all(head).map_err(bad)?;
    f.sync_all().map_err(bad)?;
    take_mark(path);
    Ok(())
}

/// Throws away files another run was cut off at, where no list knows them (a job without administrator rights keeps
/// its list in memory). One that is being written now cannot be opened alone.
pub fn sweep(folder: &Path) {
    for (p, _) in left_in(folder) {
        let _ = std::fs::remove_file(&p);
    }
}

/// What `sweep` would throw away, and how much room each takes.
pub fn left_in(folder: &Path) -> Vec<(PathBuf, u64)> {
    use std::os::windows::fs::OpenOptionsExt;
    let mut all = Vec::new();
    for p in std::fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path()) {
        let ours = last_name(&p).strip_suffix(PART).map(str::to_ascii_lowercase).is_some_and(|n| n.ends_with(".wim") || n.ends_with(".iso"));
        if ours
            && let Ok(m) = p.symlink_metadata()
            && m.is_file()
            && std::fs::OpenOptions::new().read(true).share_mode(0).open(&p).is_ok()
        {
            all.push((p, m.len()));
        }
    }
    all
}

fn last_name(p: &Path) -> String {
    p.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

fn in_work(p: &Path) -> bool {
    p.is_absolute() && !p.components().any(|c| matches!(c, std::path::Component::ParentDir)) && p.parent().is_some_and(|d| last_name(d) == WORK)
}

impl Undo {
    /// Only what WinMint makes itself.
    fn lawful(&self) -> bool {
        match self {
            Undo::RecoveryOn => true,
            Undo::Task { name } => name.starts_with("WinMint") && name.chars().all(|c| c.is_ascii_alphanumeric()),
            Undo::Shadow { id } => id.len() == 38 && id.starts_with('{') && id.ends_with('}') && id[1..37].chars().all(|c| c.is_ascii_hexdigit() || c == '-'),
            Undo::Link { path } | Undo::Mounted { dir: path } => in_work(path),
            Undo::Hive { name } => name.starts_with(hive::PREFIX) && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'),
            // X:\WinMint_Work, nothing deeper
            Undo::WorkDir { path } => last_name(path) == WORK && path.parent().is_some_and(|d| d.parent().is_none()),
            Undo::File { path } => path.is_absolute() && last_name(path).ends_with(PART) && !path.components().any(|c| matches!(c, std::path::Component::ParentDir)),
            Undo::Letter { letter, disk } => letter.is_ascii_uppercase() && !crate::machine::system_drive().starts_with(*letter) && disk.contains('|'),
            Undo::Image { path, length, head, mark } => {
                mark.len() == 32
                    && path.is_absolute()
                    && !path.components().any(|c| matches!(c, std::path::Component::ParentDir))
                    && path.extension().is_some_and(|x| x.eq_ignore_ascii_case("wim"))
                    && *length >= HEAD as u64
                    && unhex(head).is_some_and(|h| h.starts_with(MAGIC))
            }
        }
    }

    fn act(&self) -> Res<()> {
        match self {
            Undo::RecoveryOn => tools::quiet("reagentc.exe", &["/enable"]),
            Undo::Task { name } => tools::quiet("schtasks.exe", &["/delete", "/tn", name, "/f"]),
            Undo::Shadow { id } => shadow::delete(id),
            Undo::Link { path } => match path.symlink_metadata() {
                Err(_) => Ok(()),
                Ok(m) if m.file_type().is_symlink() => std::fs::remove_dir(path).map_err(io("work_left")),
                Ok(_) => Err(Fail::key("work_left")),
            },
            Undo::Mounted { dir } => {
                let used = std::fs::read_dir(dir).map(|mut l| l.next().is_some()).unwrap_or(false);
                let done = if used { tools::quiet("dism.exe", &["/English", "/Unmount-Image", &format!("/MountDir:{}", dir.display()), "/Discard"]) } else { Ok(()) };
                // (after a power cut Windows still has it on its list of open images, and would not open one here again)
                let _ = tools::quiet("dism.exe", &["/English", "/Cleanup-Mountpoints"]);
                done
            }
            Undo::Hive { name } => hive::unload(name),
            Undo::WorkDir { path } => remove_tree(path),
            Undo::File { path } => match std::fs::remove_file(path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(io("work_left")(e)),
                _ => Ok(()),
            },
            Undo::Image { path, length, head, mark } => as_it_was(path, *length, &unhex(head).ok_or(Fail::key("bad_request"))?, mark),
            Undo::Letter { letter, disk } => {
                use windows::Win32::Storage::FileSystem::DeleteVolumeMountPointW;
                use windows::core::HSTRING;
                let root = format!("{letter}:\\");
                // (it can be somebody else's by now)
                let ours = || crate::disks::letter_on(*letter, disk);
                // SAFETY: a string that lives until the call returns.
                if !ours() || unsafe { DeleteVolumeMountPointW(&HSTRING::from(root.as_str())) }.is_ok() {
                    return Ok(());
                }
                // the letter of a boot partition is no mount point like the others: only diskpart takes it back
                let script = safe::own_folder()?.join("harf.txt");
                std::fs::write(&script, format!("select volume {letter}\r\nremove letter={letter}\r\nexit\r\n")).map_err(io("work_dir"))?;
                let done = tools::quiet("diskpart.exe", &["/s", &script.display().to_string()]);
                let _ = std::fs::remove_file(&script);
                if ours() { Err(done.err().unwrap_or(Fail::key("letter_left")).with(&root)) } else { Ok(()) }
            }
        }
    }
}

/// A folder with everything in it, links as links. Another program (a virus scanner) may hold a file for a moment.
pub fn remove_tree(path: &Path) -> Res<()> {
    let mut last = None;
    for wait in [0, 200, 500, 1000, 2000] {
        std::thread::sleep(std::time::Duration::from_millis(wait));
        writable(path);
        match std::fs::remove_dir_all(path) {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            // (the small Windows of a disc does not know the way `remove_dir_all` goes; nobody else is at work there)
            Err(e) if e.raw_os_error() == Some(windows::Win32::Foundation::ERROR_INVALID_PARAMETER.0 as i32) => match one_by_one(path) {
                Ok(()) => return Ok(()),
                Err(e) => last = Some(e),
            },
            Err(e) => last = Some(e),
        }
    }
    Err(last.map(io("work_left")).unwrap_or(Fail::key("work_left")).with(path.display()))
}

fn one_by_one(dir: &Path) -> std::io::Result<()> {
    for e in std::fs::read_dir(dir)? {
        let path = e?.path();
        let m = path.symlink_metadata()?;
        if !m.is_dir() && !m.file_type().is_symlink_dir() {
            std::fs::remove_file(&path)?;
        } else if m.file_type().is_symlink() {
            std::fs::remove_dir(&path)?;
        } else {
            one_by_one(&path)?;
        }
    }
    std::fs::remove_dir(dir)
}

/// Files of an install disc are read-only; some file systems then refuse to delete them.
fn writable(dir: &Path) {
    // (a link in its place leads somewhere else)
    if !dir.symlink_metadata().is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink()) {
        return;
    }
    let Ok(list) = std::fs::read_dir(dir) else { return };
    for e in list.flatten() {
        let Ok(m) = e.path().symlink_metadata() else { continue };
        if m.is_dir() && !m.file_type().is_symlink() {
            writable(&e.path());
        } else if m.permissions().readonly() {
            let mut p = m.permissions();
            #[allow(clippy::permissions_set_readonly_false)] // Windows: only the attribute
            p.set_readonly(false);
            let _ = std::fs::set_permissions(e.path(), p);
        }
    }
}

/// The list, newest last.
pub struct Undos {
    file: Option<PathBuf>,
    list: Mutex<Vec<(u64, Undo)>>,
    next: AtomicU64,
}

/// One entry; it is taken back at the end of the job unless `Undos::now` did it before.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Later(u64);

impl Undos {
    /// Only in memory (tests, and jobs that have nothing to take back).
    pub fn unwritten() -> Undos {
        Undos { file: None, list: Mutex::default(), next: AtomicU64::new(1) }
    }

    /// In WinMint's own folder. What an earlier run left there is still in the list.
    pub fn written() -> Res<Undos> {
        let file = safe::own_folder()?.join(FILE);
        let left = read(&file);
        let next = AtomicU64::new(left.len() as u64 + 1);
        Ok(Undos { file: Some(file), list: Mutex::new(left.into_iter().zip(1..).map(|(u, i)| (i, u)).collect()), next })
    }

    /// What could not be taken back is tried again when WinMint is opened next.
    pub fn is_written(&self) -> bool {
        self.file.is_some()
    }

    fn list(&self) -> std::sync::MutexGuard<'_, Vec<(u64, Undo)>> {
        self.list.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn write(&self, list: &[(u64, Undo)]) -> Res<()> {
        let Some(file) = &self.file else { return Ok(()) };
        if list.is_empty() {
            return match std::fs::remove_file(file) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(io("work_dir")(e)),
                _ => Ok(()),
            };
        }
        let plain: Vec<&Undo> = list.iter().map(|u| &u.1).collect();
        let new = file.with_extension("new");
        let done = std::fs::File::create(&new).and_then(|mut f| {
            use std::io::Write;
            f.write_all(&serde_json::to_vec(&plain).unwrap_or_default())?;
            f.sync_all()
        });
        done.map_err(io("work_dir"))?;
        use windows::Win32::Storage::FileSystem::{MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW};
        use windows::core::HSTRING;
        // (on the disk, not only on its way there: what follows may be cut off at any moment)
        // SAFETY: strings that live until the call returns.
        unsafe { MoveFileExW(&HSTRING::from(new.as_path()), &HSTRING::from(file.as_path()), MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH) }.map_err(crate::fail::os("work_dir"))
    }

    /// Say it BEFORE doing the thing: undoing something that never came to be is harmless.
    pub fn later(&self, u: Undo) -> Res<Later> {
        debug_assert!(u.lawful(), "{u:?}");
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let mut list = self.list();
        list.push((id, u));
        self.write(&list)?;
        Ok(Later(id))
    }

    /// Takes one thing back now, as a part of the job.
    pub fn now(&self, l: Later) -> Res<()> {
        let Some(u) = self.list().iter().find(|e| e.0 == l.0).map(|e| e.1.clone()) else { return Ok(()) };
        u.act()?;
        self.forget(l)
    }

    /// It has gone its way (the finished file has its real name).
    pub fn forget(&self, l: Later) -> Res<()> {
        let mut list = self.list();
        list.retain(|e| e.0 != l.0);
        self.write(&list)
    }

    /// Is something still to be taken back from this image file? (Then nothing may be added to it.)
    pub fn waits_for(&self, image: &Undo) -> bool {
        let name = |u: &Undo| if let Undo::Image { path, .. } = u { Some(path.to_string_lossy().to_lowercase()) } else { None };
        let mine = name(image);
        self.list().iter().any(|u| name(&u.1).is_some() && name(&u.1) == mine)
    }

    pub fn is_empty(&self) -> bool {
        self.list().is_empty()
    }

    /// Takes everything back, newest first. Returns how much would not go: that stays in the list.
    pub fn roll_back(&self, say: &dyn Fn(&str)) -> usize {
        let all: Vec<(u64, Undo)> = self.list().iter().rev().cloned().collect();
        for (id, u) in all {
            match u.act() {
                Ok(()) => {
                    let _ = self.forget(Later(id));
                }
                Err(e) => say(&e.say()),
            }
        }
        self.list().len()
    }
}

const FILE: &str = "yarim.json";

fn read(file: &Path) -> Vec<Undo> {
    let list: Vec<Undo> = std::fs::read(file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    list.into_iter().filter(Undo::lawful).collect()
}

/// Did an earlier run end in the middle? (Anyone may ask; only the part with administrator rights takes it back.)
pub fn something_left() -> bool {
    safe::own_path().is_some_and(|d| d.join(FILE).is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_goes_one_by_one_too_and_what_its_links_lead_to_stays() {
        let dir = std::env::temp_dir().join(format!("wm-one-{}", std::process::id()));
        let (work, outside) = (dir.join("work"), dir.join("outside"));
        std::fs::create_dir_all(work.join(r"a\b")).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("stays.txt"), "x").unwrap();
        std::fs::write(work.join(r"a\b\c.txt"), "x").unwrap();
        assert!(std::process::Command::new("cmd").args(["/c", "mklink", "/j"]).arg(work.join("link")).arg(&outside).output().unwrap().status.success());
        one_by_one(&work).unwrap();
        assert!(!work.exists() && outside.join("stays.txt").is_file());
        remove_tree(&dir).unwrap();
    }

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("wm_undo_{}_{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn undos(file: PathBuf) -> Undos {
        Undos { list: Mutex::new(read(&file).into_iter().zip(1..).map(|(u, i)| (i, u)).collect()), file: Some(file), next: AtomicU64::new(100) }
    }

    #[test]
    fn only_what_winmint_makes_may_be_taken_back() {
        let yes = [
            Undo::WorkDir { path: r"C:\WinMint_Work".into() },
            Undo::Link { path: r"D:\WinMint_Work\golge".into() },
            Undo::File { path: r"E:\Yedek\Windows.iso.winmint".into() },
            Undo::Shadow { id: "{12345678-ABCD-ef01-2345-6789abcdef01}".into() },
            Undo::Task { name: "WinMintSistem".into() },
            Undo::Hive { name: "WINMINT_1a2b".into() },
            Undo::Letter { letter: 'S', disk: "Samsung 990|S5|1000204886016".into() },
        ];
        assert!(yes.iter().all(Undo::lawful));
        let no = [
            Undo::WorkDir { path: r"C:\Windows".into() },
            Undo::WorkDir { path: r"C:\Users\WinMint_Work".into() },
            Undo::WorkDir { path: r"C:\WinMint_Work\..\Windows".into() },
            Undo::Link { path: r"C:\WinMint_Work\..\Users".into() },
            Undo::Link { path: r"C:\Users".into() },
            Undo::File { path: r"C:\Windows\explorer.exe".into() },
            Undo::File { path: r"C:\x\..\Windows\a.winmint".into() },
            Undo::Shadow { id: "x' OR 1=1".into() },
            Undo::Task { name: r"Microsoft\Windows\x".into() },
            Undo::Task { name: "WinMint x".into() },
            Undo::Hive { name: "SOFTWARE".into() },
            Undo::Letter { letter: crate::machine::system_drive().chars().next().unwrap(), disk: "Samsung 990|S5|1000204886016".into() },
            Undo::Letter { letter: 'S', disk: "".into() },
        ];
        assert!(!no.iter().any(Undo::lawful));
    }

    #[test]
    fn the_list_is_on_the_disk_until_it_is_worked_off() {
        let d = temp("list");
        let file = d.join("yarim.json");
        let half = d.join("a.iso.winmint");
        std::fs::write(&half, "x").unwrap();
        {
            let u = undos(file.clone());
            u.later(Undo::File { path: half.clone() }).unwrap();
            let l = u.later(Undo::File { path: d.join("b.iso.winmint") }).unwrap();
            u.forget(l).unwrap();
        } // the power goes
        let again = undos(file.clone());
        assert!(!again.is_empty() && file.is_file());
        assert_eq!(again.roll_back(&|_| {}), 0);
        assert!(!half.exists() && !file.exists());
    }

    #[test]
    fn forged_entries_are_not_read() {
        let d = temp("forged");
        let file = d.join("yarim.json");
        std::fs::write(&file, r#"[{"what":"workDir","path":"C:\\Windows"},{"what":"file","path":"C:\\a.winmint"}]"#).unwrap();
        assert_eq!(read(&file), [Undo::File { path: r"C:\a.winmint".into() }]);
    }

    #[test]
    fn a_tree_goes_with_read_only_files_and_leaves_what_links_point_to() {
        let d = temp("tree");
        let (work, other) = (d.join("w"), d.join("other"));
        std::fs::create_dir_all(work.join("a/b")).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(other.join("mine.txt"), "x").unwrap();
        let ro = work.join("a/b/ro.txt");
        std::fs::write(&ro, "x").unwrap();
        let mut p = ro.metadata().unwrap().permissions();
        p.set_readonly(true);
        std::fs::set_permissions(&ro, p).unwrap();
        // (a junction needs no rights, a symbolic link does)
        let st = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(work.join("link")).arg(&other).output().unwrap();
        assert!(st.status.success());
        remove_tree(&work).unwrap();
        assert!(!work.exists() && other.join("mine.txt").exists());
    }

    #[test]
    fn an_image_file_is_again_what_it_was() {
        let dir = std::env::temp_dir().join(format!("wm_image_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.wim");
        let mut old = MAGIC.to_vec();
        old.extend((0..5000u32).map(|i| i as u8));
        std::fs::write(&file, &old).unwrap();
        let u = Undo::image(&file).unwrap();
        assert!(u.lawful(), "{u:?}");
        let Undo::Image { path, length, .. } = &u else { panic!() };
        assert!(path.to_string_lossy().starts_with(r"\\?\Volume{") && *length == old.len() as u64);
        // something is added, the head shows to it, and the power goes
        let mut new = old.clone();
        new[40..60].fill(0xAA);
        new.extend([7; 3000]);
        std::fs::write(&file, &new).unwrap();
        u.act().unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), new, "nothing was begun: the mark is not there");
        put_mark(&file, "somebody else's").unwrap();
        u.act().unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), new, "somebody else has added to it since");
        put_mark(&file, u.mark()).unwrap();
        u.act().unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), old);
        assert!(!mark_of(&file).exists());
        put_mark(&file, u.mark()).unwrap();
        // another file of that name is left alone, and one that is gone is no trouble
        std::fs::write(&file, b"something else entirely").unwrap();
        u.act().unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), b"something else entirely");
        std::fs::remove_file(&file).unwrap();
        u.act().unwrap();
        // on a disk that is not there now it stays on the list
        let Undo::Image { length, head, mark, .. } = u else { panic!() };
        let away = Undo::Image { path: r"\\?\Volume{00000000-0000-0000-0000-000000000000}\a.wim".into(), length, head, mark: mark.clone() };
        assert!(away.lawful() && away.act().unwrap_err().is("disk_gone"));
        for bad in [Undo::Image { path: file.clone(), length: 5, head: hex(&old[..HEAD]), mark: mark.clone() }, Undo::Image { path: dir.join("a.exe"), length: 500, head: hex(&old[..HEAD]), mark: mark.clone() }, Undo::Image { path: file, length: 500, head: hex(&[0; HEAD]), mark }] {
            assert!(!bad.lawful(), "{bad:?}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn only_our_own_unfinished_files_are_swept() {
        let dir = std::env::temp_dir().join(format!("wm_sweep_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for n in ["a.iso.winmint", "b.wim.winmint", "c.winmint", "d.iso", "e.txt.winmint"] {
            std::fs::write(dir.join(n), "x").unwrap();
        }
        let busy = std::fs::File::open(dir.join("b.wim.winmint")).unwrap();
        sweep(&dir);
        let left = || {
            let mut l: Vec<String> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
            l.sort();
            l
        };
        assert_eq!(left(), ["b.wim.winmint", "c.winmint", "d.iso", "e.txt.winmint"]);
        drop(busy);
        sweep(&dir);
        assert_eq!(left(), ["c.winmint", "d.iso", "e.txt.winmint"]);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
