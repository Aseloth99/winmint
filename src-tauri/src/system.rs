//! Small things asked of Windows: open a file, a folder or a page of the settings, select a file in Explorer.
use std::io;
use std::path::Path;

use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize};
use windows::Win32::UI::Shell::{ILCreateFromPathW, ILFree, SHOpenFolderAndSelectItems, ShellExecuteW};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{HSTRING, PCWSTR, w};

/// Opens a file with its program, a folder in Explorer, or an address.
pub fn open(what: &Path) -> io::Result<()> {
    let target = HSTRING::from(what.as_os_str());
    // SAFETY: the strings live through the call.
    let code = unsafe { ShellExecuteW(None, w!("open"), &target, PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) };
    if code.0 as isize > 32 { Ok(()) } else { Err(io::Error::other(format!("ShellExecute {}", code.0 as isize))) }
}

/// Explorer with this file or folder selected. Not `explorer /select,`: a comma in the name breaks that.
pub fn select(path: &Path) {
    let path = HSTRING::from(path.as_os_str());
    std::thread::spawn(move || unsafe {
        // SAFETY: COM for this thread only; the item list is freed after use.
        let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).is_ok();
        let item = ILCreateFromPathW(&path);
        if !item.is_null() {
            let _ = SHOpenFolderAndSelectItems(item, None, 0);
            ILFree(Some(item));
        }
        if com {
            CoUninitialize();
        }
    });
}
