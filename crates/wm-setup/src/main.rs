//! WinMintKur.exe: what the backup disc opens. It puts a backup onto a disk and does nothing else. It runs only in the
//! small system of such a disc (Windows PE), never in an installed Windows.
#![windows_subsystem = "windows"]

mod app;
mod find;
mod paint;

use std::cell::RefCell;

use app::{Act, App, Do, Page};
use paint::Canvas;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Globalization::GetUserDefaultUILanguage;
use windows::Win32::Graphics::Gdi::{AddFontResourceExW, FR_PRIVATE, BeginPaint, BitBlt, EndPaint, InvalidateRect, PAINTSTRUCT, SRCCOPY, ScreenToClient};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_DOWN, VK_ESCAPE, VK_F10, VK_LEFT, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_SPACE, VK_TAB, VK_UP};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, w};

struct Window {
    app: App,
    canvas: Option<Canvas>,
}

thread_local! {
    static WINDOW: RefCell<Option<Window>> = const { RefCell::new(None) };
}

/// The small system draws everything at 100 %, however fine the screen is.
fn scale(w: i32, h: i32) -> f32 {
    (w as f32 / 960.0).min(h as f32 / 720.0).clamp(0.8, 4.0)
}

fn with<T>(f: impl FnOnce(&mut Window) -> T) -> Option<T> {
    WINDOW.with(|x| x.try_borrow_mut().ok()?.as_mut().map(f))
}

fn again(hwnd: HWND) {
    // SAFETY: our own window.
    unsafe { let _ = InvalidateRect(Some(hwnd), None, false); }
}

fn press(hwnd: HWND, a: Act) {
    match with(|s| s.app.act(a)).unwrap_or(Do::Nothing) {
        Do::Nothing => {}
        Do::Restart => {
            // (the small system restarts anyway when this program ends)
            let _ = wm_core::tools::quiet("wpeutil.exe", &["reboot"]);
            // SAFETY: our own window.
            unsafe { let _ = DestroyWindow(hwnd); }
        }
        Do::Off => {
            let _ = wm_core::tools::quiet("wpeutil.exe", &["shutdown"]);
        }
    }
    again(hwnd);
}

fn point(l: LPARAM) -> (i32, i32) {
    ((l.0 & 0xFFFF) as i16 as i32, ((l.0 >> 16) & 0xFFFF) as i16 as i32)
}

unsafe extern "system" fn heard(hwnd: HWND, msg: u32, wp: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: the window's own messages, with what Windows says they carry.
    unsafe {
        match msg {
            WM_ERASEBKGND => return LRESULT(1),
            WM_SIZE => {
                let (w, h) = point(l);
                if w > 0 && h > 0 {
                    with(|s| s.canvas = Some(Canvas::new(w, h, scale(w, h))));
                    again(hwnd);
                }
            }
            WM_PAINT => {
                let mut p = PAINTSTRUCT::default();
                let dc = BeginPaint(hwnd, &mut p);
                with(|s| {
                    if let Some(c) = &mut s.canvas {
                        s.app.draw(c);
                        let _ = BitBlt(dc, 0, 0, c.w, c.h, Some(c.dc), 0, 0, SRCCOPY);
                    }
                });
                let _ = EndPaint(hwnd, &p);
            }
            WM_TIMER => {
                if with(|s| s.app.hear()).unwrap_or(false) {
                    again(hwnd);
                }
            }
            WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP => {
                let (x, y) = point(l);
                let hit = with(|s| {
                    let k = s.canvas.as_ref().map_or(1.0, |c| c.scale);
                    s.app.mouse = (x as f32 / k, y as f32 / k);
                    s.app.hits.iter().find(|h| h.at.has(x as f32 / k, y as f32 / k)).map(|h| h.act)
                })
                .flatten();
                if msg == WM_LBUTTONDOWN {
                    with(|s| (s.app.down, s.app.focus) = (hit, None));
                } else if msg == WM_LBUTTONUP {
                    let down = with(|s| s.app.down.take()).flatten();
                    if let Some(a) = hit.filter(|a| down == Some(*a)) {
                        press(hwnd, a);
                    }
                }
                again(hwnd);
            }
            WM_MOUSEWHEEL => {
                let mut p = POINT::default();
                let _ = ScreenToClient(hwnd, &mut p);
                with(|s| s.app.wheel((wp.0 >> 16) as i16 > 0));
                again(hwnd);
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                let shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
                let key = wp.0 as u16;
                let act = with(|s| {
                    let a = &mut s.app;
                    match key {
                        k if k == VK_TAB.0 => a.step(shift),
                        k if k == VK_DOWN.0 || k == VK_RIGHT.0 => a.step(false),
                        k if k == VK_UP.0 || k == VK_LEFT.0 => a.step(true),
                        k if k == VK_SPACE.0 => return a.focus,
                        k if k == VK_RETURN.0 => return a.enter(),
                        k if k == VK_ESCAPE.0 => return Some(Act::Back),
                        _ => {}
                    }
                    None
                })
                .flatten();
                if key == VK_F10.0 && shift {
                    // the way to a console, as Windows' own setup has it
                    let _ = std::process::Command::new(wm_core::tools::system("cmd.exe")).spawn();
                    return LRESULT(0);
                }
                if let Some(a) = act {
                    press(hwnd, a);
                }
                again(hwnd);
                if msg == WM_KEYDOWN {
                    return LRESULT(0);
                }
            }
            WM_CLOSE => return LRESULT(0), // (Alt+F4 would restart the computer in the middle of the work)
            WM_DESTROY => PostQuitMessage(0),
            _ => {}
        }
        DefWindowProcW(hwnd, msg, wp, l)
    }
}

/// Pictures of every page with made-up content, for looking at them.
fn pictures(dir: &std::path::Path) {
    let _ = std::fs::create_dir_all(dir);
    for (name, page) in [("ariyor", Page::Looking), ("yok", Page::Nothing), ("yedek", Page::Backups), ("disk", Page::Disks), ("emin", Page::Sure), ("is", Page::Working), ("bitti", Page::Ended)] {
        let mut c = Canvas::new(1440, 900, scale(1440, 900));
        let mut a = App::sample(page);
        if page == Page::Sure {
            a.draw(&mut c);
            a.act(Act::Tick);
        }
        a.draw(&mut c);
        let _ = c.save(&dir.join(format!("{name}.bmp")));
    }
}

fn main() {
    // the language WinMint had when it made the disc; else the one of the small system (0x1F = Turkish)
    let said = std::fs::read_to_string(wm_core::tools::system(wm_core::start::LANGUAGE)).ok();
    // SAFETY: a plain call.
    wm_core::lang::set_english(said.map_or_else(|| unsafe { GetUserDefaultUILanguage() } & 0x3FF != 0x1F, |l| l.trim() != "tr"));
    let args: Vec<String> = std::env::args().collect();
    if let Some(i) = args.iter().position(|a| a == "--resim") {
        wm_core::lang::set_english(args.iter().any(|a| a == "--en"));
        return pictures(std::path::Path::new(args.get(i + 1).map_or("resim", |s| s.as_str())));
    }
    if wm_core::machine::reg_exists(r"SYSTEM\CurrentControlSet\Control\MiniNT") {
        run();
    }
}

fn run() {
    // SAFETY: the usual life of a window, on this thread.
    unsafe {
        let _ = windows::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        // (where the disc brought them along)
        AddFontResourceExW(&HSTRING::from(wm_core::tools::system(wm_core::start::LETTERS).as_path()), FR_PRIVATE, None);
        let mut app = App::new(false);
        app.look(true);
        WINDOW.with(|x| *x.borrow_mut() = Some(Window { app, canvas: None }));
        let me = GetModuleHandleW(None).unwrap_or_default();
        let class = WNDCLASSW { lpfnWndProc: Some(heard), hInstance: me.into(), lpszClassName: w!("WinMintKur"), hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default() };
        RegisterClassW(&class);
        let (w, h) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
        let Ok(hwnd) = CreateWindowExW(WS_EX_APPWINDOW, class.lpszClassName, w!("WinMint"), WS_POPUP | WS_VISIBLE, 0, 0, w, h, None, None, Some(me.into()), None) else { return };
        let _ = SetForegroundWindow(hwnd);
        SetTimer(Some(hwnd), 1, 40, None);
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
}
