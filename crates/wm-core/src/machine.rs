//! This computer: its Windows, its disks.
use std::path::Path;

use serde::Serialize;
use windows::Win32::Foundation::MAX_PATH;
use windows::Win32::Storage::FileSystem::{
    GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW, GetVolumeNameForVolumeMountPointW,
};
use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_ANY, RegGetValueW};
use windows::core::HSTRING;

/// One value of the running Windows' registry (HKLM).
pub fn reg_text(path: &str, name: &str) -> Option<String> {
    let mut b = vec![0u16; 1024];
    let mut n = (b.len() * 2) as u32;
    // SAFETY: the buffer's own length in bytes.
    let r = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, &HSTRING::from(path), &HSTRING::from(name), RRF_RT_ANY, None, Some(b.as_mut_ptr() as *mut _), Some(&mut n)) };
    r.is_ok().then(|| String::from_utf16_lossy(&b[..(n as usize / 2).min(b.len())]).trim_end_matches('\0').to_string())
}

pub fn reg_dword(path: &str, name: &str) -> Option<u32> {
    let (mut v, mut n) = (0u32, 4u32);
    // SAFETY: four bytes of ours.
    let r = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, &HSTRING::from(path), &HSTRING::from(name), RRF_RT_ANY, None, Some(&raw mut v as *mut _), Some(&mut n)) };
    (r.is_ok() && n == 4).then_some(v)
}

const NT: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";

/// "Windows 11 Pro", "25H2", "26200.7462"
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Windows {
    pub name: String,
    pub release: String,
    pub build: String,
    pub eleven: bool,
}

/// "Windows 11 Pro", out of the build and the edition's id. (The registry's own name says 10 on 11, too.)
pub fn windows_name(build: u32, edition: &str) -> String {
    let edition = match edition {
        "Professional" => "Pro",
        "Core" | "CoreSingleLanguage" | "CoreCountrySpecific" => "Home",
        "ProfessionalWorkstation" => "Pro for Workstations",
        other => other,
    };
    format!("Windows {} {edition}", if build >= 22_000 { 11 } else { 10 }).trim_end().into()
}

pub fn windows() -> Windows {
    let build: u32 = reg_text(NT, "CurrentBuild").and_then(|b| b.parse().ok()).unwrap_or(0);
    let eleven = build >= 22_000;
    Windows {
        name: windows_name(build, &reg_text(NT, "EditionID").unwrap_or_default()),
        release: reg_text(NT, "DisplayVersion").unwrap_or_default(),
        build: format!("{build}.{}", reg_dword(NT, "UBR").unwrap_or(0)),
        eleven,
    }
}

/// "C:\Windows"
pub fn windows_folder() -> std::path::PathBuf {
    use windows::Win32::System::SystemInformation::GetSystemWindowsDirectoryW;
    let mut b = [0u16; MAX_PATH as usize];
    // SAFETY: the buffer's own length.
    let n = unsafe { GetSystemWindowsDirectoryW(Some(&mut b)) } as usize;
    if n == 0 || n > b.len() { r"C:\Windows".into() } else { String::from_utf16_lossy(&b[..n]).into() }
}

/// One of Windows' own places (`FOLDERID_…`).
pub fn known(id: &windows::core::GUID) -> Option<std::path::PathBuf> {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{KF_FLAG_DEFAULT, SHGetKnownFolderPath};
    // SAFETY: the string is ours to free.
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s.map(Into::into)
    }
}

/// The disk Windows runs from: "C:".
pub fn system_drive() -> String {
    // (asked of Windows itself: the environment is the user's to change)
    windows_folder().to_string_lossy().get(..2).unwrap_or("C:").into()
}

/// A computer with an ARM processor (this program runs there too, but Windows' boot files are others).
pub fn arm() -> bool {
    use windows::Win32::System::SystemInformation::{IMAGE_FILE_MACHINE, IMAGE_FILE_MACHINE_ARM64};
    use windows::Win32::System::Threading::{GetCurrentProcess, IsWow64Process2};
    let (mut this, mut native) = (IMAGE_FILE_MACHINE::default(), IMAGE_FILE_MACHINE::default());
    // SAFETY: two values of ours.
    unsafe { IsWow64Process2(GetCurrentProcess(), &mut this, Some(&mut native)) }.is_ok() && native == IMAGE_FILE_MACHINE_ARM64
}

/// Is this the small Windows of a disc or of the recovery environment (Windows PE)?
pub fn from_a_disc() -> bool {
    reg_exists(r"SYSTEM\CurrentControlSet\Control\MiniNT")
}

pub fn reg_exists(path: &str) -> bool {
    use windows::Win32::System::Registry::{HKEY, KEY_READ, KEY_WOW64_64KEY, RegCloseKey, RegOpenKeyExW};
    let mut k = HKEY::default();
    // SAFETY: a string that lives until the call returns; the key is closed.
    unsafe {
        let there = RegOpenKeyExW(HKEY_LOCAL_MACHINE, &HSTRING::from(path), None, KEY_READ | KEY_WOW64_64KEY, &mut k).is_ok();
        if there {
            let _ = RegCloseKey(k);
        }
        there
    }
}

/// Waiting for a restart to finish an update: an image taken now carries the half done update with it.
/// Is an antivirus at work, of whatever make? (Its library is not there in a recovery environment: asked for by name.)
pub fn antivirus() -> bool {
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
    use windows::core::{s, w};
    const ANTIVIRUS: u32 = 4;
    const GOOD: i32 = 0;
    // SAFETY: the library stays loaded; the signature is wscapi.h's.
    unsafe {
        let Some(f) = LoadLibraryExW(w!("wscapi.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok().and_then(|l| GetProcAddress(l, s!("WscGetSecurityProviderHealth"))) else { return false };
        let f = std::mem::transmute::<unsafe extern "system" fn() -> isize, unsafe extern "system" fn(u32, *mut i32) -> i32>(f);
        let mut health = -1;
        f(ANTIVIRUS, &mut health) == 0 && health == GOOD
    }
}

/// The language Windows was installed in: "tr-TR".
pub fn language() -> String {
    language_named(&reg_text(r"SYSTEM\CurrentControlSet\Control\Nls\Language", "InstallLanguage").unwrap_or_default())
}

/// "041F", as the registry has it, is "tr-TR".
pub fn language_named(number: &str) -> String {
    use windows::Win32::Globalization::{LCIDToLocaleName, LOCALE_ALLOW_NEUTRAL_NAMES};
    let id = u32::from_str_radix(number.trim(), 16).unwrap_or(0x409);
    let mut b = [0u16; 85];
    // SAFETY: the buffer's length is known to the call.
    let n = unsafe { LCIDToLocaleName(id, Some(&mut b), LOCALE_ALLOW_NEUTRAL_NAMES) };
    String::from_utf16_lossy(&b[..(n.max(1) - 1) as usize])
}

/// Windows waits for a restart: its parts (CBS) or Windows Update say so, each in a place of its own.
pub fn restart_pending() -> bool {
    [r"Component Based Servicing\RebootPending", r"WindowsUpdate\Auto Update\RebootRequired"].iter().any(|k| reg_exists(&format!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\{k}")))
}

/// A maker's name as people say it.
fn short_maker(name: &str) -> String {
    const KNOWN: &[(&str, &str)] = &[
        ("micro-star", "MSI"), ("asus", "ASUS"), ("gigabyte", "Gigabyte"), ("asrock", "ASRock"), ("lenovo", "Lenovo"), ("hewlett", "HP"), ("hp", "HP"), ("dell", "Dell"), ("acer", "Acer"), ("toshiba", "Toshiba"), ("samsung", "Samsung"),
        ("huawei", "Huawei"), ("monster", "Monster"), ("casper", "Casper"), ("microsoft", "Microsoft"), ("vmware", "VMware"), ("innotek", "VirtualBox"), ("razer", "Razer"), ("fujitsu", "Fujitsu"), ("lg electronics", "LG"), ("intel", "Intel"),
    ];
    let l = name.to_lowercase();
    match KNOWN.iter().find(|(k, _)| l.starts_with(k)) {
        Some((_, n)) => (*n).into(),
        None => name.split([',', '(']).next().unwrap_or(name).trim().trim_end_matches(" Inc.").trim_end_matches(" Ltd.").trim_end_matches(" Co.").trim().into(),
    }
}

/// What the board's own table says, put together: `get` gives a value of it, None where it says nothing.
fn model_of(get: impl Fn(&str) -> Option<String>) -> String {
    // a number alone, or a board's order code, is no name: "1.0", "MS-7E26", "82YM"
    let name = |n: &str| get(n).filter(|v| v.chars().filter(|c| c.is_alphabetic()).count() >= 3 && v.contains(' '));
    let maker = short_maker(&get("SystemManufacturer").or_else(|| get("BaseBoardManufacturer")).unwrap_or_default());
    let board = || get("BaseBoardProduct").map(|b| b.split(" (").next().unwrap_or("").to_string());
    // (Lenovo writes its name into the version, the others into the family or the product)
    let what = if maker == "Lenovo" { name("SystemVersion").or_else(|| name("SystemFamily")) } else { name("SystemProductName").or_else(|| name("SystemFamily")) };
    let what = what.or_else(|| get("SystemProductName").filter(|p| !p.starts_with("MS-") && p.len() > 4)).or_else(board).or_else(|| get("SystemProductName")).unwrap_or_default();
    if maker.is_empty() || what.to_lowercase().starts_with(&maker.to_lowercase()) { what } else { format!("{maker} {what}").trim().into() }
}

/// The maker and the model, as far as the board says anything of use.
pub fn model() -> String {
    model_of(|n| {
        let v = reg_text(r"HARDWARE\DESCRIPTION\System\BIOS", n).unwrap_or_default().trim().to_string();
        let l = v.to_lowercase();
        let empty = l.is_empty() || l.chars().all(|c| c == '0') || l.starts_with("to be filled") || ["none", "default string", "system version", "system manufacturer", "system product name", "not applicable"].contains(&l.as_str());
        (!empty).then_some(v)
    })
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Drive {
    /// "D:"
    pub letter: String,
    pub label: String,
    /// "NTFS", "exFAT", "FAT32"
    pub format: String,
    /// A USB drive or a card.
    pub removable: bool,
    pub free: u64,
    pub size: u64,
    /// There is a Windows on it.
    pub windows: bool,
}

/// The letters that are taken: "C:", "D:"
pub(crate) fn letters() -> Vec<String> {
    // SAFETY: a plain call.
    let mask = unsafe { GetLogicalDrives() };
    (0..26u8).filter(|i| mask & (1 << i) != 0).map(|i| format!("{}:", (b'A' + i) as char)).collect()
}

/// The disks that are there and ready (no network, no discs).
pub fn drives() -> Vec<Drive> {
    letters().iter().filter_map(|l| drive(l)).collect()
}

pub fn drive(letter: &str) -> Option<Drive> {
    let root = HSTRING::from(format!("{letter}\\"));
    let (mut label, mut format) = ([0u16; 64], [0u16; 32]);
    let (mut free, mut size) = (0u64, 0u64);
    // SAFETY: plain calls with buffers of ours.
    unsafe {
        let kind = GetDriveTypeW(&root); // 2 = removable, 3 = fixed
        if kind != 2 && kind != 3 {
            return None;
        }
        GetVolumeInformationW(&root, Some(&mut label), None, None, None, Some(&mut format)).ok()?;
        GetDiskFreeSpaceExW(&root, Some(&mut free), Some(&mut size), None).ok()?;
        let text = |b: &[u16]| String::from_utf16_lossy(&b[..b.iter().position(|&c| c == 0).unwrap_or(0)]);
        Some(Drive {
            letter: letter.into(),
            label: text(&label),
            format: text(&format),
            removable: kind == 2,
            free,
            size,
            windows: Path::new(&format!("{letter}\\Windows\\System32\\config\\SYSTEM")).exists() || Path::new(&format!("{letter}\\Windows\\System32\\ntoskrnl.exe")).exists(),
        })
    }
}

/// The name of a volume; `root` ends in a backslash and needs no letter.
pub fn label_of(root: &Path) -> Option<String> {
    let mut label = [0u16; 64];
    // SAFETY: a buffer of ours.
    unsafe { GetVolumeInformationW(&HSTRING::from(root), Some(&mut label), None, None, None, None) }.ok()?;
    Some(String::from_utf16_lossy(&label[..label.iter().position(|&c| c == 0).unwrap_or(0)]))
}

/// `\\?\Volume{…}\` of a folder or drive root (`C:\`).
pub fn volume_of(root: &str) -> Option<String> {
    let mut b = [0u16; MAX_PATH as usize];
    // SAFETY: a buffer of ours.
    unsafe { GetVolumeNameForVolumeMountPointW(&HSTRING::from(root), &mut b) }.ok()?;
    Some(String::from_utf16_lossy(&b[..b.iter().position(|&c| c == 0).unwrap_or(0)]))
}

/// How much of a disk an image of it has to read: what is used, without the files Windows makes anew.
pub fn to_read(letter: &str) -> u64 {
    let Some(d) = drive(letter) else { return 0 };
    let made_anew: u64 = ["hiberfil.sys", "pagefile.sys", "swapfile.sys"].iter().filter_map(|f| size_of_locked(&format!("{letter}\\{f}"))).sum();
    (d.size - d.free).saturating_sub(made_anew).max(1)
}

/// The size of a file nobody may open: its folder knows it.
fn size_of_locked(path: &str) -> Option<u64> {
    use windows::Win32::Storage::FileSystem::{FindClose, FindFirstFileW, WIN32_FIND_DATAW};
    let mut d = WIN32_FIND_DATAW::default();
    // SAFETY: the handle is closed at once.
    unsafe {
        let h = FindFirstFileW(&HSTRING::from(path), &mut d).ok()?;
        let _ = FindClose(h);
    }
    Some((u64::from(d.nFileSizeHigh) << 32) | u64::from(d.nFileSizeLow))
}

/// Has this process administrator rights?
pub fn elevated() -> bool {
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation};
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    let (mut token, mut e, mut n) = (HANDLE::default(), TOKEN_ELEVATION::default(), 0);
    // SAFETY: the structure's own size; the handle is closed.
    unsafe {
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let r = GetTokenInformation(token, TokenElevation, Some(&raw mut e as *mut _), size_of::<TOKEN_ELEVATION>() as u32, &mut n);
        let _ = CloseHandle(token);
        r.is_ok() && e.TokenIsElevated != 0
    }
}

/// The computer's own name.
pub fn name() -> String {
    std::env::var("COMPUTERNAME").unwrap_or_default()
}

/// "tr-TR"
pub fn region() -> String {
    use windows::Win32::Globalization::GetUserDefaultLocaleName;
    let mut b = [0u16; 85];
    // SAFETY: the buffer's own length.
    let n = unsafe { GetUserDefaultLocaleName(&mut b) } as usize;
    String::from_utf16_lossy(&b[..n.saturating_sub(1)])
}

fn text_of(b: &[u16]) -> String {
    String::from_utf16_lossy(&b[..b.iter().position(|&c| c == 0).unwrap_or(b.len())])
}

/// "Turkey Standard Time"
pub fn time_zone() -> String {
    use windows::Win32::System::Time::{DYNAMIC_TIME_ZONE_INFORMATION, GetDynamicTimeZoneInformation};
    let mut z = DYNAMIC_TIME_ZONE_INFORMATION::default();
    // SAFETY: a structure of ours.
    unsafe { GetDynamicTimeZoneInformation(&mut z) };
    text_of(&z.TimeZoneKeyName)
}

/// Every time zone Windows knows: (its id, its name in the language of Windows, minutes east of Greenwich), from west to east.
pub fn time_zones() -> Vec<(String, String, i32)> {
    use windows::Win32::System::Time::{DYNAMIC_TIME_ZONE_INFORMATION, EnumDynamicTimeZoneInformation};
    let mut all: Vec<_> = (0..)
        .map_while(|i| {
            let mut z = DYNAMIC_TIME_ZONE_INFORMATION::default();
            // SAFETY: a structure of ours.
            (unsafe { EnumDynamicTimeZoneInformation(i, &mut z) } == 0).then(|| (text_of(&z.TimeZoneKeyName), text_of(&z.StandardName), -z.Bias))
        })
        .collect();
    all.sort_by(|a, b| a.2.cmp(&b.2).then_with(|| a.1.cmp(&b.1)));
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_language_has_a_name() {
        assert_eq!(language_named("041F"), "tr-TR");
        assert_eq!(language_named(" 0409 "), "en-US");
        assert_eq!(language_named(""), "en-US");
    }

    #[test]
    fn a_computer_is_called_what_its_owner_calls_it() {
        let m = |all: &[(&str, &str)]| model_of(|n| all.iter().find(|(k, _)| *k == n).map(|(_, v)| v.to_string()));
        assert_eq!(m(&[("SystemManufacturer", "Micro-Star International Co., Ltd."), ("SystemVersion", "1.0"), ("SystemProductName", "MS-7E26"), ("BaseBoardProduct", "B650 GAMING PLUS WIFI (MS-7E26)")]), "MSI B650 GAMING PLUS WIFI");
        assert_eq!(m(&[("SystemManufacturer", "LENOVO"), ("SystemVersion", "Yoga Pro 7 14APH8"), ("SystemFamily", "Yoga Pro 7 14APH8"), ("SystemProductName", "82Y8")]), "Lenovo Yoga Pro 7 14APH8");
        assert_eq!(m(&[("SystemManufacturer", "HP"), ("SystemFamily", "103C_5335KV HP Pavilion"), ("SystemProductName", "HP Pavilion Laptop 15-eg0xxx")]), "HP Pavilion Laptop 15-eg0xxx");
        assert_eq!(m(&[("SystemManufacturer", "Acer"), ("SystemProductName", "Aspire A515-51G"), ("SystemVersion", "V1.05")]), "Acer Aspire A515-51G");
        assert_eq!(m(&[("SystemManufacturer", "VMware, Inc."), ("SystemProductName", "VMware20,1"), ("SystemVersion", "None")]), "VMware20,1");
        assert_eq!(m(&[]), "");
    }

    #[test]
    fn this_computer_has_a_windows_and_its_disk() {
        let w = windows();
        assert!(w.name.starts_with("Windows 1") && w.build.contains('.'), "{w:?}");
        let c = drives().into_iter().find(|d| d.letter == system_drive()).expect("the system disk");
        assert!(c.windows && c.format == "NTFS" && !c.removable && c.size > c.free, "{c:?}");
        assert!(to_read(&c.letter) <= c.size - c.free);
        assert!(volume_of(&format!("{}\\", c.letter)).unwrap().starts_with(r"\\?\Volume{"));
    }

    #[test]
    fn this_computer_has_a_region_and_a_time_zone() {
        assert!(region().contains('-') && !name().is_empty());
        let (all, mine) = (time_zones(), time_zone());
        assert!(all.len() > 100 && all.iter().any(|z| z.0 == mine), "{mine}");
        assert!(all.iter().any(|z| z.0 == "Turkey Standard Time" && z.2 == 180));
        assert!(all.is_sorted_by_key(|z| z.2));
    }
}
