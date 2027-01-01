//! The window has no administrator rights. What needs them is done by a second WinMint (`--isci`) that Windows asks the
//! user about; the two talk through pipes only this user and administrators can open, and each looks who is at the other
//! end. When the window goes, the helper stops, takes back what it has to, and goes too.
use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use windows::Win32::Foundation::{CloseHandle, ERROR_CANCELLED, ERROR_PIPE_CONNECTED, GetLastError, HANDLE, HLOCAL, HWND, LocalFree, WAIT_TIMEOUT};
use windows::Win32::Security::Authorization::{ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1};
use windows::Win32::Security::{GetTokenInformation, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER, TokenUser};
use windows::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAGS_AND_ATTRIBUTES, PIPE_ACCESS_DUPLEX};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, GetNamedPipeClientProcessId, GetNamedPipeServerProcessId, PIPE_NOWAIT, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT,
    SetNamedPipeHandleState,
};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetProcessId, OpenProcess, OpenProcessToken, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW, WaitForSingleObject,
};
use windows::Win32::UI::Shell::{SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
use windows::core::{HSTRING, PCWSTR, PWSTR, w};

use crate::fail::{Fail, Res, io, os};
use crate::job::{Control, Ended, Event, Listener, Run, execute};
use crate::undo::Undos;
use crate::{backup, care, clean, deploy, peek, points, safe, usb, ventoy};

/// The word on the command line that makes a WinMint the helper.
pub const HELPER: &str = "--isci";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "job", content = "ask", rename_all = "camelCase")]
pub enum Request {
    Backup(backup::Ask),
    Clean(clean::Ask),
    Deploy(deploy::Ask),
    Care(care::Care),
    Usb(usb::Ask),
    Ventoy(ventoy::Ask),
    Peek(peek::Ask),
    /// Only takes back what an interrupted job left.
    Tidy,
}

impl Request {
    pub fn needs_admin(&self) -> bool {
        match self {
            Request::Clean(_) | Request::Ventoy(_) => false,
            Request::Care(c) => c.needs_admin(),
            _ => true,
        }
    }

    pub fn title(&self) -> String {
        use crate::lang::t;
        match self {
            Request::Backup(a) => match a.make {
                backup::Make::Image => t("Yedek alma", "Backup").into(),
                backup::Make::Disc => t("Hazır Windows ISO'su", "Ready-Made Windows ISO").into(),
            },
            Request::Clean(_) => t("Temiz kurulum ISO'su", "Clean install ISO").into(),
            Request::Deploy(_) => t("Yedeği diske kurma", "Putting the backup on a disk").into(),
            Request::Care(c) => c.title().into(),
            Request::Usb(_) => t("USB belleğe yazma", "Writing the USB drive").into(),
            Request::Ventoy(_) => t("Ventoy belleğine kopyalama", "Copying to the Ventoy drive").into(),
            Request::Peek(_) => t("Yedeğin içine bakma", "Looking into the backup").into(),
            Request::Tidy => t("Yarım kalan işi toparlama", "Tidying up").into(),
        }
    }

    /// Does the job, here. `tool`: the installer for a disc.
    pub fn run(self, control: Arc<Control>, out: Arc<dyn Listener>, tool: backup::Tool) -> Ended {
        let title = self.title();
        let not = |e: Fail| {
            out.hear(Event::End { how: Ended::Failed, text: e.say(), path: None });
            Ended::Failed
        };
        if crate::machine::elevated() {
            safe::alone();
        }
        // (whoever asks, the window's helper or a command line: the list of what to take back is one for all)
        let mut _only = None;
        let undo = if self.needs_admin() {
            _only = Only::take();
            if _only.is_none() {
                return not(Fail::key("busy"));
            }
            safe::empty_temp();
            match Undos::written() {
                Ok(u) => u,
                Err(e) => return not(e),
            }
        } else {
            Undos::unwritten()
        };
        // (what a power cut left goes first)
        if !undo.is_empty() {
            undo.roll_back(&|t| out.hear(Event::Line { text: t.into() }));
        }
        let run = Run::new(control, undo, out);
        match self {
            Request::Backup(a) => execute(&title, backup::steps(&a, tool), &mut backup::State::new(a), &run),
            Request::Clean(a) => execute(&title, clean::steps(), &mut clean::State::new(a), &run),
            Request::Deploy(a) => {
                let recovery = points::of(&a.image).ok().and_then(|l| l.into_iter().find(|p| p.index == a.index)).is_some_and(|p| p.recovery > 0);
                execute(&title, deploy::steps(&a, recovery), &mut deploy::State::new(a), &run)
            }
            Request::Care(c) => execute(&title, care::steps(&c), &mut care::State(c), &run),
            Request::Usb(a) => execute(&title, usb::steps(), &mut usb::State::new(a), &run),
            Request::Ventoy(a) => execute(&title, ventoy::steps(), &mut ventoy::State::new(a), &run),
            Request::Peek(a) => execute(&title, peek::steps(), &mut peek::State::new(a), &run),
            Request::Tidy => execute(&title, Vec::new(), &mut (), &run),
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Say {
    Language(bool),
    Do(Box<Request>),
    Stop,
}

fn send(file: &Mutex<File>, what: &impl Serialize) -> std::io::Result<()> {
    let mut line = serde_json::to_vec(what)?;
    line.push(b'\n');
    file.lock().unwrap_or_else(|e| e.into_inner()).write_all(&line)
}

/// This user's SID: "S-1-5-21-…".
fn who_am_i() -> Option<String> {
    // SAFETY: the buffer is as long as the first call says, and aligned for the structure; the text is freed.
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).ok()?;
        let mut n = 0;
        let _ = GetTokenInformation(token, TokenUser, None, 0, &mut n);
        let mut b = vec![0u64; (n as usize).div_ceil(8)];
        let ok = GetTokenInformation(token, TokenUser, Some(b.as_mut_ptr() as *mut _), n, &mut n);
        let _ = CloseHandle(token);
        ok.ok()?;
        let mut text = PWSTR::null();
        ConvertSidToStringSidW((*(b.as_ptr() as *const TOKEN_USER)).User.Sid, &mut text).ok()?;
        let s = text.to_string().ok();
        LocalFree(Some(HLOCAL(text.0 as *mut _)));
        s
    }
}

fn pipe_path(name: &str, to_helper: bool) -> String {
    format!(r"\\.\pipe\{name}-{}", if to_helper { "git" } else { "gel" })
}

/// Our end of one pipe, before anybody is at the other.
fn pipe(name: &str, to_helper: bool) -> Res<File> {
    let me = who_am_i().ok_or(Fail::key("helper"))?;
    let mut sd = PSECURITY_DESCRIPTOR::default();
    // SAFETY: the descriptor lives until the pipe is made; the handle goes into the file at once.
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(&HSTRING::from(format!("D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;GA;;;{me})")), SDDL_REVISION_1, &mut sd, None).map_err(os("helper"))?;
        let sa = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: sd.0, bInheritHandle: false.into() };
        let h = CreateNamedPipeW(
            &HSTRING::from(pipe_path(name, to_helper)),
            // (used one way only; a pipe that can only be read could not be told to wait later)
            FILE_FLAGS_AND_ATTRIBUTES(PIPE_ACCESS_DUPLEX.0 | FILE_FLAG_FIRST_PIPE_INSTANCE.0),
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_NOWAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            1 << 16,
            1 << 16,
            0,
            Some(&sa),
        );
        let code = GetLastError();
        LocalFree(Some(HLOCAL(sd.0)));
        if h.is_invalid() { Err(Fail::code("helper", code.0)) } else { Ok(File::from(OwnedHandle::from_raw_handle(h.0))) }
    }
}

/// Waits until `pid` (and nobody else) has opened the other end.
fn wait_for(f: &File, process: HANDLE, pid: u32, until: Instant) -> Res<()> {
    let h = HANDLE(f.as_raw_handle());
    loop {
        // SAFETY: an open pipe handle; the mode is a local.
        unsafe {
            if ConnectNamedPipe(h, None).is_ok() || GetLastError() == ERROR_PIPE_CONNECTED {
                let mut who = 0;
                if GetNamedPipeClientProcessId(h, &mut who).is_ok() {
                    if who != pid {
                        return Err(Fail::key("helper"));
                    }
                    return SetNamedPipeHandleState(h, Some(&(PIPE_READMODE_BYTE | PIPE_WAIT)), None, None).map_err(os("helper"));
                }
            }
            if WaitForSingleObject(process, 20) != WAIT_TIMEOUT || Instant::now() > until {
                return Err(Fail::key("helper"));
            }
        }
    }
}

/// A running helper with administrator rights.
pub struct Helper {
    out: Arc<Mutex<File>>,
    process: OwnedHandle,
}

impl Helper {
    /// Asks Windows (and so the user) for a helper. `Fail::Stopped`: the user said no. `hear` gets everything it says, on
    /// a thread of its own; `None` = it is gone.
    pub fn start(window: Option<isize>, english: bool, hear: impl Fn(Option<Event>) + Send + 'static) -> Res<Helper> {
        let exe = std::env::current_exe().map_err(io("helper"))?;
        Helper::start_with(&exe, "runas", window, english, hear)
    }

    /// Without the question, and without the rights (tests).
    #[doc(hidden)]
    pub fn start_unasked(hear: impl Fn(Option<Event>) + Send + 'static) -> Res<Helper> {
        let exe = std::env::current_exe().map_err(io("helper"))?;
        Helper::start_with(&exe, "open", None, false, hear)
    }

    fn start_with(exe: &Path, verb: &str, window: Option<isize>, english: bool, hear: impl Fn(Option<Event>) + Send + 'static) -> Res<Helper> {
        let mut secret = [0u8; 16];
        ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut secret).map_err(|_| Fail::key("helper"))?;
        let name = format!("WinMint-{}", secret.iter().map(|b| format!("{b:02x}")).collect::<String>());
        let (git, gel) = (pipe(&name, true)?, pipe(&name, false)?);
        let (file, args, verb) = (HSTRING::from(exe), HSTRING::from(format!("{HELPER} {name}")), HSTRING::from(verb));
        let mut e = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
            hwnd: HWND(window.unwrap_or(0) as *mut _),
            lpVerb: PCWSTR(verb.as_ptr()),
            lpFile: PCWSTR(file.as_ptr()),
            lpParameters: PCWSTR(args.as_ptr()),
            nShow: 0,
            ..Default::default()
        };
        // SAFETY: the strings live until the call returns; the process handle is ours.
        let process = unsafe {
            if let Err(x) = ShellExecuteExW(&mut e) {
                return Err(if x.code() == ERROR_CANCELLED.to_hresult() { Fail::Stopped } else { os("helper")(x) });
            }
            if e.hProcess.is_invalid() {
                return Err(Fail::key("helper"));
            }
            OwnedHandle::from_raw_handle(e.hProcess.0)
        };
        let h = HANDLE(process.as_raw_handle());
        // SAFETY: an open process handle.
        let pid = unsafe { GetProcessId(h) };
        let until = Instant::now() + Duration::from_secs(60);
        wait_for(&git, h, pid, until)?;
        wait_for(&gel, h, pid, until)?;
        std::thread::spawn(move || {
            for line in BufReader::new(gel).lines() {
                match line.ok().and_then(|l| serde_json::from_str(&l).ok()) {
                    Some(e) => hear(Some(e)),
                    None => break,
                }
            }
            hear(None);
        });
        let helper = Helper { out: Arc::new(Mutex::new(git)), process };
        send(&helper.out, &Say::Language(english)).map_err(io("helper"))?;
        Ok(helper)
    }

    pub fn ask(&self, r: Request) -> Res<()> {
        send(&self.out, &Say::Do(Box::new(r))).map_err(io("helper"))
    }

    pub fn stop(&self) {
        let _ = send(&self.out, &Say::Stop);
    }

    pub fn alive(&self) -> bool {
        // SAFETY: an open process handle.
        unsafe { WaitForSingleObject(HANDLE(self.process.as_raw_handle()), 0) == WAIT_TIMEOUT }
    }
}

/// The program a process runs.
fn exe_of(pid: u32) -> Option<PathBuf> {
    // SAFETY: the buffer's own length; the handle is closed.
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut b = vec![0u16; 1024];
        let mut n = b.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(b.as_mut_ptr()), &mut n);
        let _ = CloseHandle(h);
        ok.ok()?;
        Some(PathBuf::from(String::from_utf16_lossy(&b[..n as usize])))
    }
}

/// The helper's end of a pipe, if it is a WinMint (this very file) that waits at the other.
fn open(name: &str, to_helper: bool, exe: &Path) -> Res<File> {
    let path = pipe_path(name, to_helper);
    let f = std::fs::OpenOptions::new().read(to_helper).write(!to_helper).open(path).map_err(io("helper"))?;
    let mut pid = 0;
    // SAFETY: an open pipe handle.
    unsafe { GetNamedPipeServerProcessId(HANDLE(f.as_raw_handle()), &mut pid) }.map_err(os("helper"))?;
    let same = exe_of(pid).is_some_and(|p| p.as_os_str().eq_ignore_ascii_case(exe.as_os_str()));
    if same { Ok(f) } else { Err(Fail::key("helper")) }
}

fn good_name(name: &str) -> bool {
    name.strip_prefix("WinMint-").is_some_and(|r| r.len() == 32 && r.chars().all(|c| c.is_ascii_hexdigit()))
}

/// Only one job at a time on this computer, whoever asks.
struct Only(HANDLE);

impl Only {
    fn take() -> Option<Only> {
        use windows::Win32::Foundation::WAIT_FAILED;
        use windows::Win32::System::Threading::CreateMutexW;
        // SAFETY: a handle of ours; an abandoned one is ours too.
        unsafe {
            let h = CreateMutexW(None, false, w!(r"Global\WinMint-is")).ok()?;
            let r = WaitForSingleObject(h, 0);
            if r == WAIT_TIMEOUT || r == WAIT_FAILED {
                let _ = CloseHandle(h);
                return None;
            }
            Some(Only(h))
        }
    }
}

impl Drop for Only {
    fn drop(&mut self) {
        // SAFETY: taken on this thread.
        unsafe {
            let _ = windows::Win32::System::Threading::ReleaseMutex(self.0);
            let _ = CloseHandle(self.0);
        }
    }
}

/// The life of the helper: `WinMint.exe --isci <name>`. Returns when the window is gone.
pub fn serve(name: &str, tool: backup::Tool) -> Res<()> {
    if crate::machine::elevated() {
        safe::alone();
    }
    let exe = std::env::current_exe().map_err(io("helper"))?;
    if !good_name(name) {
        return Err(Fail::key("helper"));
    }
    let from = open(name, true, &exe)?;
    let to = Arc::new(Mutex::new(open(name, false, &exe)?));
    let mut job: Option<(Arc<Control>, std::thread::JoinHandle<()>)> = None;
    for line in BufReader::new(from).lines() {
        let Ok(line) = line else { break };
        match serde_json::from_str::<Say>(&line) {
            Ok(Say::Language(e)) => crate::lang::set_english(e),
            Ok(Say::Stop) => {
                if let Some((c, _)) = &job {
                    c.stop();
                }
            }
            Ok(Say::Do(r)) => {
                let to = to.clone();
                let out: Arc<dyn Listener> = Arc::new(move |e: Event| {
                    let _ = send(&to, &e);
                });
                if job.as_ref().is_some_and(|j| !j.1.is_finished()) {
                    out.hear(Event::End { how: Ended::Failed, text: Fail::key("busy").say(), path: None });
                    continue;
                }
                let control = Arc::new(Control::default());
                let mine = control.clone();
                let thread = std::thread::spawn(move || {
                    r.run(mine, out, tool);
                });
                job = Some((control, thread));
            }
            Err(_) => break,
        }
    }
    // the window is gone: the job stops and takes back what it has to
    if let Some((c, thread)) = job {
        c.stop();
        let _ = thread.join();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_travel_as_lines() {
        let r = Request::Care(care::Care::UpdatePause { days: 7 });
        let line = serde_json::to_string(&Say::Do(Box::new(r.clone()))).unwrap();
        assert!(!line.contains('\n'));
        assert!(matches!(serde_json::from_str::<Say>(&line).unwrap(), Say::Do(x) if *x == r));
        assert!(r.needs_admin() && !Request::Care(care::Care::Battery { file: "x".into() }).needs_admin());
        assert!(serde_json::from_str::<Request>(r#"{"job":"format","ask":"C:"}"#).is_err());
    }

    #[test]
    fn a_pipe_name_is_ours_or_refused() {
        assert!(good_name("WinMint-0123456789abcdef0123456789abcdef"));
        for bad in ["", "WinMint-", r"WinMint-..\x", "x-0123456789abcdef0123456789abcdef", "WinMint-0123456789abcdef0123456789abcdeg"] {
            assert!(!good_name(bad), "{bad}");
        }
        assert!(serve("WinMint-0123456789abcdef0123456789abcdef", b"").is_err());
    }

    #[test]
    fn only_one_job_at_a_time_whoever_asks() {
        let ask = || {
            std::thread::spawn(|| {
                let (tx, rx) = std::sync::mpsc::channel();
                let tx = Mutex::new(tx);
                let how = Request::Tidy.run(Arc::default(), Arc::new(move |e: Event| drop(tx.lock().unwrap().send(e))), b"");
                (how, rx.try_iter().last())
            })
            .join()
            .unwrap()
        };
        let one = Only::take().expect("no WinMint is at work here");
        assert!(matches!(ask(), (Ended::Failed, Some(Event::End { text, .. })) if text == Fail::key("busy").say()));
        drop(one);
        assert!(!matches!(ask(), (_, Some(Event::End { text, .. })) if text == Fail::key("busy").say()));
    }

    #[test]
    fn i_am_somebody() {
        assert!(who_am_i().unwrap().starts_with("S-1-5-21-"));
        assert_eq!(exe_of(std::process::id()).unwrap().file_name(), std::env::current_exe().unwrap().file_name());
    }
}
