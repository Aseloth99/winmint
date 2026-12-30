//! Folders the part with administrator rights can trust: made with their own rights, and not somebody else's folder of
//! the same name that was there before.
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::{HLOCAL, LocalFree};
use windows::Win32::Security::Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, GetNamedSecurityInfoW, SDDL_REVISION_1, SE_FILE_OBJECT};
use windows::Win32::Security::{
    IsWellKnownSid, OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID, SECURITY_ATTRIBUTES, WinBuiltinAdministratorsSid, WinLocalSystemSid,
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

fn owned_by_administrators(path: &Path) -> bool {
    let (mut owner, mut sd) = (PSID::default(), PSECURITY_DESCRIPTOR::default());
    // SAFETY: the owner points into the descriptor, which is freed after it was looked at.
    unsafe {
        let r = GetNamedSecurityInfoW(&HSTRING::from(path), SE_FILE_OBJECT, OWNER_SECURITY_INFORMATION, Some(&mut owner), None, None, None, &mut sd);
        let yes = r.is_ok() && (IsWellKnownSid(owner, WinBuiltinAdministratorsSid).as_bool() || IsWellKnownSid(owner, WinLocalSystemSid).as_bool());
        LocalFree(Some(HLOCAL(sd.0)));
        yes
    }
}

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

/// WinMint's own folder. One that somebody without administrator rights has put there is thrown away first.
pub fn own_folder() -> Res<PathBuf> {
    let path = own_path().ok_or(Fail::key("work_dir"))?;
    if let Ok(m) = path.symlink_metadata() {
        if m.is_dir() && !m.file_type().is_symlink() && owned_by_administrators(&path) {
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
    use windows::Win32::Security::{ACCESS_ALLOWED_ACE, ACL, CreateWellKnownSid, DACL_SECURITY_INFORMATION, GetAce, PROTECTED_DACL_SECURITY_INFORMATION, SECURITY_MAX_SID_SIZE};
    const READ: u32 = 0x0012_00A9;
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
            let who = PSID(&raw mut (*ace).SidStart as *mut _);
            let trusted = IsWellKnownSid(who, WinBuiltinAdministratorsSid).as_bool() || IsWellKnownSid(who, WinLocalSystemSid).as_bool();
            // (0 = an entry that allows)
            if (*ace).Header.AceType == 0 && !trusted {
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
    use windows::Win32::Security::{DACL_SECURITY_INFORMATION, GROUP_SECURITY_INFORMATION, GetFileSecurityW, LABEL_SECURITY_INFORMATION, SACL_SECURITY_INFORMATION, SetFileSecurityW};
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
