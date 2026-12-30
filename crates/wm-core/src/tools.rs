//! Windows' own command line tools, without a window: what they say is read line by line, their percentages move the
//! bar, and a stopped job ends them with everything they started.
use std::io::Read;
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    SetInformationJobObject, TerminateJobObject,
};

use crate::fail::{Fail, Res, io};
use crate::job::Run;

const NO_WINDOW: u32 = 0x0800_0000;

/// How a tool writes its lines.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Says {
    /// The old console code page (most of them).
    Oem,
    Utf8,
    /// sfc.exe
    Utf16,
}

pub fn system(name: &str) -> PathBuf {
    crate::machine::windows_folder().join("System32").join(name)
}

fn tool(name: &str) -> Res<PathBuf> {
    let p = if std::path::Path::new(name).is_absolute() { PathBuf::from(name) } else { system(name) };
    if p.is_file() { Ok(p) } else { Err(Fail::about("tool_missing", name)) }
}

fn oem(b: &[u8]) -> String {
    use windows::Win32::Globalization::{CP_OEMCP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS, MultiByteToWideChar};
    // SAFETY: the buffer is as long as the first call says.
    unsafe {
        let n = MultiByteToWideChar(CP_OEMCP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), b, None);
        let mut w = vec![0u16; n.max(0) as usize];
        MultiByteToWideChar(CP_OEMCP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), b, Some(&mut w));
        String::from_utf16_lossy(&w)
    }
}

/// Cuts the bytes into lines: a progress bar goes back with \r or \b instead of a new line.
pub(crate) struct Lines {
    says: Says,
    open: Vec<u8>,
}

impl Lines {
    pub(crate) fn new(says: Says) -> Lines {
        Lines { says, open: Vec::new() }
    }

    pub(crate) fn feed(&mut self, bytes: &[u8], each: &mut dyn FnMut(&str)) {
        self.open.extend_from_slice(bytes);
        let width = if self.says == Says::Utf16 { 2 } else { 1 };
        let mut from = 0;
        let mut at = 0;
        while at + width <= self.open.len() {
            let ends = matches!(self.open[at], 8 | 10 | 13) && (width == 1 || self.open[at + 1] == 0);
            if ends {
                self.say(from, at, each);
                from = at + width;
            }
            at += width;
        }
        self.open.drain(..from);
    }

    pub(crate) fn end(&mut self, each: &mut dyn FnMut(&str)) {
        let n = self.open.len();
        self.say(0, n, each);
        self.open.clear();
    }

    fn say(&self, from: usize, to: usize, each: &mut dyn FnMut(&str)) {
        let b = &self.open[from..to];
        let s = match self.says {
            Says::Utf8 => String::from_utf8_lossy(b).into_owned(),
            Says::Oem => oem(b),
            Says::Utf16 => String::from_utf16_lossy(&b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()),
        };
        let s = s.trim_matches(|c: char| c.is_whitespace() || c == '\0' || c == '\u{feff}');
        if !s.is_empty() {
            each(s);
        }
    }
}

/// "[====  12.5% ]" and "%12 tamamlandı": the number, if the line is about progress.
pub(crate) fn percent_in(line: &str) -> Option<f64> {
    if line.len() > 160 {
        return None;
    }
    let at = line.find('%')?;
    let digits = |c: char| c.is_ascii_digit() || c == '.' || c == ',';
    let before = line[..at].trim_end();
    let start = before.char_indices().rev().take_while(|c| digits(c.1)).last().map(|c| c.0);
    let number = match start {
        Some(i) => &before[i..],
        None => {
            let after = &line[at + 1..];
            &after[..after.find(|c| !digits(c)).unwrap_or(after.len())]
        }
    };
    number.trim_matches(|c| c == '.' || c == ',').replace(',', ".").parse().ok().filter(|p| (0.0..=100.0).contains(p))
}

/// Everything started in it ends with it.
struct Leash(HANDLE);

// SAFETY: a kernel handle.
unsafe impl Send for Leash {}
unsafe impl Sync for Leash {}

impl Leash {
    fn new() -> Option<Leash> {
        // SAFETY: plain calls with a structure of ours.
        unsafe {
            let job = Leash(CreateJobObjectW(None, None).ok()?);
            let mut limit = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            limit.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            SetInformationJobObject(job.0, JobObjectExtendedLimitInformation, &raw const limit as *const _, size_of_val(&limit) as u32).ok()?;
            Some(job)
        }
    }

    fn cut(&self) {
        // SAFETY: our own job object.
        unsafe { let _ = TerminateJobObject(self.0, 1); }
    }
}

impl Drop for Leash {
    fn drop(&mut self) {
        // SAFETY: closed once.
        unsafe { let _ = CloseHandle(self.0); }
    }
}

/// Runs a tool to its end. `each` gets its lines (without the progress ones). The exit code is the caller's to judge.
pub fn run(run: &Run, name: &str, args: &[&str], says: Says, each: &mut dyn FnMut(&str)) -> Res<u32> {
    run.check()?;
    let mut cmd = Command::new(tool(name)?);
    cmd.args(args);
    go(run, name, cmd, says, each)
}

/// A tool that does not lie in System32.
pub fn run_at(run: &Run, path: &std::path::Path, args: &[&str], says: Says, each: &mut dyn FnMut(&str)) -> Res<u32> {
    run.check()?;
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let mut cmd = Command::new(path);
    cmd.args(args);
    go(run, &name, cmd, says, each)
}

/// The same for the tools with rules of their own about quotation marks: the arguments go as they are.
pub fn run_raw(run: &Run, name: &str, args: &str, says: Says, each: &mut dyn FnMut(&str)) -> Res<u32> {
    run.check()?;
    let mut cmd = Command::new(tool(name)?);
    cmd.raw_arg(args);
    go(run, name, cmd, says, each)
}

fn go(run: &Run, name: &str, mut cmd: Command, says: Says, each: &mut dyn FnMut(&str)) -> Res<u32> {
    let broken = |e| io("tool_failed")(e).with(name);
    let mut child = cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).creation_flags(NO_WINDOW).spawn().map_err(broken)?;
    let leash = Leash::new();
    if let Some(l) = &leash {
        // SAFETY: the child's handle is open as long as `child`.
        unsafe { let _ = AssignProcessToJobObject(l.0, HANDLE(child.as_raw_handle())); }
    }
    let (mut out, mut err) = (child.stdout.take(), child.stderr.take());
    let over = AtomicBool::new(false);
    let code = std::thread::scope(|s| {
        s.spawn(|| {
            while !over.load(Ordering::Relaxed) {
                if run.to_stop() {
                    match &leash {
                        Some(l) => l.cut(),
                        None => return,
                    }
                }
                std::thread::sleep(Duration::from_millis(60));
            }
        });
        let errors = s.spawn(move || {
            let (mut all, mut lines) = (Vec::new(), Lines::new(if says == Says::Utf16 { Says::Oem } else { says }));
            if let Some(e) = err.as_mut() {
                let mut b = Vec::new();
                let _ = e.read_to_end(&mut b);
                lines.feed(&b, &mut |l| all.push(l.to_string()));
                lines.end(&mut |l| all.push(l.to_string()));
            }
            all
        });
        let mut lines = Lines::new(says);
        let mut hear = |l: &str| match percent_in(l) {
            Some(p) => run.percent(p),
            None => each(l),
        };
        let mut buf = [0u8; 8192];
        if let Some(o) = out.as_mut() {
            while let Ok(n) = o.read(&mut buf) {
                if n == 0 {
                    break;
                }
                lines.feed(&buf[..n], &mut hear);
            }
        }
        lines.end(&mut hear);
        let code = child.wait();
        over.store(true, Ordering::Relaxed);
        for l in errors.join().unwrap_or_default() {
            hear(&l);
        }
        code
    });
    run.check()?;
    code.map(|c| c.code().unwrap_or(-1) as u32).map_err(broken)
}

/// A tool whose words go to the details.
pub fn told(r: &Run, name: &str, args: &[&str]) -> Res<u32> {
    run(r, name, args, Says::Oem, &mut |l| r.line(format!("    {l}")))
}

/// DISM. What it says about an error comes with the failure.
pub fn dism(r: &Run, args: &[&str]) -> Res<()> {
    let mut why = String::new();
    let mut all = vec!["/English"];
    all.extend(args);
    let code = run(r, "dism.exe", &all, Says::Oem, &mut |l| {
        if l.starts_with("The ") && !l.starts_with("The operation completed") {
            why = l.to_string();
        }
        r.line(format!("    {l}"));
    })?;
    match code {
        0 | 3010 => Ok(()),
        c => Err(Fail::code("tool_failed", crate::fail::win32(c)).with(if why.is_empty() { "DISM".into() } else { format!("DISM: {why}") })),
    }
}

/// For taking things back: no lines, no stopping.
pub fn quiet(name: &str, args: &[&str]) -> Res<()> {
    let out = Command::new(tool(name)?).args(args).stdin(Stdio::null()).creation_flags(NO_WINDOW).output().map_err(|e| io("tool_failed")(e).with(name))?;
    match out.status.code() {
        Some(0 | 3010) => Ok(()),
        c => Err(Fail::code("tool_failed", crate::fail::win32(c.unwrap_or(-1) as u32)).with(name)),
    }
}

fn base64(b: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(b.len().div_ceil(3) * 4);
    for c in b.chunks(3) {
        let n = (u32::from(c[0]) << 16) | (u32::from(*c.get(1).unwrap_or(&0)) << 8) | u32::from(*c.get(2).unwrap_or(&0));
        for i in 0..4 {
            s.push(if i <= c.len() { A[(n >> (18 - 6 * i)) as usize & 63] as char } else { '=' });
        }
    }
    s
}

/// A few lines of PowerShell, for what Windows offers only there. Returns what it wrote. Values go in through `quoted`.
/// (It looks for its commands in the user's own folder first, where anybody can put some: only Windows' own are left.)
pub fn powershell(r: &Run, script: &str) -> Res<String> {
    let whole = format!(
        "$env:PSModulePath=\"$PSHOME\\Modules\";$ProgressPreference='SilentlyContinue';$ErrorActionPreference='Stop';[Console]::OutputEncoding=[Text.Encoding]::UTF8;try{{{script}}}catch{{[Console]::Out.WriteLine('WMFAIL '+$_.Exception.Message);exit 1}}"
    );
    let code64 = base64(&whole.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>());
    let mut out: Vec<String> = Vec::new();
    let code = run(
        r,
        r"WindowsPowerShell\v1.0\powershell.exe",
        &["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-EncodedCommand", &code64],
        Says::Utf8,
        &mut |l| {
            if !l.starts_with("#< CLIXML") && !l.starts_with("<Objs") {
                out.push(l.to_string());
            }
        },
    )?;
    if code == 0 {
        return Ok(out.join("\n"));
    }
    let why = out.iter().find_map(|l| l.strip_prefix("WMFAIL ")).unwrap_or("PowerShell").to_string();
    Err(Fail::about("tool_failed", why.trim_end_matches('.')))
}

/// A text as PowerShell takes it literally.
pub fn quoted(s: &str) -> String {
    // (PowerShell takes the curly ones for quotation marks too)
    let mut out = String::from("'");
    for c in s.chars() {
        if matches!(c, '\'' | '\u{2018}' | '\u{2019}' | '\u{201a}' | '\u{201b}') {
            out.push(c);
        }
        out.push(c);
    }
    out.push('\'');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::job::tests::a_run;

    #[test]
    fn progress_lines_are_told_from_others() {
        assert_eq!(percent_in("[=====        12.5%            ]"), Some(12.5));
        assert_eq!(percent_in("Verification 42% complete."), Some(42.0));
        assert_eq!(percent_in("%7 tamamlandı"), Some(7.0));
        assert_eq!(percent_in("Doğrulama %12,5"), Some(12.5));
        assert_eq!(percent_in("no number % here"), None);
        assert_eq!(percent_in("200%"), None);
    }

    #[test]
    fn lines_come_out_whole_from_pieces() {
        let mut got = Vec::new();
        let mut l = Lines::new(Says::Utf16);
        let b: Vec<u8> = "bir\r\niki\u{8}ş üç".encode_utf16().flat_map(u16::to_le_bytes).collect();
        for c in b.chunks(3) {
            l.feed(c, &mut |s| got.push(s.to_string()));
        }
        l.end(&mut |s| got.push(s.to_string()));
        assert_eq!(got, ["bir", "iki", "ş üç"]);
    }

    #[test]
    fn a_tool_is_heard_and_its_code_comes_back() {
        let (r, _) = a_run();
        let mut got = Vec::new();
        let code = run_raw(&r, "cmd.exe", "/d /c echo merhaba & echo 50% & exit 7", Says::Oem, &mut |l| got.push(l.to_string())).unwrap();
        assert_eq!((code, got), (7, vec!["merhaba".to_string()]));
        assert_eq!(run(&r, "yok.exe", &[], Says::Oem, &mut |_| {}), Err(Fail::about("tool_missing", "yok.exe")));
    }

    #[test]
    fn stopping_ends_the_tool_and_what_it_started() {
        let (r, _) = a_run();
        let c = r.control.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            c.stop();
        });
        let t = std::time::Instant::now();
        let e = run_raw(&r, "cmd.exe", "/d /c ping -n 30 127.0.0.1", Says::Oem, &mut |_| {});
        assert_eq!(e, Err(Fail::Stopped));
        assert!(t.elapsed() < Duration::from_secs(5), "{:?}", t.elapsed());
    }

    #[test]
    fn powershell_answers_in_any_letters_and_says_why_not() {
        let (r, _) = a_run();
        let odd = "Ş'ı \u{2019} $x `n";
        assert_eq!(powershell(&r, &format!("Write-Output {}", quoted(odd))).unwrap(), odd);
        assert_eq!(powershell(&r, "throw 'olmadı.'"), Err(Fail::about("tool_failed", "olmadı")));
    }
}
