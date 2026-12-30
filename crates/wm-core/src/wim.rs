//! Windows image files (.wim) through wimgapi.dll, the library DISM itself stands on. It is part of every Windows 10
//! and 11 (and of Windows PE), so nothing has to be shipped, and it says what it does: which file it reads (the file
//! can be left out there and then), how far it is, and it stops when asked to.
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use windows::Win32::Foundation::{GetLastError, HANDLE, HLOCAL, LocalFree};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows::core::{BOOL, HSTRING, PCSTR, PCWSTR, w};

use crate::fail::{Fail, Res};

type Callback = unsafe extern "system" fn(u32, usize, isize, *mut c_void) -> u32;

macro_rules! api {
    ($($name:ident: fn($($t:ty),*) $(-> $r:ty)?;)*) => {
        #[allow(non_snake_case)]
        struct Api { $($name: unsafe extern "system" fn($($t),*) $(-> $r)?,)* }

        impl Api {
            fn load() -> Option<Api> {
                // SAFETY: the library stays loaded for the life of the process; the signatures are wimgapi.h's.
                unsafe {
                    let lib = LoadLibraryExW(w!("wimgapi.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
                    Some(Api {
                        $($name: std::mem::transmute::<unsafe extern "system" fn() -> isize, unsafe extern "system" fn($($t),*) $(-> $r)?>(
                            GetProcAddress(lib, PCSTR(concat!(stringify!($name), "\0").as_ptr()))?,
                        ),)*
                    })
                }
            }
        }
    };
}

api! {
    WIMCreateFile: fn(PCWSTR, u32, u32, u32, u32, *mut u32) -> HANDLE;
    WIMCloseHandle: fn(HANDLE) -> BOOL;
    WIMSetTemporaryPath: fn(HANDLE, PCWSTR) -> BOOL;
    WIMGetImageCount: fn(HANDLE) -> u32;
    WIMCaptureImage: fn(HANDLE, PCWSTR, u32) -> HANDLE;
    WIMLoadImage: fn(HANDLE, u32) -> HANDLE;
    WIMApplyImage: fn(HANDLE, PCWSTR, u32) -> BOOL;
    WIMGetImageInformation: fn(HANDLE, *mut *mut c_void, *mut u32) -> BOOL;
    WIMSetImageInformation: fn(HANDLE, *const c_void, u32) -> BOOL;
    WIMRegisterMessageCallback: fn(HANDLE, Callback, *mut c_void) -> u32;
    WIMUnregisterMessageCallback: fn(HANDLE, Option<Callback>) -> BOOL;
    WIMMountImageHandle: fn(HANDLE, PCWSTR, u32) -> BOOL;
    WIMUnmountImageHandle: fn(HANDLE, u32) -> BOOL;
    WIMCommitImageHandle: fn(HANDLE, u32, *mut HANDLE) -> BOOL;
    WIMExtractImagePath: fn(HANDLE, PCWSTR, PCWSTR, u32) -> BOOL;
    WIMDeleteImage: fn(HANDLE, u32) -> BOOL;
    WIMExportImage: fn(HANDLE, HANDLE, u32) -> BOOL;
}

fn api() -> Res<&'static Api> {
    static API: OnceLock<Option<Api>> = OnceLock::new();
    API.get_or_init(Api::load).as_ref().ok_or_else(|| Fail::key("wim_missing"))
}

const GENERIC_READ: u32 = 0x8000_0000;
const GENERIC_WRITE: u32 = 0x4000_0000;
const GENERIC_MOUNT: u32 = 0x2000_0000;
const CREATE_NEW: u32 = 1;
const OPEN_EXISTING: u32 = 3;
const VERIFY: u32 = 0x2;
const MOUNT_READONLY: u32 = 0x200;
/// Links and junctions are kept to the letter. Without it a junction that leads out of the captured folder is left out,
/// and in a snapshot shown through a link every one of them does (`C:\Documents and Settings`).
const LINKS_AS_THEY_ARE: u32 = 0x100;
/// NO_DIRACL | NO_FILEACL
const NO_RIGHTS: u32 = 0x30;

const MSG: u32 = 0x8000 + 0x1476;
const MSG_PROGRESS: u32 = MSG + 2;
const MSG_PROCESS: u32 = MSG + 3;
const MSG_RANGE: u32 = MSG + 5;
const MSG_COMPRESS: u32 = MSG + 8;
const MSG_ERROR: u32 = MSG + 9;
const SAID_OK: u32 = 0;
const SAID_SKIP: u32 = 0xFFFF_FFFE;
const SAID_ABORT: u32 = 0xFFFF_FFFF;

/// How tightly the files are packed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pack {
    Fast,
    Small,
}

impl Pack {
    fn code(self) -> u32 {
        match self {
            Pack::Fast => 1,
            Pack::Small => 2,
        }
    }
}

/// Who listens while a long call runs. Every method may be called from other threads.
pub trait Watch: Sync {
    fn percent(&self, _done: u32) {}
    /// A capture has been through all the files; from now on it packs them.
    fn packing(&self) {}
    /// Asked for every file and folder of a capture (while it packs: for every file once more): does it go into the image?
    fn takes(&self, _path: &str) -> bool {
        true
    }
    /// Is this file worth packing (a film or a zip only costs time)?
    fn packs(&self, _path: &str) -> bool {
        true
    }
    /// A file could not be read or written. True: go on without it (else the whole call fails).
    fn trouble(&self, _path: &str, _code: u32) -> bool {
        false
    }
    fn stop(&self) -> bool {
        false
    }
}

pub struct Quiet;
impl Watch for Quiet {}

unsafe fn text(p: usize) -> String {
    // (names may hold half a character, which Windows does not mind)
    if p == 0 { String::new() } else { unsafe { String::from_utf16_lossy(PCWSTR(p as *const u16).as_wide()) } }
}

/// `user` is a `&&dyn Watch` that lives as long as the registration (`listen`).
unsafe extern "system" fn heard(msg: u32, w: usize, l: isize, user: *mut c_void) -> u32 {
    // SAFETY: see above; the pointers of the messages are valid during the call (wimgapi.h).
    unsafe {
        let watch = *(user as *const &dyn Watch);
        if watch.stop() {
            return SAID_ABORT;
        }
        match msg {
            MSG_PROGRESS => watch.percent(w as u32),
            MSG_RANGE => watch.packing(),
            MSG_PROCESS if l != 0 && !watch.takes(&text(w)) => *(l as *mut BOOL) = BOOL(0),
            MSG_COMPRESS if l != 0 && !watch.packs(&text(w)) => *(l as *mut BOOL) = BOOL(0),
            MSG_ERROR if watch.trouble(&text(w), l as u32) => return SAID_SKIP,
            _ => {}
        }
        SAID_OK
    }
}

fn last(key: &'static str) -> Fail {
    // SAFETY: reads the thread's last error.
    let code = unsafe { GetLastError() }.0;
    if code == 1223 || code == 1235 { Fail::Stopped } else { Fail::code(key, code) }
}

struct Handle(HANDLE);

// SAFETY: wimgapi handles are plain kernel-like handles without a thread of their own.
unsafe impl Send for Handle {}

impl Drop for Handle {
    fn drop(&mut self) {
        if let Ok(a) = api() {
            // SAFETY: a handle of ours, closed once.
            unsafe { let _ = (a.WIMCloseHandle)(self.0); }
        }
    }
}

fn valid(h: HANDLE, key: &'static str) -> Res<Handle> {
    if h.0.is_null() || h.is_invalid() { Err(last(key)) } else { Ok(Handle(h)) }
}

/// An open image file.
pub struct Wim {
    h: Handle,
    pub path: PathBuf,
}

/// One image in it.
pub struct Image<'a> {
    h: Handle,
    wim: &'a Wim,
}

/// While it lives, `watch` hears what the calls on this file do.
struct Listening<'a> {
    wim: &'a Wim,
    _watch: Box<&'a dyn Watch>,
}

impl Drop for Listening<'_> {
    fn drop(&mut self) {
        if let Ok(a) = api() {
            // SAFETY: the registration of `listen`.
            unsafe { let _ = (a.WIMUnregisterMessageCallback)(self.wim.h.0, Some(heard)); }
        }
    }
}

impl Wim {
    fn make(path: &Path, access: u32, how: u32, pack: u32, temp: &Path) -> Res<Wim> {
        let a = api()?;
        // SAFETY: strings that live until the calls return.
        unsafe {
            let h = (a.WIMCreateFile)(PCWSTR(HSTRING::from(path).as_ptr()), access, how, 0, pack, &mut 0);
            let wim = Wim { h: valid(h, "wim_open")?, path: path.into() };
            if !(a.WIMSetTemporaryPath)(wim.h.0, PCWSTR(HSTRING::from(temp).as_ptr())).as_bool() {
                return Err(last("wim_open"));
            }
            Ok(wim)
        }
    }

    /// A new, empty file.
    pub fn create(path: &Path, pack: Pack, temp: &Path) -> Res<Wim> {
        Wim::make(path, GENERIC_READ | GENERIC_WRITE, CREATE_NEW, pack.code(), temp)
    }

    pub fn open(path: &Path, temp: &Path) -> Res<Wim> {
        Wim::make(path, GENERIC_READ, OPEN_EXISTING, 0, temp)
    }

    /// To show an image as a folder nobody can change.
    pub fn open_to_show(path: &Path, temp: &Path) -> Res<Wim> {
        Wim::make(path, GENERIC_READ | GENERIC_MOUNT, OPEN_EXISTING, 0, temp)
    }

    /// To add images, and to change those in it.
    pub fn open_to_change(path: &Path, temp: &Path) -> Res<Wim> {
        Wim::make(path, GENERIC_READ | GENERIC_WRITE | GENERIC_MOUNT, OPEN_EXISTING, 0, temp)
    }

    fn listen<'a>(&'a self, watch: &'a dyn Watch) -> Res<Listening<'a>> {
        let user = Box::new(watch);
        // SAFETY: the box lives in the returned guard, which ends the registration first.
        let at = unsafe { (api()?.WIMRegisterMessageCallback)(self.h.0, heard, &raw const *user as *mut c_void) };
        if at == u32::MAX { Err(last("wim_open")) } else { Ok(Listening { wim: self, _watch: user }) }
    }

    pub fn count(&self) -> u32 {
        // SAFETY: an open file.
        api().map(|a| unsafe { (a.WIMGetImageCount)(self.h.0) }).unwrap_or(0)
    }

    pub fn image(&self, index: u32) -> Res<Image<'_>> {
        // SAFETY: an open file.
        Ok(Image { h: valid(unsafe { (api()?.WIMLoadImage)(self.h.0, index) }, "wim_image")?, wim: self })
    }

    /// Adds the files under `root` as a new image. Every file is read back while it is packed when `check` is on.
    pub fn capture(&self, root: &Path, check: bool, watch: &dyn Watch) -> Res<Image<'_>> {
        self.capture_with(root, if check { VERIFY } else { 0 }, watch)
    }

    /// Without the files' owners and rights: that needs no administrator (tests).
    #[doc(hidden)]
    pub fn capture_plain(&self, root: &Path, watch: &dyn Watch) -> Res<Image<'_>> {
        self.capture_with(root, VERIFY | NO_RIGHTS, watch)
    }

    fn capture_with(&self, root: &Path, flags: u32, watch: &dyn Watch) -> Res<Image<'_>> {
        let a = api()?;
        crate::hive::privileges(); // (Windows' own files are read by the backup right)
        let _on = self.listen(watch)?;
        // SAFETY: strings that live until the call returns; the callback is registered for the call.
        let h = unsafe { (a.WIMCaptureImage)(self.h.0, PCWSTR(HSTRING::from(root).as_ptr()), flags | LINKS_AS_THEY_ARE) };
        match valid(h, "wim_capture") {
            Ok(h) => Ok(Image { h, wim: self }),
            Err(_) if watch.stop() => Err(Fail::Stopped),
            Err(e) => Err(e),
        }
    }

    pub fn delete(&self, index: u32) -> Res<()> {
        // SAFETY: an open file.
        ok(unsafe { (api()?.WIMDeleteImage)(self.h.0, index) }, "wim_change")
    }

    /// The XML list of the images.
    pub fn xml(&self) -> Res<String> {
        information(self.h.0)
    }
}

fn ok(b: BOOL, key: &'static str) -> Res<()> {
    if b.as_bool() { Ok(()) } else { Err(last(key)) }
}

fn information(h: HANDLE) -> Res<String> {
    // SAFETY: the buffer is the library's until LocalFree; its length is in bytes.
    unsafe {
        let (mut p, mut n) = (std::ptr::null_mut(), 0);
        ok((api()?.WIMGetImageInformation)(h, &mut p, &mut n), "wim_image")?;
        let s = String::from_utf16_lossy(std::slice::from_raw_parts(p as *const u16, n as usize / 2));
        LocalFree(Some(HLOCAL(p)));
        Ok(s.trim_start_matches('\u{feff}').trim_end_matches('\0').to_string())
    }
}

impl Image<'_> {
    pub fn xml(&self) -> Res<String> {
        information(self.h.0)
    }

    pub fn set_xml(&self, xml: &str) -> Res<()> {
        let wide: Vec<u16> = std::iter::once(0xFEFF).chain(xml.encode_utf16()).collect();
        // SAFETY: a buffer of ours, its length in bytes.
        ok(unsafe { (api()?.WIMSetImageInformation)(self.h.0, wide.as_ptr() as *const c_void, wide.len() as u32 * 2) }, "wim_change")
    }

    /// Unpacks the whole image into a folder or onto a disk.
    pub fn apply(&self, to: &Path, watch: &dyn Watch) -> Res<()> {
        self.apply_with(to, VERIFY, watch)
    }

    #[doc(hidden)]
    pub fn apply_plain(&self, to: &Path, watch: &dyn Watch) -> Res<()> {
        self.apply_with(to, VERIFY | NO_RIGHTS, watch)
    }

    fn apply_with(&self, to: &Path, flags: u32, watch: &dyn Watch) -> Res<()> {
        let a = api()?;
        crate::hive::privileges();
        let _on = self.wim.listen(watch)?;
        // SAFETY: strings that live until the call returns; the callback is registered for the call.
        let done = unsafe { (a.WIMApplyImage)(self.h.0, PCWSTR(HSTRING::from(to).as_ptr()), flags | LINKS_AS_THEY_ARE) };
        match ok(done, "wim_apply") {
            Err(_) if watch.stop() => Err(Fail::Stopped),
            r => r,
        }
    }

    /// One file of the image (`\Users\Ada\note.txt`) to a file on the disk.
    pub fn extract(&self, inside: &str, to: &Path) -> Res<()> {
        // SAFETY: strings that live until the call returns.
        ok(unsafe { (api()?.WIMExtractImagePath)(self.h.0, PCWSTR(HSTRING::from(inside).as_ptr()), PCWSTR(HSTRING::from(to).as_ptr()), 0) }, "wim_extract")
    }

    /// Shows the image as a folder; `Mounted` ends it.
    pub fn mount(&self, at: &Path, to_change: bool, watch: &dyn Watch) -> Res<()> {
        let _on = self.wim.listen(watch)?;
        // SAFETY: strings that live until the call returns.
        ok(unsafe { (api()?.WIMMountImageHandle)(self.h.0, PCWSTR(HSTRING::from(at).as_ptr()), if to_change { 0 } else { MOUNT_READONLY }) }, "wim_mount")
    }

    /// Writes what was changed in the mounted folder back into the image.
    pub fn commit(&self, watch: &dyn Watch) -> Res<()> {
        let _on = self.wim.listen(watch)?;
        // SAFETY: a mounted image; no new handle is asked for.
        ok(unsafe { (api()?.WIMCommitImageHandle)(self.h.0, 0, std::ptr::null_mut()) }, "wim_change")
    }

    pub fn unmount(&self, watch: &dyn Watch) -> Res<()> {
        let _on = self.wim.listen(watch)?;
        // SAFETY: a mounted image.
        ok(unsafe { (api()?.WIMUnmountImageHandle)(self.h.0, 0) }, "wim_mount")
    }

    /// Copies the image into another file (that is how a file gets rid of what deleted images left).
    pub fn export(&self, to: &Wim, watch: &dyn Watch) -> Res<()> {
        let _on = to.listen(watch)?;
        // SAFETY: two open files.
        ok(unsafe { (api()?.WIMExportImage)(self.h.0, to.h.0, 0) }, "wim_change")
    }
}

#[cfg(test)]
mod tests {
    use std::os::windows::process::CommandExt;
    use std::sync::Mutex;

    use super::*;

    #[derive(Default)]
    struct Seen {
        paths: Mutex<Vec<String>>,
        percent: Mutex<Vec<u32>>,
    }
    impl Watch for Seen {
        fn percent(&self, done: u32) {
            self.percent.lock().unwrap().push(done);
        }
        fn takes(&self, path: &str) -> bool {
            self.paths.lock().unwrap().push(path.into());
            !path.ends_with(r"\secret.txt")
        }
        fn packs(&self, path: &str) -> bool {
            !path.ends_with(".zip")
        }
    }

    struct Stopped;
    impl Watch for Stopped {
        fn stop(&self) -> bool {
            true
        }
    }

    fn junction(at: &Path, to: &str) {
        // (cmd's own quoting)
        let done = std::process::Command::new("cmd").raw_arg(format!("/c mklink /J \"{}\" \"{to}\"", at.display())).creation_flags(0x0800_0000).output().unwrap();
        assert!(done.status.success());
    }

    /// Two images in one file, a junction that leads out of the folder, a file left out, everything back again.
    #[test]
    #[ignore = "administrator"]
    fn a_folder_goes_into_an_image_and_comes_back() {
        let dir = std::env::temp_dir().join(format!("wm-wim-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (from, temp, back) = (dir.join("from"), dir.join("temp"), dir.join("back"));
        for d in [&from.join("Kullanıcı ığüşöç"), &temp, &back] {
            std::fs::create_dir_all(d).unwrap();
        }
        let big: Vec<u8> = (0..3_000_000u32).flat_map(|i| (i / 7).to_le_bytes()).collect();
        std::fs::write(from.join("Kullanıcı ığüşöç").join("büyük.bin"), &big).unwrap();
        std::fs::write(from.join("secret.txt"), b"x").unwrap();
        std::fs::write(from.join("a.zip"), &big[..100_000]).unwrap();
        junction(&from.join("Belgeler"), r"C:\Windows\Fonts");
        let file = dir.join("yedek.wim");
        let seen = Seen::default();
        {
            let w = Wim::create(&file, Pack::Fast, &temp).unwrap();
            let i = w.capture_plain(&from, &seen).unwrap();
            assert!(i.xml().unwrap().contains("<TOTALBYTES>"));
        }
        assert!(seen.paths.lock().unwrap().iter().any(|p| p.ends_with(r"\Kullanıcı ığüşöç\büyük.bin")));
        assert!(seen.percent.lock().unwrap().iter().all(|p| *p <= 100));
        // a second one behind it; a stopped one leaves the file as it was
        std::fs::write(from.join("yeni.txt"), b"ikinci").unwrap();
        let one = file.metadata().unwrap().len();
        {
            let w = Wim::open_to_change(&file, &temp).unwrap();
            assert_eq!(w.capture_plain(&from, &Stopped).err(), Some(Fail::Stopped));
            assert_eq!(w.count(), 1);
            w.capture_plain(&from, &Quiet).unwrap();
            assert_eq!(w.count(), 2);
        }
        // the same content is not packed twice
        assert!(file.metadata().unwrap().len() < one + one / 2);
        let w = Wim::open(&file, &temp).unwrap();
        let i = w.image(2).unwrap();
        assert!(crate::check::whole(&file, &mut |_| true).unwrap());
        i.apply_plain(&back, &Quiet).unwrap();
        assert_eq!(std::fs::read(back.join("Kullanıcı ığüşöç").join("büyük.bin")).unwrap(), big);
        assert_eq!(std::fs::read(back.join("yeni.txt")).unwrap(), b"ikinci");
        assert_eq!(std::fs::read_link(back.join("Belgeler")).unwrap(), Path::new(r"C:\Windows\Fonts"));
        i.extract(r"\yeni.txt", &dir.join("tek.txt")).unwrap();
        assert_eq!(std::fs::read(dir.join("tek.txt")).unwrap(), b"ikinci");
        // the first one had the secret left out
        let first = dir.join("ilk");
        std::fs::create_dir_all(&first).unwrap();
        w.image(1).unwrap().apply_plain(&first, &Quiet).unwrap();
        assert!(!first.join("secret.txt").exists() && first.join("a.zip").is_file() && !first.join("yeni.txt").exists());
        drop(w);
        let w = Wim::open_to_change(&file, &temp).unwrap();
        w.delete(1).unwrap();
        assert_eq!(w.count(), 1);
        drop(w);
        // a damaged file does not pass
        let mut b = std::fs::read(&file).unwrap();
        let at = b.len() / 3;
        b[at..at + 4096].iter_mut().for_each(|x| *x ^= 0x5A);
        std::fs::write(&file, b).unwrap();
        assert!(crate::check::whole(&file, &mut |_| true).unwrap_err().is("image_broken"));
        std::fs::remove_dir(from.join("Belgeler")).unwrap();
        std::fs::remove_dir(back.join("Belgeler")).unwrap();
        std::fs::remove_dir(first.join("Belgeler")).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
