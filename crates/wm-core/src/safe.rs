//! Folders the part with administrator rights can trust: made with their own rights, and not somebody else's folder of
//! the same name that was there before.
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::{HLOCAL, LocalFree};
use windows::Win32::Security::Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, GetNamedSecurityInfoW, SDDL_REVISION_1, SE_FILE_OBJECT};
use windows::Win32::Security::{
    ACCESS_ALLOWED_ACE, ACL, DACL_SECURITY_INFORMATION, GetAce, IsWellKnownSid, OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID, SECURITY_ATTRIBUTES, WinBuiltinAdministratorsSid, WinLocalSystemSid,
};
use windows::Win32::Storage::FileSystem::CreateDirectoryW;
use windows::core::HSTRING;

use crate::fail::{Fail, Res, os};
use crate::undo::remove_tree;

/// Administrators write, everybody reads.
const READ_BY_ALL: &str = "O:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;0x1200a9;;;BU)";
/// Copies of a whole Windows lie here for a while: administrators only.
const ADMINS_ONLY: &str = "O:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)";

/// `%ProgramData%\WinMint`
pub fn own_path() -> Option<PathBuf> {
    crate::machine::known(&windows::Win32::UI::Shell::FOLDERID_ProgramData).map(|d| d.join("WinMint"))
}

const READ: u32 = 0x0012_00A9;

fn trusted(who: PSID) -> bool {
    // SAFETY: a SID inside a descriptor that is still there.
    unsafe { IsWellKnownSid(who, WinBuiltinAdministratorsSid).as_bool() || IsWellKnownSid(who, WinLocalSystemSid).as_bool() }
}

/// Is a file or a folder the administrators', and may everybody else read it at most? (A disk without rights, FAT or
/// exFAT, says no.)
pub fn only_administrators_write(path: &Path) -> bool {
    let (mut owner, mut acl, mut sd) = (PSID::default(), std::ptr::null_mut::<ACL>(), PSECURITY_DESCRIPTOR::default());
    // SAFETY: the owner and the list point into the descriptor, which is freed after they were looked at.
    unsafe {
        if GetNamedSecurityInfoW(&HSTRING::from(path), SE_FILE_OBJECT, OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION, Some(&mut owner), None, Some(&mut acl), None, &mut sd).is_err() {
            return false;
        }
        // (no list at all lets everybody do everything)
        let good = !acl.is_null()
            && trusted(owner)
            && (0..(*acl).AceCount).all(|i| {
                let mut ace = std::ptr::null_mut();
                if GetAce(acl, i.into(), &mut ace).is_err() {
                    return false;
                }
                let ace = ace as *mut ACCESS_ALLOWED_ACE;
                // (0 = allows, 1 = denies; the rarer kinds are not looked into)
                match (*ace).Header.AceType {
                    0 => (*ace).Mask & !(READ | GENERIC_READ | GENERIC_EXECUTE) == 0 || trusted(PSID(&raw mut (*ace).SidStart as *mut _)),
                    1 => true,
                    _ => false,
                }
            });
        LocalFree(Some(HLOCAL(sd.0)));
        good
    }
}

const GENERIC_READ: u32 = 0x8000_0000;
const GENERIC_EXECUTE: u32 = 0x2000_0000;

fn make(path: &Path, rights: &str) -> Res<()> {
    let mut sd = PSECURITY_DESCRIPTOR::default();
    // SAFETY: the descriptor lives until the folder is made.
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(&HSTRING::from(rights), SDDL_REVISION_1, &mut sd, None).map_err(os("work_dir"))?;
        let sa = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: sd.0, bInheritHandle: false.into() };
        let r = CreateDirectoryW(&HSTRING::from(path), Some(&sa));
        LocalFree(Some(HLOCAL(sd.0)));
        r.map_err(|e| os("work_dir")(e).with(path.display()))
    }
}

/// WinMint's own folder. One that somebody without administrator rights has put there, or could change, is thrown away
/// first.
pub fn own_folder() -> Res<PathBuf> {
    let path = own_path().ok_or(Fail::key("work_dir"))?;
    if let Ok(m) = path.symlink_metadata() {
        if m.is_dir() && !m.file_type().is_symlink() && only_administrators_write(&path) {
            return Ok(path);
        }
        if m.is_dir() && !m.file_type().is_symlink() { remove_tree(&path)? } else { std::fs::remove_dir(&path).or_else(|_| std::fs::remove_file(&path)).map_err(crate::fail::io("work_dir"))? }
    }
    make(&path, READ_BY_ALL)?;
    Ok(path)
}

/// Whoever could read a file goes on reading it, but only administrators can change it: a program without rights must
/// not be able to slip something into a Windows that is put on a disk later. (Other file systems have no rights.)
pub fn read_only_for_others(path: &Path) -> bool {
    use windows::Win32::Security::Authorization::SetNamedSecurityInfoW;
    use windows::Win32::Security::{CreateWellKnownSid, PROTECTED_DACL_SECURITY_INFORMATION, SECURITY_MAX_SID_SIZE};
    let name = HSTRING::from(path);
    let (mut acl, mut sd) = (std::ptr::null_mut::<ACL>(), PSECURITY_DESCRIPTOR::default());
    // SAFETY: the list points into the descriptor, which is freed at the end; its entries are changed in place.
    unsafe {
        if GetNamedSecurityInfoW(&name, SE_FILE_OBJECT, DACL_SECURITY_INFORMATION, None, None, Some(&mut acl), None, &mut sd).is_err() {
            return false;
        }
        let mut good = !acl.is_null();
        for i in 0..if good { (*acl).AceCount } else { 0 } {
            let mut ace = std::ptr::null_mut();
            if GetAce(acl, i.into(), &mut ace).is_err() {
                good = false;
                break;
            }
            let ace = ace as *mut ACCESS_ALLOWED_ACE;
            (*ace).Header.AceFlags &= !0x10; // (from the folder until now, its own from now on)
            // (0 = an entry that allows)
            if (*ace).Header.AceType == 0 && !trusted(PSID(&raw mut (*ace).SidStart as *mut _)) {
                (*ace).Mask = if (*ace).Mask & 0xF000_0000 != 0 { READ } else { (*ace).Mask & READ };
            }
        }
        let mut sid = [0u8; SECURITY_MAX_SID_SIZE as usize];
        let mut n = sid.len() as u32;
        let admins = PSID(sid.as_mut_ptr() as *mut _);
        good = good
            && CreateWellKnownSid(WinBuiltinAdministratorsSid, None, Some(admins), &mut n).is_ok()
            && SetNamedSecurityInfoW(&name, SE_FILE_OBJECT, OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION, Some(admins), None, Some(acl), None).is_ok();
        LocalFree(Some(HLOCAL(sd.0)));
        good
    }
}

/// Rights, times and attributes of one file for another that takes its place.
pub fn as_like(from: &Path, to: &Path) -> Res<()> {
    use std::os::windows::fs::{FileTimesExt, MetadataExt};
    use windows::Win32::Security::{GROUP_SECURITY_INFORMATION, GetFileSecurityW, LABEL_SECURITY_INFORMATION, SACL_SECURITY_INFORMATION, SetFileSecurityW};
    use windows::Win32::Storage::FileSystem::{FILE_FLAGS_AND_ATTRIBUTES, SetFileAttributesW};
    let bad = |e: std::io::Error| crate::fail::io("disk_write")(e).with(to.display());
    let m = from.symlink_metadata().map_err(|e| crate::fail::io("file_read")(e).with(from.display()))?;
    let mut times = std::fs::FileTimes::new();
    if let (Ok(a), Ok(b), Ok(c)) = (m.modified(), m.accessed(), m.created()) {
        times = times.set_modified(a).set_accessed(b).set_created(c);
    }
    std::fs::OpenOptions::new().write(true).open(to).and_then(|f| f.set_times(times)).map_err(bad)?;
    let (src, dst) = (HSTRING::from(from), HSTRING::from(to));
    let most = OWNER_SECURITY_INFORMATION | GROUP_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION;
    // (the list of what is watched is there for those with that right only)
    let done = [most | SACL_SECURITY_INFORMATION | LABEL_SECURITY_INFORMATION, most].iter().any(|what| {
        let mut n = 0u32;
        // SAFETY: the second call gets a buffer of the length the first one said.
        unsafe {
            let _ = GetFileSecurityW(&src, what.0, None, 0, &mut n);
            let mut b = vec![0u64; (n as usize).div_ceil(8).max(1)];
            let sd = PSECURITY_DESCRIPTOR(b.as_mut_ptr() as *mut _);
            GetFileSecurityW(&src, what.0, Some(sd), n, &mut n).as_bool() && SetFileSecurityW(&dst, *what, sd).as_bool()
        }
    });
    if !done {
        return Err(Fail::key("hive_write").with(to.display()));
    }
    const PLAIN: u32 = 0x27 | 0x2000; // read-only, hidden, system, archive, not indexed
    // SAFETY: a string that lives until the call returns.
    unsafe { SetFileAttributesW(&dst, FILE_FLAGS_AND_ATTRIBUTES((m.file_attributes() & PLAIN).max(0x80))) }.map_err(os("disk_write"))
}

/// Of the variables a process gets, these say nothing a program could be led astray with.
const HARMLESS: &[&str] = &[
    "COMPUTERNAME", "HOMEDRIVE", "HOMEPATH", "LOGONSERVER", "NUMBER_OF_PROCESSORS", "OS", "PROCESSOR_ARCHITECTURE", "PROCESSOR_IDENTIFIER", "PROCESSOR_LEVEL", "PROCESSOR_REVISION", "SESSIONNAME", "USERDOMAIN", "USERNAME",
];

/// The others, as Windows itself knows them: first those the places below are written with ("%SystemDrive%\ProgramData").
fn system_environment() -> Vec<(&'static str, PathBuf)> {
    let win = crate::machine::windows_folder();
    let sys = win.join("System32");
    let path = std::env::join_paths([&sys, &win, &sys.join("Wbem"), &sys.join(r"WindowsPowerShell\v1.0")]).unwrap_or_default();
    vec![
        ("SystemRoot", win.clone()),
        ("windir", win),
        ("SystemDrive", crate::machine::system_drive().into()),
        ("ComSpec", sys.join("cmd.exe")),
        ("Path", path.into()),
        ("PATHEXT", ".COM;.EXE;.BAT;.CMD".into()),
    ]
}

/// Then its places. (Windows is asked while only the first ones stand.)
fn places() -> impl Iterator<Item = (&'static str, PathBuf)> {
    use windows::Win32::UI::Shell::*;
    [
        ("USERPROFILE", FOLDERID_Profile),
        ("ProgramData", FOLDERID_ProgramData),
        ("ALLUSERSPROFILE", FOLDERID_ProgramData),
        ("ProgramFiles", FOLDERID_ProgramFiles),
        ("ProgramW6432", FOLDERID_ProgramFiles),
        ("ProgramFiles(x86)", FOLDERID_ProgramFilesX86),
        ("CommonProgramFiles", FOLDERID_ProgramFilesCommon),
        ("CommonProgramFiles(x86)", FOLDERID_ProgramFilesCommonX86),
        ("PUBLIC", FOLDERID_Public),
        ("APPDATA", FOLDERID_RoamingAppData),
        ("LOCALAPPDATA", FOLDERID_LocalAppData),
    ]
    .into_iter()
    .filter_map(|(name, id)| crate::machine::known(&id).map(|p| (name, p)))
}

/// For passing things: administrators only, and every process its own.
const TEMP: &str = "gecici";

fn temp() -> Option<PathBuf> {
    let all = own_folder().ok()?.join(TEMP);
    if !all.is_dir() {
        make(&all, ADMINS_ONLY).ok()?;
    }
    let mine = all.join(std::process::id().to_string());
    let _ = remove_tree(&mine);
    std::fs::create_dir(&mine).ok().map(|()| mine)
}

/// For a process with administrator rights: its variables come from the user, and so from any program of the user's
/// (one can make .NET load a library, another moves `windir`), and Windows' tools hand them on. From here on there are
/// only our own. Nor may a library lying beside the program, in Downloads say, come in.
pub fn alone() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        use windows::Win32::System::LibraryLoader::{LOAD_LIBRARY_SEARCH_SYSTEM32, SetDefaultDllDirectories};
        // SAFETY: a setting of this process; on Windows the variables may be changed from any thread.
        unsafe {
            let _ = SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32);
            for (name, _) in std::env::vars_os() {
                let n = name.to_string_lossy().to_uppercase();
                if !n.is_empty() && !n.starts_with('=') && !HARMLESS.contains(&n.as_str()) && !n.starts_with("WINMINT_") {
                    std::env::remove_var(&name);
                }
            }
            for (name, value) in system_environment().into_iter().chain(places()) {
                std::env::set_var(name, value);
            }
            if let Some(t) = temp() {
                std::env::set_var("TEMP", &t);
                std::env::set_var("TMP", &t);
            }
        }
    });
}

/// What processes that are gone left in the folder for passing things.
pub fn empty_temp() {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    let Some(all) = own_path().map(|d| d.join(TEMP)) else { return };
    for e in std::fs::read_dir(all).into_iter().flatten().flatten() {
        let there = e.file_name().to_string_lossy().parse().is_ok_and(|id| {
            // SAFETY: the handle is closed.
            unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id).map(|h| CloseHandle(h)).is_ok() }
        });
        if !there {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

fn empty(path: &Path, rights: &str) -> Res<()> {
    if path.symlink_metadata().is_ok() {
        remove_tree(path)?;
    }
    make(path, rights)
}

/// An empty working folder for administrators only.
pub fn work_folder(path: &Path) -> Res<()> {
    empty(path, ADMINS_ONLY)
}

/// One everybody may look into.
pub fn open_work_folder(path: &Path) -> Res<()> {
    empty(path, READ_BY_ALL)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_of_anybodys_is_not_the_administrators() {
        let f = std::env::temp_dir().join(format!("wm_rights_{}.txt", std::process::id()));
        std::fs::write(&f, "x").unwrap();
        assert!(!only_administrators_write(&f));
        assert!(!only_administrators_write(&f.with_extension("yok")));
        std::fs::remove_file(f).unwrap();
    }

    #[test]
    fn windows_says_its_own_places_itself() {
        let e: Vec<_> = system_environment().into_iter().chain(places()).collect();
        let of = |n: &str| e.iter().find(|x| x.0 == n).map(|x| x.1.clone()).unwrap_or_default();
        for n in ["SystemRoot", "windir", "ComSpec", "ProgramData", "ProgramFiles", "USERPROFILE", "LOCALAPPDATA"] {
            assert!(of(n).exists(), "{n}: {:?}", of(n));
        }
        assert!(std::env::split_paths(&of("Path")).all(|p| p.is_dir()), "{:?}", of("Path"));
        assert!(!e.iter().any(|x| HARMLESS.contains(&x.0.to_uppercase().as_str())));
    }
}
