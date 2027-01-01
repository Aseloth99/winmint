//! Puts a disc onto a Ventoy drive: one more file there. Nothing else on it is touched, and it needs no administrator
//! rights. (Ventoy starts any ISO that lies on it as a file, so nothing has to be written in a special way.)
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_LOCK_VIOLATION, ERROR_SHARING_VIOLATION};
use windows::Win32::Storage::FileSystem::{MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW};
use windows::core::HSTRING;

use crate::disks::{self, Chosen, Disk};
use crate::fail::{Fail, Res, io, os};
use crate::job::{Run, Step, step};
use crate::lang::{bytes, t};
use crate::machine::{self, Drive};
use crate::undo::{Later, PART, Undo};
use crate::{backup, tf, usb};

/// Ventoy's own small partition behind the big one; its installer makes it the same on every drive.
const OWN_NAME: &str = "VTOYEFI";
const OWN_SIZE: u64 = 32 << 20;
/// Left free beside the disc.
const SPARE: u64 = 32 << 20;
/// What FAT32 cannot hold any more.
const FAT_END: u64 = 4 << 30;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Stick {
    pub number: u32,
    pub mark: String,
    pub model: String,
    /// The big partition, where the discs lie.
    pub drive: Drive,
}

/// The place of the discs on a disk that has Ventoy on it: the partition right before its own, the only one it looks into.
/// (The person may have made others of their own behind it.)
fn home_of(d: &Disk, name: impl Fn(u32) -> Option<String>) -> Option<Drive> {
    let own = d.parts.iter().find(|p| p.size == OWN_SIZE && p.drive.as_ref().is_none_or(|v| v.label == OWN_NAME) && name(p.number).as_deref() == Some(OWN_NAME))?;
    d.parts.iter().find(|p| p.start + p.size == own.start)?.drive.clone()
}

/// The Ventoy drives that are plugged in.
pub fn sticks() -> Vec<Stick> {
    disks::list()
        .into_iter()
        .filter(usb::fits)
        .filter_map(|d| home_of(&d, |n| machine::label_of(&disks::inside(d.number, n))).map(|drive| Stick { number: d.number, mark: d.mark, model: d.model, drive }))
        .collect()
}

/// What is to happen with a file of the same name that is there already.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Same {
    /// Nothing: then nothing is copied either.
    #[default]
    Ask,
    Replace,
    /// The same, and where there is no room for both, the old one may go before the new one is there.
    ReplaceFirst,
    Both,
}

impl Same {
    fn replaces(self) -> bool {
        matches!(self, Same::Replace | Same::ReplaceFirst)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Ask {
    pub iso: PathBuf,
    pub stick: Chosen,
    #[serde(default)]
    pub same: Same,
}

/// How a disc and a drive go together.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Fit {
    Yes,
    /// Only once the old file of the same name is gone.
    Replacing,
    No,
    /// Over 4 GB, and the drive is FAT32.
    Fat,
    /// It lies on this drive already, where Ventoy sees it.
    Here,
    /// The disc is not where it was.
    Gone,
}

pub fn fit(size: u64, old: Option<u64>, drive: &Drive, here: bool) -> Fit {
    if here {
        Fit::Here
    } else if size >= FAT_END && drive.format.to_ascii_uppercase().starts_with("FAT") {
        Fit::Fat
    } else if drive.free >= size + SPARE {
        Fit::Yes
    } else if old.is_some_and(|o| drive.free + o >= size + SPARE) {
        Fit::Replacing
    } else {
        Fit::No
    }
}

/// Where a disc would lie on a drive, and the length and the time of what lies there now.
pub fn there(iso: &Path, root: &Path) -> (PathBuf, Option<std::fs::Metadata>) {
    let to = root.join(iso.file_name().unwrap_or_default());
    let now = to.symlink_metadata().ok();
    (to, now)
}

#[derive(Default)]
struct Work {
    /// Open from the first check to the end: nobody can change or delete it meanwhile, not even this job by another way
    /// to the same file.
    iso: Option<std::fs::File>,
    target: PathBuf,
    size: u64,
    /// The old file has to go before there is room for the new one.
    first: bool,
    later: Option<Later>,
}

pub struct State {
    pub ask: Ask,
    work: Work,
}

impl State {
    pub fn new(ask: Ask) -> State {
        State { ask, work: Work::default() }
    }
}

/// Takes hold of the disc, and reads a little of it: one that lies in the cloud only, or behind a network that is gone,
/// shows here and not when something has been erased for it.
fn take(iso: &Path) -> Res<std::fs::File> {
    use std::io::{Read, Seek};
    use std::os::windows::fs::OpenOptionsExt;
    const READ: u32 = 1;
    let bad = |e: std::io::Error| io("file_read")(e).with(iso.display());
    let mut f = std::fs::OpenOptions::new().read(true).share_mode(READ).open(iso).map_err(bad)?;
    f.read(&mut [0; 4096]).map_err(bad)?;
    f.rewind().map_err(bad)?;
    Ok(f)
}

/// A file that is to give way: that it can is seen now, not after twenty minutes of copying.
fn can_go(file: &Path) -> Res<()> {
    use std::os::windows::fs::OpenOptionsExt;
    const DELETE: u32 = 0x0001_0000;
    let all = 7; // read, write, delete
    if let Ok(mut p) = file.metadata().map(|m| m.permissions())
        && p.readonly()
    {
        // (the person said that it may go)
        #[allow(clippy::permissions_set_readonly_false)]
        p.set_readonly(false);
        let _ = std::fs::set_permissions(file, p);
    }
    std::fs::OpenOptions::new().access_mode(DELETE).share_mode(all).open(file).map(|_| ()).map_err(|e| io("name_busy")(e).with(file.display()))
}

fn the_stick(c: &Chosen) -> Res<Stick> {
    let all = sticks();
    match all.iter().find(|s| s.number == c.number && s.mark == c.mark) {
        Some(s) => Ok(s.clone()),
        None => Err(Fail::key(if all.iter().any(|s| s.number == c.number) { "disk_changed" } else { "disk_gone" })),
    }
}

fn look(a: &Ask, w: &mut Work, run: &Run) -> Res<()> {
    if !a.iso.is_absolute() || !a.iso.extension().is_some_and(|x| x.eq_ignore_ascii_case("iso")) {
        return Err(Fail::key("bad_request"));
    }
    let s = the_stick(&a.stick)?;
    let root = PathBuf::from(format!("{}\\", s.drive.letter));
    // (what an earlier copy was cut off at)
    crate::undo::sweep(&root);
    let drive = machine::drive(&s.drive.letter).ok_or(Fail::key("disk_gone"))?;
    place(a, w, &root, &drive, disks::same_volume(&a.iso, &root))?;
    run.note(format!("{} {} · {}", s.drive.letter, s.model, bytes(w.size)));
    Ok(())
}

fn place(a: &Ask, w: &mut Work, root: &Path, drive: &Drive, here: bool) -> Res<()> {
    let iso = take(&a.iso)?;
    w.size = iso.metadata().map_err(|e| io("file_read")(e).with(a.iso.display()))?.len();
    w.iso = Some(iso);
    let (to, now) = there(&a.iso, root);
    if now.as_ref().is_some_and(|m| !m.is_file()) && a.same.replaces() {
        return Err(Fail::key("bad_request").with(to.display()));
    }
    let old = now.map(|m| m.len()).filter(|_| a.same != Same::Both);
    if old.is_some() && a.same == Same::Ask {
        return Err(Fail::key("name_there").with(to.display()));
    }
    match fit(w.size, old, drive, here) {
        Fit::Here => return Err(Fail::key("disk_iso")),
        Fit::Fat => return Err(Fail::key("disk_fat32").with(&drive.letter)),
        Fit::Gone => return Err(Fail::key("bad_request")),
        Fit::Yes => w.first = false,
        Fit::Replacing if a.same == Same::ReplaceFirst => w.first = true,
        // (nobody was asked whether the old one may go first)
        Fit::No | Fit::Replacing => return Err(Fail::about("disk_full", tf!("{} gerekiyor, {} boş", "{} needed, {} free", bytes(w.size), bytes(drive.free)))),
    }
    if old.is_some() {
        can_go(&to)?;
    }
    w.target = match a.same {
        Same::Both => backup::free_name(root, &a.iso.file_stem().unwrap_or_default().to_string_lossy(), "iso"),
        _ => to,
    };
    Ok(())
}

fn part(w: &Work) -> PathBuf {
    PathBuf::from(format!("{}{PART}", w.target.display()))
}

fn copy(a: &Ask, w: &mut Work, run: &Run) -> Res<()> {
    let part = part(w);
    w.later = Some(run.undo.later(Undo::File { path: part.clone() })?);
    // (a name that the drive does not take, or a drive that takes nothing, shows now and not when something has been erased)
    std::fs::File::create(&part).map_err(|e| io("disk_write")(e).with(part.display()))?;
    if w.first {
        run.line(tf!("  İkisine yer yok, eski dosya önce siliniyor: {}", "  No room for both, the old file goes first: {}", w.target.display()));
        std::fs::remove_file(&w.target).map_err(|e| io("disk_write")(e).with(w.target.display()))?;
        run.if_cut(t("Bellekteki aynı adlı eski dosya silinmişti, yenisi ise tamamlanmadı.", "The old file of the same name was gone already, and the new one was not finished."));
    }
    let (mut done, all) = (0u64, 2 * w.size);
    let mut seen = |n: u64| {
        done += n;
        run.part(done, all);
        run.check()
    };
    let iso = w.iso.as_mut().ok_or(Fail::key("bad_request"))?;
    if usb::copy(iso, &a.iso, &part, &mut seen)? != usb::read_back(&part, &mut seen)? {
        return Err(Fail::key("copy_broken").with(part.display()));
    }
    Ok(())
}

/// Gives the finished copy its name. From here on nothing is taken back any more.
fn settle(a: &Ask, w: &mut Work, run: &Run) -> Res<()> {
    let how = if a.same.replaces() { MOVEFILE_WRITE_THROUGH | MOVEFILE_REPLACE_EXISTING } else { MOVEFILE_WRITE_THROUGH };
    let (from, to) = (HSTRING::from(part(w).as_path()), HSTRING::from(w.target.as_path()));
    let began = Instant::now();
    // SAFETY: strings that live until the call returns.
    while let Err(e) = unsafe { MoveFileExW(&from, &to, how) } {
        // (a virus scanner likes to look at a new file for a moment: twenty minutes of copying are not thrown away for that)
        let held = [ERROR_ACCESS_DENIED, ERROR_SHARING_VIOLATION, ERROR_LOCK_VIOLATION].iter().any(|c| e.code() == c.to_hresult());
        if !held || began.elapsed() > Duration::from_secs(15) {
            return Err(os("disk_write")(e).with(w.target.display()));
        }
        std::thread::sleep(Duration::from_millis(300));
    }
    run.if_cut("");
    run.made(&w.target);
    if let Some(l) = w.later.take() {
        run.undo.forget(l)?;
    }
    // (its name, too, is on the drive before anybody pulls it out)
    if backup::onto_the_disk(&w.target).is_err() {
        run.warn(t("Kopya hazır. Belleği çıkarmadan önce Windows'un “Güvenle Kaldır” seçeneğini kullanın.", "The copy is ready. Use Windows' “Safely Remove” before you pull the drive out."));
    }
    Ok(())
}

pub fn steps() -> Vec<Step<State>> {
    vec![
        step(t("Ön kontrol", "First checks"), 1.0, |s: &mut State, r| look(&s.ask, &mut s.work, r)),
        step(t("Belleğe kopyalanıyor ve denetleniyor", "Copying to the drive and checking"), 98.0, |s: &mut State, r| copy(&s.ask, &mut s.work, r)),
        step(t("Yerine konuyor", "Putting it in its place"), 1.0, |s: &mut State, r| settle(&s.ask, &mut s.work, r)).whole(),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::disks::{Kind, Part};
    use crate::job::{Control, Ended, Event, Listener};
    use std::os::windows::fs::OpenOptionsExt;
    use std::sync::{Arc, Mutex};

    const GB: u64 = 1 << 30;

    fn drive(free: u64, format: &str) -> Drive {
        Drive { letter: "X:".into(), label: "Ventoy".into(), format: format.into(), removable: true, free, size: 64 * GB, windows: false }
    }

    #[test]
    fn a_ventoy_drive_is_known_by_its_own_partition() {
        let part = |number, start, size, drive| Part { number, kind: Kind::Data, size, drive, id: Default::default(), start };
        let disk = |parts| Disk { number: 1, model: "m".into(), bus: "USB", size: 64 * GB, parts, blank: false, ours: false, mark: "k".into(), signature: None };
        let named = |n: u32| (n == 2).then(|| "VTOYEFI".to_string());
        let whole = disk(vec![part(1, 7, 60 * GB, Some(drive(5, "exFAT"))), part(2, 7 + 60 * GB, OWN_SIZE, None)]);
        assert_eq!(home_of(&whole, named).unwrap().letter, "X:");
        // the label of the big one is the person's to change; Ventoy's own says it
        assert!(home_of(&whole, |_| Some("VENTOY".into())).is_none() && home_of(&whole, |_| None).is_none());
        // a bigger one of the person's own behind it is not where Ventoy looks
        let mine = Drive { letter: "Y:".into(), ..drive(5, "NTFS") };
        let more = disk(vec![part(1, 7, 20 * GB, Some(drive(5, "exFAT"))), part(2, 7 + 20 * GB, OWN_SIZE, None), part(3, 30 * GB, 30 * GB, Some(mine))]);
        assert_eq!(home_of(&more, named).unwrap().letter, "X:");
        assert!(home_of(&disk(vec![part(1, 7, 60 * GB, None), part(2, 7 + 60 * GB, OWN_SIZE, None)]), named).is_none(), "no letter");
        assert!(home_of(&disk(vec![part(1, 7, 60 * GB, Some(drive(5, "exFAT"))), part(2, 7 + 60 * GB, 64 << 20, None)]), named).is_none());
    }

    #[test]
    fn room_is_judged_with_and_without_the_old_file() {
        let d = |free| drive(free, "exFAT");
        assert_eq!(fit(20 * GB, None, &d(30 * GB), false), Fit::Yes);
        assert_eq!(fit(20 * GB, Some(18 * GB), &d(30 * GB), false), Fit::Yes);
        assert_eq!(fit(20 * GB, Some(18 * GB), &d(3 * GB), false), Fit::Replacing);
        assert_eq!(fit(20 * GB, None, &d(20 * GB), false), Fit::No, "some room stays");
        assert_eq!(fit(20 * GB, Some(GB), &d(3 * GB), false), Fit::No);
        assert_eq!(fit(20 * GB, None, &drive(30 * GB, "FAT32"), false), Fit::Fat);
        assert_eq!(fit(GB, None, &drive(30 * GB, "FAT32"), false), Fit::Yes);
        assert_eq!(fit(20 * GB, None, &d(0), true), Fit::Here);
    }

    /// The whole job but for the drive: a folder stands for it.
    fn run_in(root: &Path, ask: Ask, free: u64, stop: bool) -> (Ended, String) {
        struct Last(Mutex<(Ended, String)>);
        impl Listener for Last {
            fn hear(&self, e: Event) {
                if let Event::End { how, text, .. } = e {
                    *self.0.lock().unwrap() = (how, text);
                }
            }
        }
        let last = Arc::new(Last(Mutex::new((Ended::Failed, String::new()))));
        let control = Arc::new(Control::default());
        let run = Run::new(control.clone(), crate::undo::Undos::unwritten(), last.clone());
        let root = root.to_path_buf();
        let mut steps = steps();
        steps.truncate(3);
        let (last_one, _) = (steps.pop().unwrap(), steps.pop());
        let steps: Vec<Step<State>> = vec![
            step("a", 1.0, move |s: &mut State, _| place(&s.ask, &mut s.work, &root, &drive(free, "exFAT"), false)),
            step("b", 98.0, move |s: &mut State, r| {
                if stop {
                    control.stop();
                }
                copy(&s.ask, &mut s.work, r)
            }),
            last_one,
        ];
        crate::job::execute("t", steps, &mut State::new(ask), &run);
        let l = last.0.lock().unwrap();
        (l.0, l.1.clone())
    }

    #[test]
    fn a_disc_goes_onto_the_drive_and_nothing_else_changes() {
        let base = std::env::temp_dir().join(format!("wm_ventoy_{}", std::process::id()));
        let root = base.join("bellek");
        std::fs::create_dir_all(&root).unwrap();
        let iso = base.join("Benim Windows'um.iso");
        // (longer than one block, and not a whole number of sectors)
        let new: Vec<u8> = (0..9_000_123u32).map(|i| (i * 31 >> 3) as u8).collect();
        std::fs::write(&iso, &new).unwrap();
        std::fs::write(root.join("Ubuntu.iso"), b"baska").unwrap();
        let ask = |same| Ask { iso: iso.clone(), stick: Chosen { number: 9, mark: "k".into() }, same };
        let there = root.join("Benim Windows'um.iso");
        let names = || {
            let mut l: Vec<_> = std::fs::read_dir(&root).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
            l.sort();
            l
        };

        assert_eq!(run_in(&root, ask(Same::Ask), 9 * GB, false).0, Ended::Done);
        assert!(std::fs::read(&there).unwrap() == new);
        // the same name: nothing happens unasked
        std::fs::write(&there, b"eski").unwrap();
        assert_eq!(run_in(&root, ask(Same::Ask), 9 * GB, false).0, Ended::Failed);
        assert_eq!(std::fs::read(&there).unwrap(), b"eski");
        // both stay
        assert_eq!(run_in(&root, ask(Same::Both), 9 * GB, false).0, Ended::Done);
        assert!(std::fs::read(&there).unwrap() == b"eski" && std::fs::read(root.join("Benim Windows'um (2).iso")).unwrap() == new);
        // stopped on the way: the old one is as it was, and no half file stays
        assert_eq!(run_in(&root, ask(Same::Replace), 9 * GB, true).0, Ended::Stopped);
        assert_eq!(std::fs::read(&there).unwrap(), b"eski");
        assert_eq!(names(), ["Benim Windows'um (2).iso", "Benim Windows'um.iso", "Ubuntu.iso"]);
        // in its place, even where it was not to be written to
        let mut p = std::fs::metadata(&there).unwrap().permissions();
        p.set_readonly(true);
        std::fs::set_permissions(&there, p).unwrap();
        assert_eq!(run_in(&root, ask(Same::Replace), 9 * GB, false).0, Ended::Done);
        assert!(std::fs::read(&there).unwrap() == new);
        // no room for both: the old one goes first, and it is said when the new one is not finished
        std::fs::write(&there, vec![1u8; 40 << 20]).unwrap();
        // (not when that was not said)
        assert_eq!(run_in(&root, ask(Same::Replace), 5 << 20, false).0, Ended::Failed);
        assert_eq!(there.metadata().unwrap().len(), 40 << 20);
        // a disc that cannot be read, or that somebody is writing, costs nothing either
        let busy = std::fs::OpenOptions::new().write(true).open(&iso).unwrap();
        assert_eq!(run_in(&root, ask(Same::ReplaceFirst), 5 << 20, false).0, Ended::Failed);
        drop(busy);
        assert_eq!(there.metadata().unwrap().len(), 40 << 20);
        // nor does an old one that is held: said before anything is copied
        let held = std::fs::OpenOptions::new().read(true).share_mode(1).open(&there).unwrap();
        let (how, text) = run_in(&root, ask(Same::Replace), 9 * GB, false);
        assert!(how == Ended::Failed && text.contains("sanal"), "{text}");
        drop(held);
        // nor does a name that leaves no room for the one it has while it is copied
        let long = base.join(format!("{}.iso", "u".repeat(246)));
        std::fs::write(&long, vec![1u8; 3 << 20]).unwrap();
        let old = root.join(long.file_name().unwrap());
        std::fs::write(&old, vec![2u8; 9 << 20]).unwrap();
        assert_eq!(run_in(&root, Ask { iso: long, ..ask(Same::ReplaceFirst) }, 1 << 20, false).0, Ended::Failed);
        assert_eq!(old.metadata().unwrap().len(), 9 << 20);
        std::fs::remove_file(&old).unwrap();
        let (how, text) = run_in(&root, ask(Same::ReplaceFirst), 5 << 20, true);
        assert!(how == Ended::Stopped && text.len() > 20, "{how:?} {text}");
        assert_eq!(names(), ["Benim Windows'um (2).iso", "Ubuntu.iso"]);
        assert_eq!(std::fs::read(root.join("Ubuntu.iso")).unwrap(), b"baska");
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn the_same_disc_by_another_way_is_never_the_one_that_goes() {
        let base = std::env::temp_dir().join(format!("wm_ventoy_ayni_{}", std::process::id()));
        std::fs::create_dir_all(&base).unwrap();
        let iso = base.join("a.iso");
        std::fs::write(&iso, vec![7u8; 1 << 20]).unwrap();
        // (as if it had been chosen through a share of this very computer: nothing says that it lies here)
        let ask = Ask { iso: iso.clone(), stick: Chosen { number: 9, mark: "k".into() }, same: Same::ReplaceFirst };
        for free in [32 << 20, 40 << 20] {
            assert_eq!(run_in(&base, ask.clone(), free, false).0, Ended::Failed, "{free}");
        }
        assert_eq!(std::fs::read(&iso).unwrap().len(), 1 << 20);
        assert!(crate::undo::left_in(&base).is_empty());
        std::fs::remove_dir_all(&base).unwrap();
    }

    /// Run by hand with a Ventoy drive plugged in; only reads.
    #[test]
    #[ignore]
    fn the_one_that_is_plugged_in() {
        let t = std::time::Instant::now();
        let s = sticks();
        println!("{s:#?} {:?}", t.elapsed());
        assert!(!s.is_empty());
    }
}
