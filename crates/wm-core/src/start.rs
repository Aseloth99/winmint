//! A disc that starts by itself: Windows' own recovery environment with our installer in it. Every Windows carries all
//! the parts (C:\Windows\Boot, Winre.wim), so nobody has to look for an install ISO first.
use std::path::{Path, PathBuf};

use crate::fail::{Fail, Res, io};
use crate::hive::Hive;
use crate::job::Run;
use crate::lang::t;
use crate::machine;
use crate::undo::Undo;
use crate::wim::{Quiet, Wim};

/// The installer's name inside the started system.
pub const TOOL: &str = "WinMintKur.exe";
/// Beside it: "tr" or "en".
pub const LANGUAGE: &str = "WinMintKur.dil";
/// And the word its own disc has too (`ID_ON_DISC`).
pub const ID: &str = "WinMintKur.kimlik";
pub const ID_ON_DISC: &str = r"WinMint\kimlik";
/// Where the backup lies on the disc.
pub const IMAGE_ON_DISC: &str = r"WinMint\yedek.wim";

/// Has this computer moved on to the boot files signed in 2023? Then its firmware may refuse the older ones.
fn new_signature() -> bool {
    machine::reg_dword(r"SYSTEM\CurrentControlSet\Control\SecureBoot\Servicing", "WindowsUEFICA2023Capable") == Some(2)
}

/// What goes where on the disc, out of `boot` (`C:\Windows\Boot`): the first of the files that is there.
fn parts(new: bool) -> Vec<(&'static str, Vec<&'static str>)> {
    let pick = |newer: &'static str, older: &'static str| if new { vec![newer, older] } else { vec![older] };
    vec![
        (r"bootmgr", vec![r"PCAT\bootmgr"]),
        (r"boot\bcd", vec![r"DVD\PCAT\BCD"]),
        (r"boot\boot.sdi", vec![r"DVD\PCAT\boot.sdi", r"DVD\EFI\boot.sdi"]),
        (r"boot\etfsboot.com", vec![r"DVD\PCAT\etfsboot.com"]),
        (r"bootmgr.efi", pick(r"EFI_EX\bootmgr_EX.efi", r"EFI\bootmgr.efi")),
        (r"efi\boot\bootx64.efi", pick(r"EFI_EX\bootmgfw_EX.efi", r"EFI\bootmgfw.efi")),
        (r"efi\microsoft\boot\bcd", vec![r"DVD\EFI\BCD"]),
        (r"efi\microsoft\boot\efisys.bin", pick(r"DVD_EX\EFI\en-US\efisys_EX.bin", r"DVD\EFI\en-US\efisys.bin")),
        // (where Secure Boot is on, the newer boot files start nothing without this list of what may start)
        (r"efi\microsoft\boot\winsipolicy.p7b", vec![r"EFI\winsipolicy.p7b"]),
        (r"efi\microsoft\boot\boot.stl", vec![r"EFI\boot.stl"]),
    ]
}

/// The old BIOS way may be missing (Windows on ARM); without these there is nothing to start.
const NEEDED: [&str; 4] = [r"boot\boot.sdi", r"efi\boot\bootx64.efi", r"efi\microsoft\boot\bcd", r"efi\microsoft\boot\efisys.bin"];

fn copy(from: &Path, to: &Path) -> Res<()> {
    if let Some(d) = to.parent() {
        std::fs::create_dir_all(d).map_err(io("work_dir"))?;
    }
    // (not `fs::copy`: it takes the read-only mark with it)
    std::fs::File::open(from)
        .and_then(|mut f| std::io::copy(&mut f, &mut std::fs::File::create(to)?))
        .map(|_| ())
        .map_err(|e| io("file_read")(e).with(from.display()))
}

/// Everything of the disc but the started system and the backup.
pub fn tree(boot: &Path, to: &Path, new: bool) -> Res<()> {
    for (at, from) in parts(new) {
        match from.iter().map(|f| boot.join(f)).find(|f| f.is_file()) {
            Some(f) => copy(&f, &to.join(at))?,
            None if NEEDED.contains(&at) => return Err(Fail::key("boot_missing_parts").with(from[0])),
            None => {}
        }
    }
    // the letters of the start menu and of the progress ring
    let (dir, end) = if new && boot.join("Fonts_EX").is_dir() { ("Fonts_EX", "_EX.ttf") } else { ("Fonts", ".ttf") };
    for font in ["wgl4_boot", "segmono_boot", "segoe_slboot", "segoen_slboot"] {
        let f = boot.join(dir).join(format!("{font}{end}"));
        if f.is_file() {
            for fonts in [r"boot\fonts", r"efi\microsoft\boot\fonts"] {
                copy(&f, &to.join(fonts).join(format!("{font}.ttf")))?;
            }
        }
    }
    Ok(())
}

/// Lays the disc out in `to`, for this computer.
pub fn lay_out(to: &Path) -> Res<()> {
    let boot = PathBuf::from(format!("{}\\Windows\\Boot", machine::system_drive()));
    tree(&boot, to, new_signature())
}

/// The letters the installer writes with. The recovery environment of the newest Windows has them only slanted.
pub const LETTERS: &str = "WinMintKur.ttf";

/// What the started system opens instead of its own menu.
fn launch() -> String {
    format!("[LaunchApps]\r\n%SYSTEMROOT%\\System32\\{TOOL}\r\n")
}

/// A word no other disc has.
pub fn new_id() -> Res<String> {
    let mut b = [0u8; 16];
    ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut b).map_err(|_| Fail::key("work_dir"))?;
    Ok(b.iter().map(|x| format!("{x:02x}")).collect())
}

/// Is this the root of the disc the system that runs now was started from?
pub fn is_our_disc(root: &Path) -> bool {
    let read = |p: PathBuf| std::fs::read_to_string(p).ok().filter(|s| s.len() == 32);
    let mine = read(crate::tools::system(ID));
    mine.is_some() && mine == read(root.join(ID_ON_DISC))
}

/// The started system: `from` (a Winre.wim, or an install disc's boot.wim) with the installer in it, as `to`.
pub fn system(from: &Path, tool: &Path, id: &str, to: &Path, work: &Path, run: &Run) -> Res<()> {
    copy(from, to)?;
    let temp = work.join("temp");
    let mount = work.join("pe");
    for d in [&temp, &mount] {
        std::fs::create_dir_all(d).map_err(io("work_dir"))?;
    }
    let wim = Wim::open_to_change(to, &temp)?;
    // (an install disc's second image is the one that is started)
    let image = wim.image(wim.count().clamp(1, 2))?;
    let later = run.undo.later(Undo::Mounted { dir: mount.clone() })?;
    image.mount(&mount, true, &Quiet)?;
    let system = mount.join(r"Windows\System32");
    copy(tool, &system.join(TOOL))?;
    std::fs::write(system.join(LANGUAGE), t("tr", "en")).map_err(io("disk_write"))?;
    std::fs::write(system.join(ID), id).map_err(io("disk_write"))?;
    std::fs::write(system.join("winpeshl.ini"), launch()).map_err(io("disk_write"))?;
    // (that file is read by winpeshl; a maker's own environment may start with something else)
    let h = Hive::load(&system.join(r"config\SYSTEM"), &run.undo)?;
    if !h.string_of("Setup", "CmdLine").is_some_and(|c| c.to_lowercase().contains("winpeshl")) {
        h.string("Setup", "CmdLine", "winpeshl.exe")?;
    }
    h.close(&run.undo)?;
    let plain = |windows: &Path| windows.join(r"Fonts\segoeui.ttf");
    if !plain(&mount.join("Windows")).is_file() && plain(&machine::windows_folder()).is_file() {
        copy(&plain(&machine::windows_folder()), &system.join(LETTERS))?;
    }
    if !system.join("wimgapi.dll").is_file() {
        copy(&crate::tools::system("wimgapi.dll"), &system.join("wimgapi.dll"))?;
    }
    image.commit(&Quiet)?;
    image.unmount(&Quiet)?;
    run.undo.forget(later)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::iso::{Com, Disc, Parts, write};

    /// This computer's own boot files make a disc that Windows takes for one that starts (both ways).
    #[test]
    fn a_disc_out_of_what_windows_carries() {
        let dir = std::env::temp_dir().join(format!("wm-start-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let tree_at = dir.join("disk");
        lay_out(&tree_at).unwrap();
        for f in NEEDED {
            assert!(tree_at.join(f).is_file(), "{f}");
        }
        // what Windows carries for Secure Boot goes along
        for f in ["winsipolicy.p7b", "boot.stl"] {
            assert_eq!(tree_at.join(r"efi\microsoft\boot").join(f).is_file(), Path::new(r"C:\Windows\Boot\EFI").join(f).is_file(), "{f}");
        }
        assert!(tree_at.join(r"boot\fonts\wgl4_boot.ttf").is_file());
        std::fs::create_dir_all(tree_at.join("sources")).unwrap();
        std::fs::write(tree_at.join(r"sources\boot.wim"), b"wim").unwrap();
        let _com = Com::start();
        let iso = dir.join("x.iso");
        write(&Parts { ground: &tree_at, without: vec![], with: vec![], label: "WinMint".into() }, &iso, &|_, _| true).unwrap();
        // El Torito: the boot record is in sector 17, its catalogue names both platforms
        let b = std::fs::read(&iso).unwrap();
        assert_eq!(&b[17 * 2048 + 1..17 * 2048 + 6], b"CD001");
        let cat = u32::from_le_bytes(b[17 * 2048 + 0x47..17 * 2048 + 0x4b].try_into().unwrap()) as usize * 2048;
        assert_eq!((b[cat], b[cat + 1]), (1, 0), "BIOS first");
        assert_eq!((b[cat + 64], b[cat + 65]), (0x91, 0xEF), "then UEFI");
        let d = Disc::open(&iso).unwrap();
        assert!(d.is_windows_setup());
        drop(d);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn missing_parts_are_named() {
        let dir = std::env::temp_dir().join(format!("wm-start0-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(tree(&dir, &dir.join("to"), true).unwrap_err().is("boot_missing_parts"));
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(launch().contains(r"System32\WinMintKur.exe"));
    }
}
