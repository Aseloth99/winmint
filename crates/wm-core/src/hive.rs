//! The registry of a Windows that is not running: its files are loaded under a name of ours in HKLM, changed, and put
//! back. Needs administrator rights; keys that belong to the system itself open with the backup privilege.
use std::path::Path;

use windows::Win32::Foundation::{CloseHandle, ERROR_FILE_NOT_FOUND, ERROR_NO_MORE_ITEMS, ERROR_PATH_NOT_FOUND, ERROR_SUCCESS, HANDLE, LUID, NTSTATUS, WIN32_ERROR};
use windows::Win32::Security::{AdjustTokenPrivileges, LUID_AND_ATTRIBUTES, LookupPrivilegeValueW, SE_PRIVILEGE_ENABLED, TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES, TOKEN_QUERY};
use windows::Win32::System::Registry::{
    HKEY, HKEY_LOCAL_MACHINE, KEY_ALL_ACCESS, KEY_READ, REG_BINARY, REG_DWORD, REG_LATEST_FORMAT, REG_LINK, REG_OPTION_BACKUP_RESTORE, REG_OPTION_OPEN_LINK, REG_SZ, REG_VALUE_TYPE, RegCloseKey, RegCreateKeyExW, RegDeleteValueW,
    RegEnumKeyExW, RegEnumValueW, RegLoadKeyW, RegOpenKeyExW, RegQueryValueExW, RegSaveKeyExW, RegSetValueExW, RegUnLoadKeyW,
};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::core::{HSTRING, PWSTR};

use crate::fail::{Fail, Res, os};
use crate::undo::{Later, Undo, Undos};

pub const PREFIX: &str = "WINMINT_";

#[link(name = "ntdll", kind = "raw-dylib")]
unsafe extern "system" {
    fn NtDeleteKey(key: HKEY) -> NTSTATUS;
}

/// What an administrator may do but has to say first.
pub fn privileges() {
    let mut token = HANDLE::default();
    // SAFETY: the token is ours and closed below; the structures are locals.
    unsafe {
        if OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut token).is_err() {
            return;
        }
        for name in ["SeBackupPrivilege", "SeRestorePrivilege", "SeSecurityPrivilege", "SeTakeOwnershipPrivilege", "SeSystemEnvironmentPrivilege"] {
            let mut luid = LUID::default();
            if LookupPrivilegeValueW(None, &HSTRING::from(name), &mut luid).is_ok() {
                let new = TOKEN_PRIVILEGES { PrivilegeCount: 1, Privileges: [LUID_AND_ATTRIBUTES { Luid: luid, Attributes: SE_PRIVILEGE_ENABLED }] };
                let _ = AdjustTokenPrivileges(token, false, Some(&new), 0, None, None);
            }
        }
        let _ = CloseHandle(token);
    }
}

/// Unloads what `Hive::load` loaded (also after a crash). Not loaded: nothing to do.
pub fn unload(name: &str) -> Res<()> {
    privileges();
    let mut last = ERROR_SUCCESS;
    for wait in [0, 100, 300, 600, 1000, 2000] {
        std::thread::sleep(std::time::Duration::from_millis(wait));
        // SAFETY: a string that lives until the call returns.
        last = unsafe { RegUnLoadKeyW(HKEY_LOCAL_MACHINE, &HSTRING::from(name)) };
        if last == ERROR_SUCCESS || last == ERROR_FILE_NOT_FOUND || last == WIN32_ERROR(87) {
            return Ok(());
        }
    }
    Err(Fail::code("hive_close", last.0))
}

/// A loaded registry file. `close` it: only then what was changed is safely in the file.
pub struct Hive {
    name: String,
    later: Later,
}

struct Key(HKEY);

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: an open key of ours.
        unsafe { let _ = RegCloseKey(self.0); }
    }
}

fn said(r: WIN32_ERROR) -> Res<()> {
    if r == ERROR_SUCCESS { Ok(()) } else { Err(Fail::code("hive_write", r.0)) }
}

fn children(k: &Key) -> Vec<String> {
    let mut all = Vec::new();
    loop {
        let mut buf = [0u16; 256];
        let mut n = buf.len() as u32;
        // SAFETY: the buffer's own length.
        let r = unsafe { RegEnumKeyExW(k.0, all.len() as u32, Some(PWSTR(buf.as_mut_ptr())), &mut n, None, None, None, None) };
        if r != ERROR_SUCCESS {
            return all;
        }
        all.push(String::from_utf16_lossy(&buf[..n as usize]));
    }
}

/// One key right under another, and whether it is only a link; None = there is none.
fn reach(parent: HKEY, name: &str, all: bool) -> Res<Option<(Key, bool)>> {
    let mut k = HKEY::default();
    let how = if all { KEY_ALL_ACCESS } else { KEY_READ };
    // SAFETY: strings that live until the calls return; the key is closed with the value.
    unsafe {
        let r = RegOpenKeyExW(parent, &HSTRING::from(name), Some(REG_OPTION_BACKUP_RESTORE.0 | REG_OPTION_OPEN_LINK.0), how, &mut k);
        if r == ERROR_FILE_NOT_FOUND || r == ERROR_PATH_NOT_FOUND {
            return Ok(None);
        }
        said(r).map_err(|e| e.with(name))?;
        let k = Key(k);
        let mut kind = REG_VALUE_TYPE::default();
        let link = RegQueryValueExW(k.0, windows::core::w!("SymbolicLinkValue"), None, Some(&mut kind), None, None) == ERROR_SUCCESS && kind == REG_LINK;
        Ok(Some((k, link)))
    }
}

/// The same; a key that is a link is nobody: in a file from elsewhere it could lead out of it, into the registry of the
/// Windows that runs.
fn child(parent: HKEY, name: &str, all: bool) -> Option<Key> {
    reach(parent, name, all).ok().flatten().and_then(|(k, link)| (!link).then_some(k))
}

fn find(parent: HKEY, path: &str, all: bool) -> Res<Option<Key>> {
    let mut at: Option<Key> = None;
    for n in path.split('\\').filter(|n| !n.is_empty()) {
        match reach(at.as_ref().map_or(parent, |k| k.0), n, all)? {
            Some((k, false)) => at = Some(k),
            _ => return Ok(None),
        }
    }
    Ok(at)
}

fn open(parent: HKEY, path: &str, all: bool) -> Option<Key> {
    find(parent, path, all).ok().flatten()
}

/// With everything under it. What is not there is no trouble; what stays there is: somebody's traces are in it.
fn delete(parent: HKEY, path: &str) -> Res<()> {
    let (up, name) = match path.rsplit_once('\\') {
        None => (None, path),
        Some((dir, name)) => match find(parent, dir, true)? {
            None => return Ok(()),
            up => (up, name),
        },
    };
    let Some((k, link)) = reach(up.as_ref().map_or(parent, |k| k.0), name, true)? else { return Ok(()) };
    if !link {
        for c in children(&k) {
            delete(k.0, &c)?;
        }
    }
    // SAFETY: an open key without children.
    unsafe { NtDeleteKey(k.0) }.ok().map_err(|e| os("hive_write")(e).with(name))
}

impl Hive {
    pub fn load(file: &Path, undo: &Undos) -> Res<Hive> {
        use std::sync::atomic::{AtomicU32, Ordering};
        static NEXT: AtomicU32 = AtomicU32::new(0);
        privileges();
        let name = format!("{PREFIX}{:x}_{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
        let later = undo.later(Undo::Hive { name: name.clone() })?;
        // SAFETY: strings that live until the call returns.
        let r = unsafe { RegLoadKeyW(HKEY_LOCAL_MACHINE, &HSTRING::from(&name), &HSTRING::from(file)) };
        if r != ERROR_SUCCESS {
            undo.forget(later)?;
            return Err(Fail::code("hive_open", r.0).with(file.display()));
        }
        Ok(Hive { name, later })
    }

    pub fn close(self, undo: &Undos) -> Res<()> {
        undo.now(self.later)
    }

    fn at(&self, path: &str) -> String {
        format!("{}\\{path}", self.name)
    }

    pub fn exists(&self, path: &str) -> bool {
        open(HKEY_LOCAL_MACHINE, &self.at(path), false).is_some()
    }

    fn create(&self, path: &str) -> Res<Key> {
        let mut at = open(HKEY_LOCAL_MACHINE, &self.name, true).ok_or(Fail::key("hive_write"))?;
        for n in path.split('\\') {
            at = match child(at.0, n, true) {
                Some(k) => k,
                None => {
                    let mut k = HKEY::default();
                    // SAFETY: a string that lives until the call returns; the key is closed with the value.
                    said(unsafe { RegCreateKeyExW(at.0, &HSTRING::from(n), None, None, REG_OPTION_BACKUP_RESTORE | REG_OPTION_OPEN_LINK, KEY_ALL_ACCESS, None, &mut k, None) })?;
                    Key(k)
                }
            };
        }
        Ok(at)
    }

    /// A fresh file of what is in it now. What was deleted is not in there any more, not even as leftovers.
    pub fn save(&self, to: &Path) -> Res<()> {
        let k = open(HKEY_LOCAL_MACHINE, &self.name, false).ok_or(Fail::key("hive_open"))?;
        // SAFETY: a string that lives until the call returns.
        let r = unsafe { RegSaveKeyExW(k.0, &HSTRING::from(to), None, REG_LATEST_FORMAT) };
        if r == ERROR_SUCCESS { Ok(()) } else { Err(Fail::code("hive_write", r.0).with(to.display())) }
    }

    fn set(&self, path: &str, value: &str, kind: REG_VALUE_TYPE, data: &[u8]) -> Res<()> {
        let k = self.create(path)?;
        // SAFETY: the data lives until the call returns.
        said(unsafe { RegSetValueExW(k.0, &HSTRING::from(value), None, kind, Some(data)) }).map_err(|e| e.with(value))
    }

    pub fn dword(&self, path: &str, value: &str, v: u32) -> Res<()> {
        self.set(path, value, REG_DWORD, &v.to_le_bytes())
    }

    pub fn string(&self, path: &str, value: &str, v: &str) -> Res<()> {
        self.set(path, value, REG_SZ, &v.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect::<Vec<_>>())
    }

    pub fn binary(&self, path: &str, value: &str, v: &[u8]) -> Res<()> {
        self.set(path, value, REG_BINARY, v)
    }

    /// The values of a key; what lies under it stays.
    pub fn clear_values(&self, path: &str) -> Res<()> {
        let Some(k) = find(HKEY_LOCAL_MACHINE, &self.at(path), true)? else { return Ok(()) };
        loop {
            let mut name = [0u16; 1024];
            let mut n = name.len() as u32;
            // SAFETY: the buffer's own length; the first value is taken until there is none.
            unsafe {
                let r = RegEnumValueW(k.0, 0, Some(PWSTR(name.as_mut_ptr())), &mut n, None, None, None, None);
                if r == ERROR_NO_MORE_ITEMS {
                    return Ok(());
                }
                said(r).and_then(|()| said(RegDeleteValueW(k.0, windows::core::PCWSTR(name.as_ptr())))).map_err(|e| e.with(path))?;
            }
        }
    }

    fn read(&self, path: &str, value: &str) -> Option<(REG_VALUE_TYPE, Vec<u8>)> {
        let k = open(HKEY_LOCAL_MACHINE, &self.at(path), false)?;
        let (mut kind, mut n) = (REG_VALUE_TYPE::default(), 0u32);
        let name = HSTRING::from(value);
        // SAFETY: the second call gets a buffer of the length the first one said.
        unsafe {
            (RegQueryValueExW(k.0, &name, None, Some(&mut kind), None, Some(&mut n)) == ERROR_SUCCESS).then_some(())?;
            let mut b = vec![0u8; n as usize];
            (RegQueryValueExW(k.0, &name, None, Some(&mut kind), Some(b.as_mut_ptr()), Some(&mut n)) == ERROR_SUCCESS).then_some(())?;
            b.truncate(n as usize);
            Some((kind, b))
        }
    }

    pub fn dword_of(&self, path: &str, value: &str) -> Option<u32> {
        let (kind, b) = self.read(path, value)?;
        (kind == REG_DWORD && b.len() == 4).then(|| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    pub fn string_of(&self, path: &str, value: &str) -> Option<String> {
        let (_, b) = self.read(path, value)?;
        let w: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&c| c != 0).collect();
        Some(String::from_utf16_lossy(&w))
    }

    pub fn delete_value(&self, path: &str, value: &str) -> Res<()> {
        let Some(k) = find(HKEY_LOCAL_MACHINE, &self.at(path), true)? else { return Ok(()) };
        // SAFETY: a string that lives until the call returns.
        match unsafe { RegDeleteValueW(k.0, &HSTRING::from(value)) } {
            ERROR_FILE_NOT_FOUND => Ok(()),
            r => said(r).map_err(|e| e.with(value)),
        }
    }

    /// A key with everything under it.
    pub fn delete(&self, path: &str) -> Res<()> {
        delete(HKEY_LOCAL_MACHINE, &self.at(path))
    }

    /// Everything under a key.
    pub fn clear(&self, path: &str) -> Res<()> {
        let Some(k) = find(HKEY_LOCAL_MACHINE, &self.at(path), true)? else { return Ok(()) };
        children(&k).iter().try_for_each(|c| delete(k.0, c))
    }

    pub fn children(&self, path: &str) -> Vec<String> {
        open(HKEY_LOCAL_MACHINE, &self.at(path), false).map(|k| children(&k)).unwrap_or_default()
    }

    /// `ControlSet001`: the one the next start uses.
    pub fn control_set(&self) -> String {
        format!("ControlSet{:03}", self.dword_of("Select", "Current").unwrap_or(1))
    }
}
