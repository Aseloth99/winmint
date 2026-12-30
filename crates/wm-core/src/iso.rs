//! Install media: opens an .iso without giving it a drive letter, and writes a new bootable one straight to its place.
//! Both are Windows' own (virtdisk.dll, IMAPI2): no `oscdimg.exe` has to be shipped, and nothing is copied to the system
//! disk first.
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::{CloseHandle, ERROR_SUCCESS, HANDLE};
use windows::Win32::Storage::FileSystem::GetVolumeInformationW;
use windows::Win32::Storage::Imapi::{
    BootOptions, EmulationNone, FsiFileSystemUDF, IBootOptions, IFileSystemImage2, IFsiDirectoryItem, MsftFileSystemImage, PlatformEFI, PlatformX86,
};
use windows::Win32::Storage::Vhd::{
    ATTACH_VIRTUAL_DISK_FLAG_NO_DRIVE_LETTER, ATTACH_VIRTUAL_DISK_FLAG_READ_ONLY, AttachVirtualDisk, GetVirtualDiskPhysicalPath,
    OPEN_VIRTUAL_DISK_FLAG_NONE, OpenVirtualDisk, VIRTUAL_DISK_ACCESS_READ, VIRTUAL_STORAGE_TYPE, VIRTUAL_STORAGE_TYPE_DEVICE_ISO,
    VIRTUAL_STORAGE_TYPE_VENDOR_MICROSOFT,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize, IDispatch, IStream, STGM_READ, STGM_SHARE_DENY_WRITE};
use windows::Win32::System::Ole::{SafeArrayCreateVector, SafeArrayDestroy, SafeArrayPutElement};
use windows::Win32::System::Variant::{VARIANT, VT_VARIANT};
use windows::Win32::UI::Shell::SHCreateStreamOnFileEx;
use windows::core::{BSTR, HSTRING, Interface, PWSTR};

use crate::fail::{Fail, Res, io, os};

/// COM for this thread, for as long as it lives.
pub struct Com(bool);

impl Com {
    pub fn start() -> Com {
        // SAFETY: balanced in `drop` (not when the thread already has another apartment).
        Com(unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok())
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: the partner of `start`.
            unsafe { CoUninitialize() };
        }
    }
}

/// An .iso opened by Windows, seen only by us: no drive letter, no window of the Explorer. It closes with the value, and
/// also when the process dies.
pub struct Disc {
    h: HANDLE,
    root: PathBuf,
}

// SAFETY: a kernel handle.
unsafe impl Send for Disc {}

impl Drop for Disc {
    fn drop(&mut self) {
        // SAFETY: our handle, closed once; that detaches the disc.
        unsafe { let _ = CloseHandle(self.h); }
    }
}

impl Disc {
    pub fn open(iso: &Path) -> Res<Disc> {
        let kind = VIRTUAL_STORAGE_TYPE { DeviceId: VIRTUAL_STORAGE_TYPE_DEVICE_ISO, VendorId: VIRTUAL_STORAGE_TYPE_VENDOR_MICROSOFT };
        let check = |e: windows::Win32::Foundation::WIN32_ERROR| if e == ERROR_SUCCESS { Ok(()) } else { Err(Fail::code("iso_open", e.0).with(iso.display())) };
        let mut h = HANDLE::default();
        // SAFETY: out parameters are locals; the buffer's length is given in bytes.
        unsafe {
            check(OpenVirtualDisk(&kind, &HSTRING::from(iso), VIRTUAL_DISK_ACCESS_READ, OPEN_VIRTUAL_DISK_FLAG_NONE, None, &mut h))?;
            let mut disc = Disc { h, root: PathBuf::new() };
            check(AttachVirtualDisk(h, None, ATTACH_VIRTUAL_DISK_FLAG_READ_ONLY | ATTACH_VIRTUAL_DISK_FLAG_NO_DRIVE_LETTER, 0, None, None))?;
            let mut buf = [0u16; 260];
            let mut bytes = size_of_val(&buf) as u32;
            check(GetVirtualDiskPhysicalPath(h, &mut bytes, PWSTR(buf.as_mut_ptr())))?;
            let dev = String::from_utf16_lossy(&buf[..buf.iter().position(|&c| c == 0).unwrap_or(0)]); // \\.\CDROM1
            let number: String = dev.chars().rev().take_while(char::is_ascii_digit).collect::<Vec<_>>().into_iter().rev().collect();
            disc.root = format!(r"\\?\GLOBALROOT\Device\CdRom{number}\").into();
            // the file system is there a moment later
            for _ in 0..100 {
                if disc.root.read_dir().is_ok() {
                    return Ok(disc);
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
        }
        Err(Fail::about("iso_open", iso.display()))
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn label(&self) -> String {
        let mut buf = [0u16; 64];
        // SAFETY: a buffer of ours.
        let ok = unsafe { GetVolumeInformationW(&HSTRING::from(self.root.as_path()), Some(&mut buf), None, None, None, None) };
        let n = buf.iter().position(|&c| c == 0).unwrap_or(0);
        ok.map(|_| String::from_utf16_lossy(&buf[..n])).unwrap_or_default()
    }

    /// Has it got what Windows' own setup media have?
    /// For the processors of nearly all computers (x64); others need other answers and other boot files.
    pub fn for_pcs(&self) -> bool {
        self.root.join(r"efi\boot\bootx64.efi").is_file()
    }

    pub fn is_windows_setup(&self) -> bool {
        self.root.join(r"sources\boot.wim").is_file() && self.root.join(r"efi\microsoft\boot\efisys.bin").is_file()
    }
}

/// The name of the discs with a backup.
pub const OURS: &str = "WINMINT";

/// The name of a disc, read from the file itself: opening a disc through Windows takes a moment, and most are none of ours.
pub fn name_of(iso: &Path) -> Option<String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(iso).ok()?;
    let mut sector = |n: u32| {
        let mut b = [0u8; 2048];
        f.seek(SeekFrom::Start(n as u64 * 2048)).and_then(|_| f.read_exact(&mut b)).ok().map(|_| b)
    };
    let number = |b: &[u8; 2048], at: usize| u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]);
    // UDF: the anchor says where the descriptions lie; the one of the volume (6) has its name, the last one is an 8
    let anchor = sector(256).filter(|b| b[0] == 2)?;
    for n in 0..(number(&anchor, 16) / 2048).min(64) {
        let b = sector(number(&anchor, 20).checked_add(n)?)?;
        match b[0] {
            6 => {
                let name = &b[84..212];
                let used = &name[1..(name[127] as usize).clamp(1, 127)];
                return Some(match name[0] {
                    16 => String::from_utf16_lossy(&used.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect::<Vec<_>>()),
                    _ => used.iter().map(|&c| c as char).collect(),
                });
            }
            8 => break,
            _ => {}
        }
    }
    None
}

/// Where the parts of a new disc come from.
pub struct Parts<'a> {
    /// The folder (or the opened disc) whose content is the ground.
    pub ground: &'a Path,
    /// What of it is left out: paths in the disc, `sources\install.wim`.
    pub without: Vec<String>,
    /// Files put in (or in the place of others): the path in the disc, and the file.
    pub with: Vec<(String, PathBuf)>,
    pub label: String,
}

fn stream(file: &Path) -> Res<IStream> {
    // SAFETY: a string that lives until the call returns.
    unsafe { SHCreateStreamOnFileEx(&HSTRING::from(file), (STGM_READ | STGM_SHARE_DENY_WRITE).0, 0, false, None) }.map_err(|e| os("file_read")(e).with(file.display()))
}

/// The two ways it starts: the old BIOS (where the ground has it) and UEFI.
fn boot(ground: &Path) -> Res<Vec<IBootOptions>> {
    let mut all = Vec::new();
    for (file, platform) in [(r"boot\etfsboot.com", PlatformX86), (r"efi\microsoft\boot\efisys.bin", PlatformEFI)] {
        let path = ground.join(file);
        if !path.is_file() {
            continue;
        }
        // SAFETY: COM is started by the caller.
        unsafe {
            let b: IBootOptions = CoCreateInstance(&BootOptions, None, CLSCTX_INPROC_SERVER).map_err(os("iso_make"))?;
            b.AssignBootImage(&stream(&path)?).map_err(os("iso_make"))?;
            b.SetPlatformId(platform).map_err(os("iso_make"))?;
            b.SetEmulation(EmulationNone).map_err(os("iso_make"))?;
            all.push(b);
        }
    }
    Ok(all)
}

fn set_boot(image: &IFileSystemImage2, all: &[IBootOptions]) -> windows::core::Result<()> {
    // SAFETY: the array holds copies of the variants and is destroyed after the call.
    unsafe {
        let list = SafeArrayCreateVector(VT_VARIANT, 0, all.len() as u32);
        for (i, b) in all.iter().enumerate() {
            let v = VARIANT::from(b.cast::<IDispatch>()?);
            SafeArrayPutElement(list, &(i as i32), &raw const v as *const _)?;
        }
        let r = image.SetBootImageOptionsArray(list);
        let _ = SafeArrayDestroy(list);
        r
    }
}

/// The folder in the disc, made where it is missing.
fn folder(root: &IFsiDirectoryItem, path: &str) -> windows::core::Result<()> {
    let mut so_far = String::new();
    for part in path.split('\\').filter(|p| !p.is_empty()) {
        so_far = format!("{so_far}\\{part}");
        // SAFETY: strings that live until the calls return.
        unsafe {
            if root.get_Item(&BSTR::from(&so_far)).is_err() {
                root.AddDirectory(&BSTR::from(&so_far))?;
            }
        }
    }
    Ok(())
}

/// Everything in a folder, the folders (without a file) before what is in them.
fn below(root: &Path) -> std::io::Result<Vec<(String, Option<PathBuf>)>> {
    fn go(dir: &Path, at: &str, all: &mut Vec<(String, Option<PathBuf>)>) -> std::io::Result<()> {
        for e in std::fs::read_dir(dir)? {
            let e = e?;
            let path = format!("{at}{}", e.file_name().to_string_lossy());
            if e.file_type()?.is_dir() {
                all.push((path.clone(), None));
                go(&e.path(), &format!("{path}\\"), all)?;
            } else {
                all.push((path, Some(e.path())));
            }
        }
        Ok(())
    }
    let mut all = Vec::new();
    go(root, "", &mut all)?;
    Ok(all)
}

/// Writes the disc to `out`, in one go: `seen` gets (written, all) and says false to stop. Returns the SHA-256 of what
/// was written. (COM has to be started.)
pub fn write(parts: &Parts, out: &Path, seen: &dyn Fn(u64, u64) -> bool) -> Res<Vec<u8>> {
    // (Windows keeps notes in one file of the temporary folder: two discs at once get in each other's way)
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let making = os("iso_make");
    // SAFETY: COM calls with strings and streams that live until they return.
    unsafe {
        let image: IFileSystemImage2 = CoCreateInstance(&MsftFileSystemImage, None, CLSCTX_INPROC_SERVER).map_err(&making)?;
        image.SetFreeMediaBlocks(i32::MAX).map_err(&making)?;
        image.SetFileSystemsToCreate(FsiFileSystemUDF).map_err(&making)?;
        image.SetUDFRevision(0x102).map_err(&making)?;
        image.SetVolumeName(&BSTR::from(parts.label.chars().take(32).collect::<String>())).map_err(&making)?;
        let root = image.Root().map_err(&making)?;
        // (not `AddTree`: it does not take the path of a disc that has no letter)
        let gone: Vec<String> = parts.without.iter().chain(parts.with.iter().map(|w| &w.0)).map(|p| p.to_lowercase()).collect();
        for (at, file) in below(parts.ground).map_err(|e| io("file_read")(e).with(parts.ground.display()))? {
            if gone.contains(&at.to_lowercase()) {
                continue;
            }
            match file {
                None => folder(&root, &at).map_err(&making)?,
                Some(f) => root.AddFile(&BSTR::from(format!("\\{at}")), &stream(&f)?).map_err(|e| os("iso_make")(e).with(&at))?,
            }
        }
        for (at, file) in &parts.with {
            if let Some((dir, _)) = at.rsplit_once('\\') {
                folder(&root, dir).map_err(&making)?;
            }
            root.AddFile(&BSTR::from(format!("\\{at}")), &stream(file)?).map_err(|e| os("iso_make")(e).with(at))?;
        }
        let boot = boot(parts.ground)?;
        if !boot.is_empty() {
            set_boot(&image, &boot).map_err(&making)?;
        }
        let made = image.CreateResultImage().map_err(&making)?;
        let all = made.TotalBlocks().map_err(&making)? as u64 * made.BlockSize().map_err(&making)? as u64;
        copy(&made.ImageStream().map_err(&making)?, all, out, seen)
    }
}

fn copy(from: &IStream, all: u64, out: &Path, seen: &dyn Fn(u64, u64) -> bool) -> Res<Vec<u8>> {
    let broken = |e: std::io::Error| io("disk_write")(e).with(out.display());
    let mut file = File::create(out).map_err(broken)?;
    let mut sum = ring::digest::Context::new(&ring::digest::SHA256);
    let mut buf = vec![0u8; 4 << 20];
    let mut done = 0u64;
    while done < all {
        if !seen(done, all) {
            return Err(Fail::Stopped);
        }
        let mut n = 0u32;
        // SAFETY: the buffer's own length.
        unsafe { from.Read(buf.as_mut_ptr() as *mut _, buf.len() as u32, Some(&mut n)) }.ok().map_err(os("iso_make"))?;
        if n == 0 {
            return Err(Fail::about("iso_make", format!("{done} / {all}")));
        }
        file.write_all(&buf[..n as usize]).map_err(broken)?;
        sum.update(&buf[..n as usize]);
        done += u64::from(n);
    }
    file.sync_all().map_err(broken)?;
    seen(done, all);
    Ok(sum.finish().as_ref().to_vec())
}
