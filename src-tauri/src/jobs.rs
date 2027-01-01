//! The job that runs, the helper with administrator rights that does it, and what became of the earlier ones. There is
//! only one job at a time. The page gets the job as a whole whenever it changed (`wm://job`); the details it asks for.
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};
use wm_core::fail::Fail;
use wm_core::job::{Control, Ended, Event, StepState};
use wm_core::wire::{self, Helper, Request};
use wm_core::{backup, points};

use crate::appstate::{AppState, lock};

/// The installer of the backup disc (`crates/wm-setup`), as the build put it in. Empty in a development build without it.
pub const TOOL: backup::Tool = include_bytes!(concat!(env!("OUT_DIR"), "/WinMintKur.bin"));

/// So long the helper waits for another job before it goes: the next question of Windows comes only after that.
const HELPER_RESTS: Duration = Duration::from_secs(10 * 60);
const LINES: usize = 4000;
const HISTORY: usize = 40;

/// `WinMint.exe --isci <name>`: this process is the helper.
pub fn helper() -> Option<i32> {
    let args: Vec<String> = std::env::args_os().map(|a| a.to_string_lossy().into_owned()).collect();
    if args.get(1).is_none_or(|a| a != wire::HELPER) {
        return None;
    }
    Some(i32::from(wire::serve(args.get(2).map_or("", |n| n), TOOL).is_err()))
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct StepView {
    pub name: String,
    pub state: StepState,
    pub note: String,
}

/// `JobView` in api.ts.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    pub id: u64,
    /// "backup", "clean", "deploy", "usb", "ventoy", "peek", "care", "tidy"
    pub job: String,
    pub title: String,
    pub steps: Vec<StepView>,
    pub percent: f64,
    /// Windows asks the user for permission right now.
    pub asking: bool,
    pub running: bool,
    pub stopping: bool,
    pub how: Option<Ended>,
    pub text: String,
    /// What came out of it.
    pub path: Option<String>,
    /// A folder that is open as long as the job is.
    pub ready: Option<String>,
    /// How long it has been going, in milliseconds.
    pub ms: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Past {
    /// "2026-12-30T14:05:00"
    pub when: String,
    pub job: String,
    pub title: String,
    pub how: Ended,
    pub text: String,
    pub path: Option<String>,
    pub ms: u64,
    pub log: String,
}

#[derive(Default)]
struct Inner {
    view: Option<View>,
    began: Option<Instant>,
    lines: Vec<String>,
    /// Lines that were there before `lines[0]`.
    dropped: usize,
    control: Option<Arc<Control>>,
    /// The folder a finished backup lies in is worth remembering.
    keep: Option<PathBuf>,
}

struct Held {
    helper: Helper,
    number: u64,
    used: Instant,
}

#[derive(Default)]
pub struct Jobs {
    inner: Mutex<Inner>,
    held: Mutex<Option<Held>>,
    next: AtomicU64,
    /// Goes up with every change the page should see.
    pub rev: AtomicU64,
    past: Mutex<Option<Vec<Past>>>,
}

fn kind(r: &Request) -> &'static str {
    match r {
        Request::Backup(_) => "backup",
        Request::Clean(_) => "clean",
        Request::Deploy(_) => "deploy",
        Request::Care(_) => "care",
        Request::Usb(_) => "usb",
        Request::Ventoy(_) => "ventoy",
        Request::Peek(_) => "peek",
        Request::Tidy => "tidy",
    }
}

/// "2026-12-30 14.05.11 Yedek alma.txt"
fn log_name(when: &str, title: &str) -> String {
    let title: String = title.chars().map(|c| if c.is_control() || r#"\/:*?"<>|"#.contains(c) { '_' } else { c }).collect();
    format!("{} {title}.txt", when.replace('T', " ").replace(':', "."))
}

impl Jobs {
    fn bump(&self) {
        self.rev.fetch_add(1, Ordering::Relaxed);
    }

    pub fn busy(&self) -> bool {
        lock(&self.inner).view.as_ref().is_some_and(|v| v.running)
    }

    pub fn percent(&self) -> Option<u32> {
        lock(&self.inner).view.as_ref().filter(|v| v.running).map(|v| v.percent as u32)
    }

    pub fn view(&self) -> Option<View> {
        let i = lock(&self.inner);
        let mut v = i.view.clone()?;
        if v.running {
            v.ms = i.began.map_or(0, |b| b.elapsed().as_millis() as u64);
        }
        Some(v)
    }

    /// The details from line `since` on: (the number of the first one that comes, the lines).
    pub fn lines(&self, since: usize) -> (usize, Vec<String>) {
        let i = lock(&self.inner);
        let from = since.clamp(i.dropped, i.dropped + i.lines.len());
        (from, i.lines[from - i.dropped..].to_vec())
    }

    pub fn stop(&self) {
        {
            let mut i = lock(&self.inner);
            let Some(v) = i.view.as_mut().filter(|v| v.running && !v.stopping && !v.asking) else { return };
            v.stopping = true;
            if let Some(c) = &i.control {
                c.stop();
            }
        }
        if let Some(h) = &*lock(&self.held) {
            h.helper.stop();
        }
        self.bump();
    }

    /// The finished job is no longer shown.
    pub fn close(&self) {
        let mut i = lock(&self.inner);
        if i.view.as_ref().is_some_and(|v| !v.running) {
            *i = Inner::default();
        }
        drop(i);
        self.bump();
    }

    /// Now and then: a helper nobody has needed for a while goes.
    pub fn rest(&self) {
        if !self.busy() {
            let gone = lock(&self.held).take_if(|h| h.used.elapsed() > HELPER_RESTS || !h.helper.alive());
            drop(gone);
        }
    }

    /// The app ends: the helper takes back what it has to and goes by itself when its pipes close. A job in this process
    /// would end with it, in the middle of things: it is waited for until it has taken back its own.
    pub fn end(&self) {
        let here = lock(&self.inner).control.as_ref().inspect(|c| c.stop()).is_some();
        lock(&self.held).take();
        let began = Instant::now();
        while here && self.busy() && began.elapsed() < OWN_END {
            std::thread::sleep(Duration::from_millis(40));
        }
    }

    fn hear(&self, e: Event) -> Option<(View, Option<PathBuf>, Vec<String>)> {
        let mut i = lock(&self.inner);
        let i = &mut *i;
        let v = i.view.as_mut().filter(|v| v.running)?;
        match e {
            Event::Plan { title, steps } => {
                v.title = title;
                v.steps = steps.into_iter().map(|name| StepView { name, state: StepState::Waiting, note: String::new() }).collect();
            }
            Event::Step { index, state, note } => {
                if let Some(s) = v.steps.get_mut(index) {
                    (s.state, s.note) = (state, note);
                }
            }
            Event::Percent { value } => v.percent = value,
            Event::Ready { path } => v.ready = Some(path),
            Event::Line { text } => {
                i.lines.push(text);
                if i.lines.len() > LINES {
                    let n = LINES / 4;
                    i.lines.drain(..n);
                    i.dropped += n;
                }
                return None;
            }
            Event::End { how, text, path } => {
                v.ms = i.began.map_or(0, |b| b.elapsed().as_millis() as u64);
                (v.running, v.stopping, v.ready) = (false, false, None);
                (v.how, v.text, v.path) = (Some(how), text, path);
                i.control = None;
                self.bump();
                return Some((v.clone(), i.keep.take(), i.lines.clone()));
            }
        }
        self.bump();
        None
    }

    // -------------------------------------------------------------------------------------------- earlier jobs

    fn file(dir: &Path) -> PathBuf {
        dir.join("isler.json")
    }

    pub fn past(&self, dir: &Path) -> Vec<Past> {
        lock(&self.past).get_or_insert_with(|| std::fs::read(Self::file(dir)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()).clone()
    }

    fn remember(&self, dir: &Path, p: Past) {
        let mut all = self.past(dir);
        all.insert(0, p);
        for old in all.drain(HISTORY.min(all.len())..) {
            if !old.log.is_empty() && !old.log.contains(['\\', '/']) {
                let _ = std::fs::remove_file(dir.join(LOGS).join(old.log));
            }
        }
        if let Ok(b) = serde_json::to_vec_pretty(&all) {
            let _ = crate::config::atomic_write(&Self::file(dir), &b);
        }
        *lock(&self.past) = Some(all);
    }
}

pub const LOGS: &str = "logs";

/// How long the end of the app waits for a job of its own (a slow USB drive finishes what it is writing first).
pub const OWN_END: Duration = Duration::from_secs(20);

/// Starts a job. Waits while Windows asks the user for permission: not for the window's own thread.
pub fn start(app: &AppHandle, state: &Arc<AppState>, window: Option<isize>, request: Request) -> Result<(), String> {
    let jobs = &state.jobs;
    let admin = request.needs_admin();
    {
        let mut i = lock(&jobs.inner);
        if i.view.as_ref().is_some_and(|v| v.running) {
            return Err("busy".into());
        }
        let id = jobs.next.fetch_add(1, Ordering::Relaxed) + 1;
        let asking = admin && !lock(&jobs.held).as_ref().is_some_and(|h| h.helper.alive());
        let view = View {
            id, job: kind(&request).into(), title: request.title(), steps: vec![], percent: 0.0, asking, running: true, stopping: false, how: None, text: String::new(), path: None, ready: None, ms: 0,
        };
        let keep = match &request {
            Request::Backup(a) => Some(a.folder.clone()),
            _ => None,
        };
        *i = Inner { view: Some(view), began: Some(Instant::now()), keep, ..Inner::default() };
    }
    jobs.bump();
    let r = if admin { by_helper(app, state, window, request) } else { here(app, state, request) };
    if r.is_err() {
        *lock(&jobs.inner) = Inner::default();
        jobs.bump();
    }
    r
}

/// What needs no rights is done by the window's own process.
fn here(app: &AppHandle, state: &Arc<AppState>, request: Request) -> Result<(), String> {
    let control = Arc::new(Control::default());
    lock(&state.jobs.inner).control = Some(control.clone());
    let (app, state) = (app.clone(), state.clone());
    std::thread::Builder::new()
        .name("WinMint-job".into())
        .spawn(move || {
            let (a, s) = (app.clone(), state.clone());
            request.run(control, Arc::new(move |e| heard(&a, &s, e)), TOOL);
        })
        .map(|_| ())
        .map_err(|_| "unexpected".into())
}

fn by_helper(app: &AppHandle, state: &Arc<AppState>, window: Option<isize>, request: Request) -> Result<(), String> {
    let jobs = &state.jobs;
    let old = lock(&jobs.held).take_if(|h| !h.helper.alive());
    drop(old);
    if lock(&jobs.held).is_none() {
        let number = jobs.next.fetch_add(1, Ordering::Relaxed) + 1;
        let (a, s) = (app.clone(), state.clone());
        let hear = move |e: Option<Event>| match e {
            Some(e) => heard(&a, &s, e),
            None => gone(&a, &s, number),
        };
        let english = wm_core::lang::english();
        // (a development build can do without the question, for the parts that need no rights)
        let unasked = cfg!(debug_assertions) && std::env::var_os("WINMINT_UNASKED").is_some();
        let helper = if unasked { Helper::start_unasked(hear) } else { Helper::start(window, english, hear) }.map_err(|e| if e == Fail::Stopped { "uac_no".to_string() } else { e.say() })?;
        *lock(&jobs.held) = Some(Held { helper, number, used: Instant::now() });
        // (Windows gives the front to the helper, which has no window: some other program's would come up over this one)
        if let Some(w) = app.get_webview_window(app_shell::window::MAIN).filter(|_| window.is_some() && app_shell::window::visible(app)) {
            let _ = w.set_focus();
        }
    }
    {
        let mut i = lock(&jobs.inner);
        i.began = Some(Instant::now());
        if let Some(v) = &mut i.view {
            v.asking = false;
        }
    }
    jobs.bump();
    match &mut *lock(&jobs.held) {
        Some(h) => {
            h.used = Instant::now();
            h.helper.ask(request).map_err(|e| e.say())
        }
        None => Err("helper_gone".into()),
    }
}

/// The helper went away in the middle of a job (somebody ended it): it could not even say so.
fn gone(app: &AppHandle, state: &Arc<AppState>, number: u64) {
    let mine = lock(&state.jobs.held).take_if(|h| h.number == number).is_some();
    if mine && state.jobs.busy() && !state.quitting.load(Ordering::Relaxed) {
        let text = crate::lang::t(
            "Yetkili yardımcı beklenmedik şekilde kapandı. WinMint yarım kalanı toparlayacak.",
            "The helper with administrator rights closed unexpectedly. WinMint will clean up what is left.",
        );
        heard(app, state, Event::End { how: Ended::Failed, text: text.into(), path: None });
    }
}

fn heard(app: &AppHandle, state: &Arc<AppState>, e: Event) {
    let Some((v, keep, lines)) = state.jobs.hear(e) else { return };
    if let Some(h) = &mut *lock(&state.jobs.held) {
        h.used = Instant::now();
    }
    let good = matches!(v.how, Some(Ended::Done | Ended::Warned));
    if good && let Some(folder) = keep {
        state.add_place(&folder);
    }
    let when = backup::now();
    let log = log_name(&when, &v.title);
    let dir = state.dir.join(LOGS);
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(dir.join(&log), format!("\u{feff}{}\r\n", lines.join("\r\n")));
    if v.job != "tidy" {
        state.jobs.remember(&state.dir, Past { when, job: v.job.clone(), title: v.title.clone(), how: v.how.unwrap_or(Ended::Done), text: v.text.clone(), path: v.path.clone(), ms: v.ms, log });
    }
    state.bump();
    app_shell::tray::update(app);
    if state.quitting.load(Ordering::Relaxed) {
        return;
    }
    let (kind, key) = match v.how {
        Some(Ended::Done) => ("success", "job_done"),
        Some(Ended::Warned) => ("warn", "job_warned"),
        Some(Ended::Stopped) => ("info", "job_stopped"),
        _ => ("error", "job_failed"),
    };
    // (looking into a backup ends when the user closes it: nothing to tell)
    if v.job != "peek" || !good {
        let folder = v.path.as_ref().map(PathBuf::from).map(|p| if p.is_dir() { p } else { p.parent().map(Path::to_path_buf).unwrap_or_default() }).filter(|p| p.is_dir());
        let arg = if good || v.how == Some(Ended::Stopped) { v.title.clone() } else { format!("{}\u{1}{}", v.title, v.text) };
        match folder {
            Some(f) => crate::notify_path(app, kind, key, &arg, "folder", &f.display().to_string(), false),
            None => crate::notify(app, kind, key, &arg, "show", false),
        }
    }
}

/// What WinMint proposes to call the folder for backups, in its languages.
const OWN_FOLDERS: [&str; 3] = ["WinMint", "WinMint Backups", "WinMint Yedekleri"];

/// Every backup in the folders WinMint knows, at the top of the disks and in its own folders there (a Windows that was
/// set up anew knows no folder yet): the newest first.
pub fn backups(places: &[PathBuf]) -> Vec<points::Found> {
    let mut dirs: Vec<PathBuf> = places.to_vec();
    for d in wm_core::machine::drives() {
        dirs.push(format!("{}\\", d.letter).into());
        dirs.extend(OWN_FOLDERS.iter().map(|f| PathBuf::from(format!("{}\\{f}", d.letter))));
    }
    let mut seen = Vec::new();
    let mut all: Vec<points::Found> = Vec::new();
    for d in dirs {
        let key = d.to_string_lossy().trim_end_matches('\\').to_lowercase();
        if !seen.contains(&key) {
            seen.push(key);
            all.extend(points::in_folder(&d).into_iter().filter(|f| f.points.iter().any(|p| p.ours)));
            all.extend(points::discs_in(&d));
        }
    }
    let newest = |f: &points::Found| f.points.iter().map(|p| p.date.clone()).max().unwrap_or_default();
    all.sort_by_key(|f| std::cmp::Reverse(newest(f)));
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    fn jobs() -> Jobs {
        let j = Jobs::default();
        let v = View { id: 1, job: "care".into(), title: "x".into(), steps: vec![], percent: 0.0, asking: false, running: true, stopping: false, how: None, text: String::new(), path: None, ready: None, ms: 0 };
        *lock(&j.inner) = Inner { view: Some(v), began: Some(Instant::now()), ..Inner::default() };
        j
    }

    #[test]
    fn a_job_is_told_from_its_plan_to_its_end() {
        let j = jobs();
        assert!(j.hear(Event::Plan { title: "Yedek alma".into(), steps: vec!["a".into(), "b".into()] }).is_none());
        j.hear(Event::Step { index: 1, state: StepState::Running, note: "n".into() });
        j.hear(Event::Step { index: 9, state: StepState::Running, note: "n".into() });
        j.hear(Event::Percent { value: 41.7 });
        j.hear(Event::Line { text: "satır".into() });
        let v = j.view().unwrap();
        assert_eq!((v.title.as_str(), v.steps[1].state, v.percent, j.percent()), ("Yedek alma", StepState::Running, 41.7, Some(41)));
        assert_eq!(j.lines(0), (0, vec!["satır".to_string()]));
        assert!(j.busy());
        let (v, _, lines) = j.hear(Event::End { how: Ended::Warned, text: "t".into(), path: Some("C:\\x".into()) }).unwrap();
        assert!(!v.running && v.how == Some(Ended::Warned) && lines.len() == 1);
        assert!(j.hear(Event::End { how: Ended::Done, text: String::new(), path: None }).is_none(), "it ends once");
        assert!(!j.busy() && j.percent().is_none());
        j.close();
        assert!(j.view().is_none());
    }

    #[test]
    fn long_details_lose_their_beginning_but_keep_their_numbers() {
        let j = jobs();
        for i in 0..LINES + 10 {
            j.hear(Event::Line { text: i.to_string() });
        }
        let (from, l) = j.lines(0);
        assert_eq!((from, l[0].as_str()), (LINES / 4, (LINES / 4).to_string().as_str()));
        let (from, l) = j.lines(LINES + 5);
        assert_eq!((from, l.len()), (LINES + 5, 5));
        assert_eq!(j.lines(LINES * 9).1.len(), 0);
    }

    #[test]
    fn earlier_jobs_are_kept_and_the_oldest_go() {
        let dir = std::env::temp_dir().join(format!("wm_past_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(LOGS)).unwrap();
        let j = Jobs::default();
        for i in 0..HISTORY + 3 {
            let log = log_name(&format!("2026-12-30T14:05:{:02}", i % 60), "A/B: ç");
            std::fs::write(dir.join(LOGS).join(&log), "x").unwrap();
            j.remember(&dir, Past { when: i.to_string(), job: "care".into(), title: "x".into(), how: Ended::Done, text: String::new(), path: None, ms: 1, log });
        }
        let again = Jobs::default().past(&dir);
        assert_eq!((again.len(), again[0].when.as_str()), (HISTORY, (HISTORY + 2).to_string().as_str()));
        assert_eq!(std::fs::read_dir(dir.join(LOGS)).unwrap().count(), HISTORY);
        assert_eq!(log_name("2026-12-30T14:05:11", "Yedek alma"), "2026-12-30 14.05.11 Yedek alma.txt");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_page_and_the_core_mean_the_same_jobs() {
        // (the shapes src/lib/api.ts builds)
        for (text, kind_) in [
            (r#"{"job":"tidy"}"#, "tidy"),
            (r#"{"job":"care","ask":{"do":"updatePause","days":30}}"#, "care"),
            (r#"{"job":"care","ask":{"do":"driversSave","folder":"D:\\x"}}"#, "care"),
            (r#"{"job":"peek","ask":{"image":"D:\\y.wim","index":2}}"#, "peek"),
            (r#"{"job":"usb","ask":{"iso":"D:\\y.iso","disk":{"number":3,"mark":"m"}}}"#, "usb"),
            (r#"{"job":"ventoy","ask":{"iso":"D:\\y.iso","stick":{"number":3,"mark":"m"},"same":"replace"}}"#, "ventoy"),
            (r#"{"job":"deploy","ask":{"image":"D:\\y.wim","index":1,"disk":{"number":3,"mark":"m"},"computer":null,"drivers":[]}}"#, "deploy"),
            (r#"{"job":"backup","ask":{"source":"C:","folder":"D:\\Yedek","file":"a","make":"disc","add":false,"name":"a","small":true,"check":true,"recovery":true,"leaveOut":["wifi"],"setup":null}}"#, "backup"),
            (r#"{"job":"clean","ask":{"iso":"D:\\w.iso","folder":"D:\\","file":"a","region":"tr-TR","timeZone":"Turkey Standard Time","account":"Ayşe","computer":null,"oldComputer":true,"privacy":true,"noEncryption":false,"without":[],"programs":["7zip.7zip"],"drivers":[],"check":true}}"#, "clean"),
        ] {
            let r: Request = serde_json::from_str(text).unwrap_or_else(|e| panic!("{text}: {e}"));
            assert_eq!(kind(&r), kind_);
        }
    }
}
