//! Puts a backup onto a disk so that it starts: the partitions, the files, the boot entry, the recovery environment, and
//! the few things in the registry that still belong to the old disk and the old board. It runs in the system the disc
//! starts (`wm-setup`), and in a running Windows for a second disk.
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::backup::Bar;
use crate::disks::{self, Chosen, Disk, Home, Kind};
use crate::fail::{Fail, Res, io};
use crate::hive::Hive;
use crate::job::{Run, Step, step};
use crate::lang::{bytes, t};
use crate::points::{self, Point};
use crate::tools::{self, Says};
use crate::undo::{Undo, Undos, WORK};
use crate::wim::Wim;
use crate::{machine, safe, tf};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Ask {
    pub image: PathBuf,
    pub index: u32,
    pub disk: Chosen,
    /// Another name for the computer (when the old one goes on living beside it).
    pub computer: Option<String>,
    /// Folders with drivers (.inf) the new computer needs.
    pub drivers: Vec<PathBuf>,
    /// Read the whole backup before the disk is erased: a damaged one must not cost what is on it.
    #[serde(default = "yes")]
    pub check: bool,
}

fn yes() -> bool {
    true
}

/// 300 MB: enough on disks with 4K sectors too.
const BOOT_MB: u64 = 300;
/// The recovery environment has grown to 600 MB, and its updates want 250 MB beside it.
const RECOVERY_MB: u64 = 1000;

/// A computer's name as the network takes it.
pub fn good_computer(name: &str) -> bool {
    (1..=15).contains(&name.len()) && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') && !name.starts_with('-') && !name.ends_with('-') && !name.chars().all(|c| c.is_ascii_digit())
}

/// How this computer starts.
pub fn uefi() -> bool {
    use windows::Win32::System::SystemInformation::{FIRMWARE_TYPE, FirmwareTypeBios, GetFirmwareType};
    let mut kind = FIRMWARE_TYPE::default();
    // SAFETY: a value of ours.
    unsafe { GetFirmwareType(&mut kind) }.is_ok() && kind != FirmwareTypeBios
}

/// The letters the new partitions have while we work on them.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Letters {
    boot: char,
    windows: char,
    recovery: char,
}

fn letters(taken: &[String]) -> Option<Letters> {
    let mut free = "WSRVUTQPONMLKJIHGFED".chars().filter(|c| !taken.iter().any(|t| t.starts_with(*c)));
    Some(Letters { windows: free.next()?, boot: free.next()?, recovery: free.next()? })
}

/// What diskpart is told.
fn script(disk: u32, uefi: bool, recovery: bool, l: Letters) -> String {
    let mut s = format!("select disk {disk}\r\nattributes disk clear readonly noerr\r\nonline disk noerr\r\nclean\r\n");
    if uefi {
        s += &format!("convert gpt\r\ncreate partition efi size={BOOT_MB}\r\nformat quick fs=fat32 label=\"System\"\r\nassign letter={}\r\ncreate partition msr size=16\r\n", l.boot);
    } else {
        s += &format!("convert mbr\r\ncreate partition primary size={BOOT_MB}\r\nformat quick fs=ntfs label=\"System\"\r\nassign letter={}\r\nactive\r\n", l.boot);
    }
    s += "create partition primary\r\n";
    if recovery {
        s += &format!("shrink minimum={RECOVERY_MB}\r\n");
    }
    s += &format!("format quick fs=ntfs label=\"Windows\"\r\nassign letter={}\r\n", l.windows);
    if recovery {
        s += &format!("create partition primary\r\nformat quick fs=ntfs label=\"Recovery\"\r\nassign letter={}\r\n", l.recovery);
        s += if uefi { "set id=\"de94bba4-06d1-4d40-a16a-bfd50179d6ac\"\r\ngpt attributes=0x8000000000000001\r\n" } else { "set id=27\r\n" };
    }
    s + "exit\r\n"
}

/// The chosen disk, if it is still the one that was shown and may be erased. `kept`: see `disks::refusal`.
pub(crate) fn the_disk(all: Vec<Disk>, chosen: &Chosen, kept: &[Home], why: &'static str) -> Res<Disk> {
    let d = all.into_iter().find(|d| d.number == chosen.number).ok_or(Fail::key("disk_gone"))?;
    if d.mark != chosen.mark {
        return Err(Fail::key("disk_changed"));
    }
    disks::refusal(&d, kept, why).map_or(Ok(d), Err)
}

/// Where the things lie that are needed after the disk is empty.
fn kept(a: &Ask) -> Vec<Home> {
    std::iter::once(&a.image).chain(&a.drivers).map(|p| disks::home(p)).collect()
}

/// What a disk has to hold.
pub fn needs(p: &Point) -> u64 {
    p.bytes + p.bytes / 20 + (2 << 30) + ((BOOT_MB + if p.recovery > 0 { RECOVERY_MB } else { 0 }) << 20)
}

#[derive(Default)]
struct Work {
    dir: PathBuf,
    point: Option<Point>,
    letters: Option<Letters>,
    uefi: bool,
}

impl Work {
    fn letters(&self) -> Res<Letters> {
        self.letters.ok_or(Fail::key("bad_request"))
    }

    fn windows(&self) -> Res<PathBuf> {
        Ok(PathBuf::from(format!("{}:\\", self.letters()?.windows)))
    }

    fn point(&self) -> Res<&Point> {
        self.point.as_ref().ok_or(Fail::key("no_point"))
    }
}

fn look(a: &Ask, w: &mut Work, run: &Run) -> Res<()> {
    if a.computer.as_deref().is_some_and(|n| !good_computer(n)) {
        return Err(Fail::key("name_bad"));
    }
    let p = points::of(&a.image)?.into_iter().find(|p| p.index == a.index).ok_or(Fail::key("no_point"))?;
    let disk = the_disk(disks::list(), &a.disk, &kept(a), "disk_image")?;
    run.line(if p.name == p.windows { format!("  {}", p.name) } else { format!("  {} · {}", p.name, p.windows) });
    if disk.size < needs(&p) {
        return Err(Fail::about("disk_small", tf!("{} gerekiyor, disk {}", "{} needed, the disk has {}", bytes(needs(&p)), bytes(disk.size))));
    }
    w.uefi = uefi();
    if disk.bus == "USB" {
        run.warn(t("Bu disk USB ile bağlı. Windows ancak bilgisayarın içine takılınca başlar.", "This disk is connected by USB. Windows starts only once it is built into a computer."));
    } else {
        run.note(format!("{} · {}", disk.model, bytes(disk.size)));
    }
    w.dir = PathBuf::from(format!("{}\\{WORK}", machine::system_drive()));
    run.undo.later(Undo::WorkDir { path: w.dir.clone() })?;
    safe::work_folder(&w.dir)?;
    std::fs::create_dir(w.dir.join("temp")).map_err(io("work_dir"))?;
    w.point = Some(p);
    Ok(())
}

/// Runs a script of ours that erases a disk. `still`: the last look at it, after nobody can take its place any more. A
/// drive that was in use a moment ago may refuse the first time; every script begins with `clean`, so it can simply run
/// again.
pub(crate) fn diskpart(run: &Run, disk: u32, script: &Path, still: &dyn Fn() -> Res<()>) -> Res<u32> {
    let held = disks::hold(disk)?;
    still()?;
    let mut code = 0;
    for n in 0..4 {
        if n > 0 {
            run.line(format!("  ! diskpart: {code}, {n}/3"));
            for _ in 0..10 * n {
                run.check()?;
                std::thread::sleep(std::time::Duration::from_millis(200));
            }
        }
        held.there()?;
        code = tools::run(run, "diskpart.exe", &["/s", &script.display().to_string()], Says::Oem, &mut |x| run.line(format!("    {x}")))?;
        if code == 0 {
            break;
        }
    }
    Ok(code)
}

fn erase(a: &Ask, w: &mut Work, run: &Run) -> Res<()> {
    let taken: Vec<String> = used_letters();
    let l = letters(&taken).ok_or(Fail::key("bad_request"))?;
    let recovery = w.point()?.recovery > 0;
    let file = w.dir.join("disk.txt");
    std::fs::write(&file, script(a.disk.number, w.uefi, recovery, l)).map_err(io("work_dir"))?;
    // (they are free now; on this disk they are ours whenever the job ends, or is cut off)
    let on = disks::make_of(&a.disk.mark);
    for letter in [Some(l.boot), recovery.then_some(l.recovery)].into_iter().flatten() {
        run.undo.later(Undo::Letter { letter, disk: on.into() })?;
    }
    run.if_cut(t("Diskteki kurulum yarım kaldı ve başlamaz; yeniden kurun.", "The installation on the disk is unfinished and does not start; install it again."));
    let code = diskpart(run, a.disk.number, &file, &|| the_disk(disks::list(), &a.disk, &kept(a), "disk_image").map(|_| ()))?;
    if code != 0 {
        return Err(Fail::code("disk_prepare", code));
    }
    w.letters = Some(l);
    if [Some(l.boot), Some(l.windows), recovery.then_some(l.recovery)].into_iter().flatten().any(|c| machine::volume_of(&format!("{c}:\\")).is_none()) {
        return Err(Fail::key("disk_prepare"));
    }
    Ok(())
}

fn used_letters() -> Vec<String> {
    // SAFETY: a plain call. (Network drives and discs count too.)
    let mask = unsafe { windows::Win32::Storage::FileSystem::GetLogicalDrives() };
    (0..26u8).filter(|i| mask & (1 << i) != 0).map(|i| ((b'A' + i) as char).to_string()).collect()
}

/// A letter nobody has.
pub(crate) fn free_letter() -> Option<char> {
    letters(&used_letters()).map(|l| l.windows)
}

pub(crate) fn two_letters() -> Option<(char, char)> {
    letters(&used_letters()).map(|l| (l.boot, l.windows))
}

fn unpack(a: &Ask, w: &mut Work, run: &Run) -> Res<()> {
    let wim = Wim::open(&a.image, &w.dir.join("temp"))?;
    wim.image(a.index)?.apply(&w.windows()?, &Bar(run, 0.0, 100.0))
}

/// Does the firmware know the certificate of 2023? Then the boot files signed with it start everywhere here, also where
/// the older ones are no longer allowed.
fn knows_2023() -> bool {
    use windows::Win32::System::WindowsProgramming::GetFirmwareEnvironmentVariableW;
    use windows::core::w;
    crate::hive::privileges();
    let mut b = vec![0u8; 64 << 10];
    // SAFETY: the buffer's own length.
    let n = unsafe { GetFirmwareEnvironmentVariableW(w!("db"), w!("{d719b2cb-3d3a-4596-a3bc-dad00e67656f}"), Some(b.as_mut_ptr() as *mut _), b.len() as u32) } as usize;
    const NAME: &[u8] = b"Windows UEFI CA 2023";
    b[..n.min(b.len())].windows(NAME.len()).any(|x| x == NAME)
}

/// Is the word one of those the tool compares its arguments with?
fn knows_word(tool: &str, word: &str) -> bool {
    let wide: Vec<u8> = word.encode_utf16().flat_map(u16::to_le_bytes).collect();
    std::fs::read(tool).is_ok_and(|b| b.windows(wide.len()).any(|x| x == wide))
}

/// The tools for the new Windows, the better one first. The image's own knows its Windows best, but a program out of a
/// file from who knows where is only started where nothing can be lost: in the small Windows of the disc.
fn tools_for(windows: &Path, name: &str, from_a_disc: bool) -> Vec<String> {
    let own = windows.join("System32").join(name);
    let mut all = Vec::new();
    if from_a_disc && own.is_file() {
        all.push(own.display().to_string());
    }
    all.push(tools::system(name).display().to_string());
    all
}

/// The first of them that does it. (One made for another processor does not even start.)
fn with_one_of(run: &Run, tools: &[String], args: &[&str]) -> Res<u32> {
    let mut last = Err(Fail::key("tool_missing"));
    for t in tools {
        last = tools::told(run, t, args);
        match &last {
            Ok(0) | Err(Fail::Stopped) => break,
            Ok(_) => {}
            Err(e) => run.line(format!("  ! {}", e.say())),
        }
    }
    last
}

/// The word that keeps the boot menu in the language of that Windows: without it `bcdboot` makes it English.
pub(crate) fn tongue(windows: &Path, language: &str, uefi: bool) -> Option<String> {
    let good = (2..=12).contains(&language.len()) && language.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    // (the menu's texts are there in all languages; that Windows itself speaks only its own)
    let own = [r"winload.efi.mui", r"winload.exe.mui"].iter().any(|f| windows.join("System32").join(language).join(f).is_file());
    (good && own && windows.join(if uefi { r"Boot\EFI" } else { r"Boot\PCAT" }).join(language).is_dir()).then(|| language.to_string())
}

/// The language a Windows was installed in, asked of itself. (The backup's own record does not have it.)
fn language_of(windows: &Path, undo: &Undos) -> Res<String> {
    let same = |a: &Path, b: &Path| a.to_string_lossy().trim_end_matches('\\').eq_ignore_ascii_case(b.to_string_lossy().trim_end_matches('\\'));
    if same(windows, &machine::windows_folder()) {
        return Ok(machine::language());
    }
    let h = Hive::load(&windows.join(r"System32\config\SYSTEM"), undo)?;
    let number = h.string_of(&format!(r"{}\Control\Nls\Language", h.control_set()), "InstallLanguage");
    h.close(undo)?;
    Ok(machine::language_named(&number.unwrap_or_default()))
}

/// Writes the boot files and the entry of `windows`; `to` says where, and for which firmware. 0 = done.
pub(crate) fn write_boot(run: &Run, tools: &[String], windows: &Path, to: &[&str], uefi: bool) -> Res<u32> {
    let from = windows.display().to_string();
    let bare: Vec<&str> = [from.as_str()].into_iter().chain(to.iter().copied()).collect();
    let tongue = language_of(windows, &run.undo).ok().and_then(|l| tongue(windows, &l, uefi));
    // (an English menu is better than none)
    let mut ways: Vec<Vec<&str>> = tongue.iter().map(|l| [&bare[..], &["/l", l]].concat()).collect();
    ways.push(bare.clone());
    // Where the firmware knows the certificate of 2023 it may have stopped trusting the older one: the files signed with
    // the new one first. (Older tools do not know the word, and answer with their whole help.)
    let new = uefi && knows_2023() && windows.join(r"Boot\EFI_EX\bootmgfw_EX.efi").is_file();
    let knowing: Vec<String> = tools.iter().filter(|t| new && knows_word(t, "bootex")).cloned().collect();
    let first = ways.iter().filter(|_| !knowing.is_empty()).map(|w| (&knowing[..], [&w[..], &["/bootex"]].concat()));
    let mut last = Err(Fail::key("tool_missing"));
    for (tools, args) in first.chain(ways.iter().map(|w| (tools, w.clone()))) {
        last = with_one_of(run, tools, &args);
        if matches!(last, Ok(0) | Err(Fail::Stopped)) {
            break;
        }
    }
    last
}

fn boot(w: &Work, run: &Run) -> Res<()> {
    let (root, l) = (w.windows()?, w.letters()?);
    let windows = root.join("Windows");
    let tools = tools_for(&windows, "bcdboot.exe", machine::from_a_disc());
    let to = format!("{}:", l.boot);
    match write_boot(run, &tools, &windows, &["/s", &to, "/f", if w.uefi { "UEFI" } else { "BIOS" }], w.uefi)? {
        0 => Ok(()),
        code => Err(Fail::code("boot_write", code)),
    }
}

fn recovery(a: &Ask, w: &mut Work, run: &Run) -> Res<()> {
    let to = PathBuf::from(format!(r"{}:\Recovery\WindowsRE", w.letters()?.recovery));
    std::fs::create_dir_all(&to).map_err(io("disk_write"))?;
    let wim = Wim::open(&a.image, &w.dir.join("temp"))?;
    wim.image(w.point()?.recovery)?.apply(&to, &Bar(run, 0.0, 90.0))?;
    let windows = w.windows()?.join("Windows");
    let code = with_one_of(run, &tools_for(&windows, "ReAgentc.exe", machine::from_a_disc()), &["/setreimage", "/path", &to.display().to_string(), "/target", &windows.display().to_string()])?;
    if code == 0 { Ok(()) } else { Err(Fail::code("tool_failed", code).with("reagentc")) }
}

/// Drivers for disks that come with Windows: on the old computer all but one were asleep.
const DISK_DRIVERS: &[&str] = &[
    "stornvme", "storahci", "pciide", "intelide", "atapi", "iaStorVD", "iaStorAC", "iaStorAVC", "iaStorV", "vmd", "LSI_SAS", "LSI_SAS2i", "LSI_SAS3i", "megasas2i", "megasas35i", "pvscsi", "vsmraid", "vmbus", "storvsc",
    "spaceport", "rcraid", "rcbottom",
];

/// Everything in the registry of the unpacked Windows that belonged to the old disk and board. `disk`: what C: is there.
fn settle(root: &Path, disk: Option<&[u8]>, computer: Option<&str>, recovery: bool, undo: &Undos) -> Res<bool> {
    let config = root.join(r"Windows\System32\config");
    let h = Hive::load(&config.join("SYSTEM"), undo)?;
    // The letters of the old disks: left in, the new Windows could come up as D: and find nothing of its own.
    h.clear_values("MountedDevices")?;
    if let Some(id) = disk {
        h.binary("MountedDevices", r"\DosDevices\C:", id)?;
    }
    let set = h.control_set();
    for s in h.children(&format!(r"{set}\Services")) {
        let at = format!(r"{set}\Services\{s}");
        if h.dword_of(&at, "Start") == Some(0) && h.exists(&format!(r"{at}\StartOverride")) {
            h.delete(&format!(r"{at}\StartOverride"))?;
        }
    }
    for d in DISK_DRIVERS {
        let at = format!(r"{set}\Services\{d}");
        if h.dword_of(&at, "Start").is_some_and(|s| s != 0) {
            h.dword(&at, "Start", 0)?;
            h.delete(&format!(r"{at}\StartOverride"))?;
        }
    }
    if let Some(name) = computer {
        h.string(&format!(r"{set}\Control\ComputerName\ComputerName"), "ComputerName", name)?;
        for v in ["Hostname", "NV Hostname"] {
            h.string(&format!(r"{set}\Services\Tcpip\Parameters"), v, name)?;
        }
    }
    let virtual_machines = h.dword_of(&format!(r"{set}\Services\vmcompute"), "Start").is_some_and(|s| s != 4);
    h.close(undo)?;
    if recovery {
        // (switching it on needs the started Windows; it runs once, at the first sign-in)
        let h = Hive::load(&config.join("SOFTWARE"), undo)?;
        h.string(r"Microsoft\Windows\CurrentVersion\RunOnce", "WinMint", r"C:\Windows\System32\reagentc.exe /enable")?;
        h.close(undo)?;
    }
    Ok(virtual_machines)
}

fn adapt(a: &Ask, w: &Work, run: &Run) -> Res<()> {
    let root = w.windows()?;
    let c = place_id(&disks::list(), a.disk.number, w.letters()?.windows);
    let machines = settle(&root, c.as_deref(), a.computer.as_deref(), w.point()?.recovery > 0, &run.undo)?;
    if machines {
        // (WSL and virtual machines need it, and the new boot list does not know that)
        let store = format!(r"{}:\{}", w.letters()?.boot, if w.uefi { r"EFI\Microsoft\Boot\BCD" } else { r"Boot\BCD" });
        let _ = tools::told(run, "bcdedit.exe", &["/store", &store, "/set", "{default}", "hypervisorlaunchtype", "auto"]);
    }
    Ok(())
}

/// How MountedDevices names a partition: "DMIO:ID:" and its GUID (GPT), or the disk's signature and where it begins (MBR).
fn place_id(all: &[Disk], disk: u32, letter: char) -> Option<Vec<u8>> {
    let d = all.iter().find(|d| d.number == disk)?;
    let p = d.parts.iter().find(|p| p.kind == Kind::Data && p.drive.as_ref().is_some_and(|x| x.letter.starts_with(letter)))?;
    if let Some(signature) = d.signature {
        let mut b = signature.to_le_bytes().to_vec();
        b.extend(p.start.to_le_bytes());
        return Some(b);
    }
    (p.id != windows::core::GUID::zeroed()).then(|| {
        let mut b = b"DMIO:ID:".to_vec();
        b.extend(p.id.data1.to_le_bytes());
        b.extend(p.id.data2.to_le_bytes());
        b.extend(p.id.data3.to_le_bytes());
        b.extend(p.id.data4);
        b
    })
}

/// DISM starts parts of the Windows it changes. Where nothing can be lost (the small Windows of the disc) that is no
/// trouble; here only a backup counts that nobody without administrator rights could have made or changed.
fn drivers(a: &Ask, w: &Work, run: &Run) -> Res<()> {
    if !machine::from_a_disc() && !safe::only_administrators_write(&a.image) {
        return Err(Fail::key("drivers_from_disc"));
    }
    for d in &a.drivers {
        tools::dism(run, &[&format!("/Image:{}", w.windows()?.display()), "/Add-Driver", &format!("/Driver:{}", d.display()), "/Recurse"])?;
    }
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

pub fn steps(a: &Ask, with_recovery: bool) -> Vec<Step<State>> {
    let mut all = vec![
        step(t("Ön kontrol", "First checks"), 1.0, |s: &mut State, r| look(&s.ask, &mut s.work, r)),
    ];
    if a.check {
        all.push(step(t("Yedek denetleniyor", "Checking the backup"), 25.0, |s: &mut State, r| match crate::backup::read_whole(&s.ask.image, r)? {
            true => Ok(()),
            // (whoever chose the check must not lose a disk to a file nobody has read)
            false => Err(Fail::key("not_checkable")),
        }));
    }
    all.extend([
        step(t("Disk hazırlanıyor", "Preparing the disk"), 3.0, |s: &mut State, r| erase(&s.ask, &mut s.work, r)),
        step(t("Yedek diske açılıyor", "Unpacking the backup"), 85.0, |s: &mut State, r| unpack(&s.ask, &mut s.work, r)),
    ]);
    if !a.drivers.is_empty() {
        all.push(step(t("Sürücüler ekleniyor", "Adding drivers"), 5.0, |s: &mut State, r| drivers(&s.ask, &s.work, r)).optional());
    }
    all.push(step(t("Bilgisayara uyarlanıyor", "Fitting it to this computer"), 2.0, |s: &mut State, r| {
        boot(&s.work, r)?;
        r.percent(50.0);
        adapt(&s.ask, &s.work, r)
    }));
    if with_recovery {
        all.push(step(t("Kurtarma ortamı", "Recovery environment"), 3.0, |s: &mut State, r| recovery(&s.ask, &mut s.work, r)).optional());
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    const L: Letters = Letters { boot: 'S', windows: 'W', recovery: 'R' };

    fn disk(number: u32, ours: bool) -> Disk {
        Disk { number, model: "X".into(), bus: "NVMe", size: 1, parts: vec![], blank: false, ours, mark: format!("X|{number}|1"), signature: None }
    }

    #[test]
    fn only_the_disk_that_was_shown_is_erased() {
        let all = || vec![disk(0, true), disk(1, false), disk(2, false)];
        let ask = |n: u32, mark: &str| Chosen { number: n, mark: mark.into() };
        let see = |c: &Chosen, on: Home| the_disk(all(), c, &[on], "disk_image");
        assert_eq!(see(&ask(1, "X|1|1"), Home::On(vec![2])).unwrap().number, 1);
        assert!(see(&ask(0, "X|0|1"), Home::Elsewhere).unwrap_err().is("disk_ours"));
        assert!(see(&ask(1, "X|2|1"), Home::Elsewhere).unwrap_err().is("disk_changed"));
        assert!(see(&ask(2, "X|2|1"), Home::On(vec![2])).unwrap_err().is("disk_image"));
        assert!(see(&ask(2, "X|2|1"), Home::Unknown).unwrap_err().is("disk_unsure"));
        assert!(see(&ask(7, "X|7|1"), Home::Elsewhere).unwrap_err().is("disk_gone"));
    }

    #[test]
    fn diskpart_is_told_about_one_disk_only() {
        for (uefi, recovery) in [(true, true), (true, false), (false, true), (false, false)] {
            let s = script(3, uefi, recovery, L);
            assert!(s.starts_with("select disk 3\r\n"));
            assert_eq!(s.matches("select").count(), 1);
            assert_eq!(s.matches("clean").count(), 1);
            assert_eq!(s.contains("convert gpt"), uefi);
            assert_eq!(s.contains("active"), !uefi);
            assert_eq!(s.contains("Recovery"), recovery);
            assert_eq!(s.matches("assign letter=").count(), if recovery { 3 } else { 2 });
            // the big one is cut for the recovery partition before it is formatted
            if recovery {
                assert!(s.find("shrink").unwrap() < s.find("label=\"Windows\"").unwrap());
            }
        }
    }

    #[test]
    fn letters_in_use_are_left_alone() {
        assert_eq!(letters(&["C".into(), "X".into()]), Some(L).map(|l| Letters { windows: 'W', ..l }));
        let l = letters(&["W".into(), "S".into(), "D".into()]).unwrap();
        assert_eq!((l.windows, l.boot, l.recovery), ('R', 'V', 'U'));
        assert_eq!(letters(&(b'A'..=b'Z').map(|c| (c as char).to_string()).collect::<Vec<_>>()), None);
    }

    #[test]
    fn a_tool_is_asked_what_it_knows() {
        let own = crate::tools::system("bcdboot.exe").display().to_string();
        assert!(knows_word(&own, "addlast"));
        assert!(!knows_word(&own, "winmintx") && !knows_word(r"C:\nothing\here.exe", "a"));
    }

    #[test]
    fn computer_names() {
        for good in ["ADA-PC", "yoga7", "a"] {
            assert!(good_computer(good), "{good}");
        }
        for bad in ["", "-a", "a-", "123", "ada pc", "ÇİLEK", "abcdefghijklmnop", "a\"b"] {
            assert!(!good_computer(bad), "{bad}");
        }
    }

    #[test]
    fn the_boot_menu_keeps_its_language() {
        let d = std::env::temp_dir().join(format!("wm_tongue_{}", std::process::id()));
        for f in [r"Boot\EFI\tr-TR", r"Boot\EFI\de-DE", r"System32\tr-TR"] {
            std::fs::create_dir_all(d.join(f)).unwrap();
        }
        assert_eq!(tongue(&d, "tr-TR", true), None);
        std::fs::write(d.join(r"System32\tr-TR\winload.efi.mui"), "").unwrap();
        assert_eq!(tongue(&d, "tr-TR", true).as_deref(), Some("tr-TR"));
        for (l, uefi) in [("tr-TR", false), ("de-DE", true), ("", true), (r"..\EFI\tr-TR", true)] {
            assert_eq!(tongue(&d, l, uefi), None, "{l}");
        }
        std::fs::remove_dir_all(&d).unwrap();
        let own = machine::language();
        assert!(own.len() >= 2 && own.is_ascii(), "{own}");
    }

    #[test]
    fn a_partition_is_named_as_windows_names_it() {
        let id = windows::core::GUID::from_u128(0x00112233_4455_6677_8899_aabbccddeeff);
        let mut d = disk(1, false);
        let drive = machine::Drive { letter: "W:".into(), label: String::new(), format: "NTFS".into(), removable: false, free: 1, size: 1, windows: true };
        d.parts = vec![disks::Part { number: 3, kind: Kind::Data, size: 1, drive: Some(drive), id, start: 1 << 20 }];
        let b = place_id(&[d.clone()], 1, 'W').unwrap();
        assert_eq!(&b[..8], b"DMIO:ID:");
        assert_eq!(b[8..], [0x33, 0x22, 0x11, 0x00, 0x55, 0x44, 0x77, 0x66, 0x88, 0x99, 0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0xff]);
        // an old kind of disk: its signature and the first byte of the partition
        d.signature = Some(0xa1b2c3d4);
        assert_eq!(place_id(&[d.clone()], 1, 'W').unwrap(), [0xd4, 0xc3, 0xb2, 0xa1, 0, 0, 0x10, 0, 0, 0, 0, 0]);
        assert!(place_id(&[d.clone()], 1, 'X').is_none() && place_id(&[d], 2, 'W').is_none());
    }

    #[test]
    fn the_firmware_answers() {
        // (without administrator rights it only has to say no)
        let _ = (uefi(), knows_2023());
        assert!(needs(&Point { bytes: 100 << 30, recovery: 2, ..Point::default() }) > 107 << 30);
    }
}
