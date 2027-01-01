//! A job: steps one after another, with one bar for all of them, that can be stopped at any moment and then leaves the
//! computer as it found it (`undo`).
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

use crate::fail::{Fail, Res};
use crate::lang::t;
use crate::undo::Undos;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StepState {
    Waiting,
    Running,
    Done,
    /// Done, but there is something to read.
    Warned,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Ended {
    Done,
    Warned,
    Failed,
    Stopped,
}

/// What a job says while it runs, in the order it happens.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "camelCase")]
pub enum Event {
    Plan { title: String, steps: Vec<String> },
    #[serde(rename_all = "camelCase")]
    Step { index: usize, state: StepState, note: String },
    /// Of the whole job.
    Percent { value: f64 },
    /// A folder the user can look into while the job is still open.
    Ready { path: String },
    /// For the details below, and the log.
    Line { text: String },
    /// `path`: the file or folder that came out of it.
    End { how: Ended, text: String, path: Option<String> },
}

pub trait Listener: Send + Sync {
    fn hear(&self, e: Event);
}

impl<F: Fn(Event) + Send + Sync> Listener for F {
    fn hear(&self, e: Event) {
        self(e);
    }
}

/// The user's side of a running job.
#[derive(Default)]
pub struct Control {
    stop: AtomicBool,
}

impl Control {
    pub fn stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
    }

    pub fn stopped(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }
}

#[derive(Default)]
struct Place {
    index: usize,
    state: Option<StepState>,
    note: String,
    /// The weight of the steps before, of this one, and of all.
    before: f64,
    here: f64,
    all: f64,
    said: f64,
}

/// What a step gets to work with.
pub struct Run {
    pub control: Arc<Control>,
    pub undo: Undos,
    out: Arc<dyn Listener>,
    place: Mutex<Place>,
    result: Mutex<Option<String>>,
    cut: Mutex<String>,
    /// The step that runs now is not to be cut in the middle.
    whole: AtomicBool,
}

type Body<S> = Box<dyn FnOnce(&mut S, &Run) -> Res<()>>;

pub struct Step<S> {
    name: String,
    /// Its share of the bar.
    weight: f64,
    /// Without it the job is still worth something: a failure is a warning.
    optional: bool,
    /// It goes on until the user has enough: a stop is its good end.
    until_stopped: bool,
    /// Short, and worse when half done than when done: a stop waits for its end.
    whole: bool,
    body: Body<S>,
}

pub fn step<S>(name: impl Into<String>, weight: f64, body: impl FnOnce(&mut S, &Run) -> Res<()> + 'static) -> Step<S> {
    Step { name: name.into(), weight, optional: false, until_stopped: false, whole: false, body: Box::new(body) }
}

impl<S> Step<S> {
    pub fn optional(mut self) -> Step<S> {
        self.optional = true;
        self
    }

    pub fn whole(mut self) -> Step<S> {
        self.whole = true;
        self
    }

    /// Only for the last one.
    pub fn until_stopped(mut self) -> Step<S> {
        self.until_stopped = true;
        self
    }
}

impl Run {
    pub fn new(control: Arc<Control>, undo: Undos, out: Arc<dyn Listener>) -> Run {
        Run { control, undo, out, place: Mutex::default(), result: Mutex::default(), cut: Mutex::default(), whole: AtomicBool::new(false) }
    }

    fn place(&self) -> std::sync::MutexGuard<'_, Place> {
        self.place.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The end of a step that was asked to stop.
    pub fn check(&self) -> Res<()> {
        if self.to_stop() { Err(Fail::Stopped) } else { Ok(()) }
    }

    pub fn to_stop(&self) -> bool {
        self.control.stopped() && !self.whole.load(Ordering::SeqCst)
    }

    pub fn line(&self, text: impl Into<String>) {
        self.out.hear(Event::Line { text: text.into() });
    }

    fn tell_step(&self, p: &Place) {
        self.out.hear(Event::Step { index: p.index, state: p.state.unwrap_or(StepState::Waiting), note: p.note.clone() });
    }

    /// A word next to the step.
    pub fn note(&self, text: impl Into<String>) {
        let mut p = self.place();
        p.note = text.into();
        self.line(format!("  {}", p.note));
        self.tell_step(&p);
    }

    /// What the step is at right now; it changes all the time, so the details do not keep it.
    pub fn doing(&self, text: impl Into<String>) {
        let mut p = self.place();
        p.note = text.into();
        self.tell_step(&p);
    }

    /// Something the user should read; the job goes on.
    pub fn warn(&self, text: impl Into<String>) {
        let mut p = self.place();
        p.state = Some(StepState::Warned);
        p.note = text.into();
        self.line(format!("  {}: {}", t("Uyarı", "Warning"), p.note));
        self.tell_step(&p);
    }

    /// How far this step is (0–100).
    pub fn percent(&self, of_step: f64) {
        let mut p = self.place();
        if p.all <= 0.0 {
            return;
        }
        let v = ((p.before + p.here * of_step.clamp(0.0, 100.0) / 100.0) / p.all * 100.0).min(100.0);
        // (the bar never goes back, and a tenth is the smallest move worth a message)
        if v >= p.said + 0.1 || (v >= 100.0 && p.said < 100.0) {
            p.said = v;
            self.out.hear(Event::Percent { value: v });
        }
    }

    pub fn part(&self, done: u64, all: u64) {
        self.percent(done as f64 / all.max(1) as f64 * 100.0);
    }

    /// What the user has to know if the job does not come to its end from here on.
    pub fn if_cut(&self, text: impl Into<String>) {
        *self.cut.lock().unwrap_or_else(|e| e.into_inner()) = text.into();
    }

    pub fn ready(&self, path: impl AsRef<std::path::Path>) {
        self.out.hear(Event::Ready { path: path.as_ref().display().to_string() });
    }

    /// What the job made.
    pub fn made(&self, path: impl AsRef<std::path::Path>) {
        *self.result.lock().unwrap_or_else(|e| e.into_inner()) = Some(path.as_ref().display().to_string());
    }
}

/// Keeps the computer from falling asleep while a job runs.
struct Awake;

impl Awake {
    fn start() -> Awake {
        use windows::Win32::System::Power::{ES_CONTINUOUS, ES_SYSTEM_REQUIRED, SetThreadExecutionState};
        // SAFETY: a setting of this thread, taken back in `drop`.
        unsafe { SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED) };
        Awake
    }
}

impl Drop for Awake {
    fn drop(&mut self) {
        use windows::Win32::System::Power::{ES_CONTINUOUS, SetThreadExecutionState};
        // SAFETY: see `start`.
        unsafe { SetThreadExecutionState(ES_CONTINUOUS) };
    }
}

/// Runs the steps on this thread, then takes back what has to be taken back.
pub fn execute<S>(title: &str, steps: Vec<Step<S>>, state: &mut S, run: &Run) -> Ended {
    let _awake = Awake::start();
    run.out.hear(Event::Plan { title: title.into(), steps: steps.iter().map(|s| s.name.clone()).collect() });
    run.line(format!("=== {title} ==="));
    run.place().all = steps.iter().map(|s| s.weight).sum();
    let mut warned = false;
    let mut failed: Option<Fail> = None;
    for (index, s) in steps.into_iter().enumerate() {
        {
            let mut p = run.place();
            (p.index, p.state, p.here) = (index, Some(StepState::Running), s.weight);
            p.note.clear();
            run.line(format!("> {}", s.name));
            run.tell_step(&p);
        }
        run.percent(0.0);
        let r = run.check().and_then(|()| {
            run.whole.store(s.whole, Ordering::SeqCst);
            // (a mistake of ours in a step must not leave a half finished thing behind, nor a window that waits forever)
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| (s.body)(state, run))).unwrap_or(Err(Fail::key("crashed")));
            run.whole.store(false, Ordering::SeqCst);
            r
        });
        // (whatever else a stopped step says, it was stopped)
        let r = if run.control.stopped() && !((s.until_stopped || s.whole) && r.is_ok()) { Err(Fail::Stopped) } else { r };
        let mut p = run.place();
        match &r {
            Ok(()) if p.state == Some(StepState::Running) => p.state = Some(StepState::Done),
            Ok(()) => {}
            Err(e) => {
                p.state = Some(if s.optional || *e == Fail::Stopped { StepState::Warned } else { StepState::Failed });
                p.note = e.say();
                run.line(format!("  {}", p.note));
            }
        }
        warned |= p.state == Some(StepState::Warned);
        run.tell_step(&p);
        p.before += s.weight;
        p.here = 0.0;
        drop(p);
        match r {
            Err(e) if !s.optional || e == Fail::Stopped => {
                failed = Some(e);
                break;
            }
            _ => run.percent(0.0),
        }
    }
    // what is taken back must not be stopped by the same wish
    let left = run.undo.roll_back(&|text| run.line(format!("  {text}")));
    let cut = std::mem::take(&mut *run.cut.lock().unwrap_or_else(|e| e.into_inner()));
    let (how, mut text) = match &failed {
        Some(Fail::Stopped) if cut.is_empty() => (Ended::Stopped, t("İşlem durduruldu, yarım kalan dosyalar silindi.", "It was stopped; unfinished files were removed.").to_string()),
        Some(Fail::Stopped) => (Ended::Stopped, cut),
        Some(e) => (Ended::Failed, format!("{} {cut}", e.say())),
        None if warned => (Ended::Warned, String::new()),
        None => (Ended::Done, String::new()),
    };
    if left > 0 {
        let what = if run.undo.is_written() {
            t("Bazı parçalar geri alınamadı; WinMint'i yeniden açınca tekrar denenecek.", "Some parts could not be taken back; WinMint tries again when it is opened next.")
        } else {
            t("Yarım kalan dosya silinemedi. Adı “.winmint” ile biter, kendiniz silebilirsiniz.", "The unfinished file could not be removed. Its name ends in “.winmint”; you can delete it yourself.")
        };
        text = format!("{text} {what}");
    }
    if failed.is_none() {
        run.percent(100.0);
    }
    run.line(format!("=== {} ===", match how {
        Ended::Done | Ended::Warned => t("Bitti", "Finished"),
        Ended::Stopped => t("Durduruldu", "Stopped"),
        Ended::Failed => t("Tamamlanamadı", "Not completed"),
    }));
    let path = run.result.lock().unwrap_or_else(|e| e.into_inner()).take().filter(|_| failed.is_none());
    run.out.hear(Event::End { how, text: text.trim().into(), path });
    how
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[derive(Default)]
    pub struct Heard(pub Mutex<Vec<Event>>);
    impl Listener for Heard {
        fn hear(&self, e: Event) {
            self.0.lock().unwrap().push(e);
        }
    }

    pub fn a_run() -> (Run, Arc<Heard>) {
        let h = Arc::new(Heard::default());
        (Run::new(Arc::default(), Undos::unwritten(), h.clone()), h)
    }

    fn end(h: &Heard) -> Event {
        h.0.lock().unwrap().last().cloned().unwrap()
    }

    #[test]
    fn steps_run_in_order_and_share_one_bar() {
        let (run, h) = a_run();
        let mut seen = Vec::new();
        let steps = vec![
            step("a", 1.0, |s: &mut Vec<i32>, r: &Run| { s.push(1); r.percent(50.0); r.note("tamam"); Ok(()) }),
            step("b", 3.0, |s: &mut Vec<i32>, r: &Run| { s.push(2); r.made("C:\\x.iso"); Ok(()) }),
        ];
        assert_eq!(execute("iş", steps, &mut seen, &run), Ended::Done);
        assert_eq!(seen, [1, 2]);
        let bar: Vec<f64> = h.0.lock().unwrap().iter().filter_map(|e| match e { Event::Percent { value } => Some(*value), _ => None }).collect();
        assert_eq!(bar, [12.5, 25.0, 100.0]);
        assert_eq!(end(&h), Event::End { how: Ended::Done, text: String::new(), path: Some("C:\\x.iso".into()) });
    }

    #[test]
    fn an_optional_step_only_warns_and_a_needed_one_ends_the_job() {
        let (run, h) = a_run();
        let steps = vec![
            step("a", 1.0, |_: &mut (), _: &Run| Err(Fail::key("not_found"))).optional(),
            step("b", 1.0, |_: &mut (), _: &Run| Err(Fail::code("disk_write", 112))),
            step("c", 1.0, |_: &mut (), _: &Run| panic!("must not run")),
        ];
        assert_eq!(execute("iş", steps, &mut (), &run), Ended::Failed);
        assert_eq!(end(&h), Event::End { how: Ended::Failed, text: "Diske yazılamadı. Diskte yer kalmadı.".into(), path: None });
    }

    #[test]
    fn a_crash_in_a_step_is_an_end_like_another() {
        let (run, h) = a_run();
        let dir = std::env::temp_dir().join(format!("wm_crash_{}.wim.winmint", std::process::id()));
        std::fs::write(&dir, "x").unwrap();
        let file = dir.clone();
        let steps = vec![step("a", 1.0, move |_: &mut (), r: &Run| {
            r.undo.later(crate::undo::Undo::File { path: file })?;
            panic!("a mistake")
        })];
        assert_eq!(execute("iş", steps, &mut (), &run), Ended::Failed);
        assert!(matches!(end(&h), Event::End { how: Ended::Failed, text, .. } if text.contains("beklenmeyen")));
        assert!(!dir.exists(), "taken back");
    }

    #[test]
    fn a_whole_step_comes_to_its_end() {
        let (run, h) = a_run();
        let steps = vec![step("a", 1.0, |_: &mut (), r: &Run| {
            r.control.stop();
            r.check()
        })
        .whole()];
        assert_eq!(execute("iş", steps, &mut (), &run), Ended::Done);
        assert!(matches!(end(&h), Event::End { how: Ended::Done, .. }));
        assert!(run.to_stop());
    }

    #[test]
    fn a_stopped_step_is_stopped_whatever_it_says() {
        let (run, h) = a_run();
        let steps = vec![
            step("a", 1.0, |_: &mut (), r: &Run| { r.control.stop(); Err(Fail::key("tool_failed")) }),
            step("b", 1.0, |_: &mut (), _: &Run| panic!("must not run")),
        ];
        assert_eq!(execute("iş", steps, &mut (), &run), Ended::Stopped);
        assert!(matches!(end(&h), Event::End { how: Ended::Stopped, path: None, .. }));
    }
}
