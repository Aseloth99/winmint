//! What is on the screen, page by page, and what the choices do.
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use wm_core::deploy;
use wm_core::disks::{self, Chosen, Disk};
use wm_core::job::{Control, Ended, Event, StepState};
use wm_core::lang::{bytes, t};
use wm_core::tf;
use wm_core::wire::Request;

use crate::find::{self, Backup, DriverFolder};
use crate::paint::{At, Canvas, Color, Rect, rect};

// (the app's own colours: dark, with its green)
const BG: Color = 0x1F1F1F;
const CARD: Color = 0x2A2A2A;
const ROW: Color = 0x323232;
const ROW_ON: Color = 0x2C4032;
const LINE: Color = 0x404040;
const PIT: Color = 0x1E1E1E;
const TEXT: Color = 0xE8E8E8;
const MUTED: Color = 0xA6A6A6;
const FAINT: Color = 0x757575;
const ACCENT: Color = 0x66BB6A;
const DARK: Color = 0x141414;
const MINT: Color = 0x6BDC93;
const WARN: Color = 0xFFB066;
const BAD: Color = 0xFF7B72;
const BAD_FILL: Color = 0xC9443C;

/// The app's icon, 128 × 128, RGBA (scripts/icons.py).
const ICON: &[u8] = include_bytes!("simge_128.rgba");

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Page {
    Looking,
    Nothing,
    Backups,
    Disks,
    Sure,
    Working,
    Ended,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Act {
    Backup(usize),
    Disk(usize),
    Driver(usize),
    Next,
    Back,
    Rescan,
    Tick,
    Verify,
    Start,
    Stop,
    Details,
    Restart,
    Off,
}

enum News {
    Found(Vec<Backup>, Vec<Disk>, Vec<DriverFolder>),
    Drivers(PathBuf, usize),
    Job(Event),
}

#[derive(Clone, Copy, PartialEq)]
enum Look {
    Plain,
    Main,
    Danger,
}

pub struct Hit {
    pub at: Rect,
    pub act: Act,
}

pub struct App {
    pub page: Page,
    backups: Vec<Backup>,
    disks: Vec<Disk>,
    drivers: Vec<DriverFolder>,
    added: Vec<PathBuf>,
    loading: Option<PathBuf>,
    /// How many of the added ones were taken at once.
    loaded: usize,
    backup: usize,
    disk: Option<usize>,
    sure: bool,
    /// Read the whole backup before the disk is erased.
    verify: bool,
    title: String,
    steps: Vec<(String, StepState, String)>,
    percent: f64,
    lines: Vec<String>,
    details: bool,
    end: Option<(Ended, String)>,
    started: Instant,
    took: Duration,
    asked_stop: bool,
    control: Arc<Control>,
    news: (Sender<News>, Receiver<News>),
    pub hits: Vec<Hit>,
    pub focus: Option<Act>,
    pub mouse: (f32, f32),
    pub down: Option<Act>,
    scroll: usize,
    turn: f32,
    /// Only pictures: nothing is looked for and nothing runs.
    quiet: bool,
}

pub enum Do {
    Nothing,
    Restart,
    Off,
}

fn time(d: Duration) -> String {
    let s = d.as_secs();
    if s < 3600 { format!("{}:{:02}", s / 60, s % 60) } else { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) }
}

/// "2026-12-30T11:05:00" as people write it.
fn date(d: &str) -> String {
    let p: Vec<&str> = d.split(['-', 'T', ':']).collect();
    if p.len() < 5 {
        return d.into();
    }
    const TR: [&str; 12] = ["Ocak", "Şubat", "Mart", "Nisan", "Mayıs", "Haziran", "Temmuz", "Ağustos", "Eylül", "Ekim", "Kasım", "Aralık"];
    const EN: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let m = p[1].parse::<usize>().unwrap_or(1).clamp(1, 12) - 1;
    format!("{} {} {}, {}:{}", p[2].trim_start_matches('0'), t(TR[m], EN[m]), p[0], p[3], p[4])
}

/// What lies on a disk, for the person who is about to erase it.
fn content(d: &Disk) -> String {
    let mut named: Vec<String> = d
        .parts
        .iter()
        .filter_map(|p| p.drive.as_ref())
        .map(|v| {
            let name = if v.label.is_empty() { v.letter.clone() } else { format!("{} {}", v.letter, v.label) };
            tf!("{} ({} dolu)", "{} ({} used)", if v.windows && !name.contains("Windows") { format!("{name}, Windows") } else { name }, bytes(v.size - v.free))
        })
        .collect();
    named.extend(d.unseen().map(|p| tf!("okunamayan bölüm ({})", "a partition that cannot be read ({})", bytes(p.size))));
    if !named.is_empty() {
        named.join(" · ")
    } else if d.parts.is_empty() {
        if d.blank { t("Boş disk", "Empty disk") } else { t("Windows'un tanıdığı bölüm yok; başka bir sistemin dosyaları olabilir", "No partitions Windows knows; another system's files may be on it") }.into()
    } else {
        tf!("{} bölüm", "{} partitions", d.parts.len())
    }
}

impl App {
    pub fn new(quiet: bool) -> App {
        App {
            page: Page::Looking, backups: vec![], disks: vec![], drivers: vec![], added: vec![], loading: None, loaded: 0, backup: 0, disk: None, sure: false, verify: true, title: String::new(), steps: vec![], percent: 0.0,
            lines: vec![], details: false, end: None, started: Instant::now(), took: Duration::ZERO, asked_stop: false, control: Arc::default(), news: channel(), hits: vec![], focus: None,
            mouse: (-1.0, -1.0), down: None, scroll: 0, turn: 0.0, quiet,
        }
    }

    pub fn look(&mut self, first: bool) {
        self.page = Page::Looking;
        let tx = self.news.0.clone();
        std::thread::spawn(move || {
            if first {
                // (starts the devices and the network of the small system)
                let _ = wm_core::tools::quiet("wpeinit.exe", &[]);
            }
            let _ = tx.send(News::Found(find::backups(), disks::list(), find::drivers()));
        });
    }

    /// Something moves or may come: the window draws itself again and again.
    pub fn alive(&self) -> bool {
        matches!(self.page, Page::Looking | Page::Working) || self.loading.is_some()
    }

    /// Takes in what the threads have to say.
    pub fn hear(&mut self) -> bool {
        self.turn = (self.started.elapsed().as_secs_f32() / 1.1).fract();
        let mut any = self.alive();
        while let Ok(n) = self.news.1.try_recv() {
            any = true;
            match n {
                News::Found(b, d, f) => {
                    (self.backups, self.disks, self.drivers) = (b, d, f);
                    (self.backup, self.disk, self.scroll, self.focus) = (0, None, 0, None);
                    self.page = match self.backups.len() {
                        0 => Page::Nothing,
                        1 => Page::Disks,
                        _ => Page::Backups,
                    };
                }
                News::Drivers(path, n) => {
                    self.loaded = n;
                    self.loading = None;
                    self.added.push(path);
                    self.disks = disks::list();
                    self.disk = None;
                }
                News::Job(e) => self.job(e),
            }
        }
        any
    }

    fn job(&mut self, e: Event) {
        match e {
            Event::Plan { title, steps } => {
                self.title = title;
                self.steps = steps.into_iter().map(|s| (s, StepState::Waiting, String::new())).collect();
            }
            Event::Step { index, state, note } => {
                if let Some(s) = self.steps.get_mut(index) {
                    (s.1, s.2) = (state, note);
                }
            }
            Event::Percent { value } => self.percent = value,
            Event::Line { text } => {
                self.lines.push(text);
                if self.lines.len() > 400 {
                    self.lines.drain(..100);
                }
            }
            Event::Ready { .. } => {}
            Event::End { how, text, .. } => {
                self.end = Some((how, text));
                self.took = self.started.elapsed();
                self.page = Page::Ended;
                self.focus = None;
            }
        }
    }

    fn why_not(&self, d: &Disk) -> Option<String> {
        let b = self.backups.get(self.backup)?;
        if let Some(no) = disks::refusal(d, std::slice::from_ref(&b.home), "disk_image") {
            Some(if no.is("disk_ours") {
                t("Bu sistem bu diskten çalışıyor", "This system runs from this disk").into()
            } else if no.is("disk_image") {
                t("Yedek bu diskin içinde", "The backup is on this disk").into()
            } else {
                no.say()
            })
        } else if d.size < deploy::needs(&b.point) {
            Some(tf!("Küçük: en az {} gerekiyor", "Too small: {} needed", bytes(deploy::needs(&b.point))))
        } else {
            None
        }
    }

    fn can(&self, a: Act) -> bool {
        match a {
            Act::Next => match self.page {
                Page::Backups => self.backup < self.backups.len(),
                Page::Disks => self.disk.is_some() && self.loading.is_none(),
                _ => false,
            },
            Act::Disk(i) => self.disks.get(i).is_some_and(|d| self.why_not(d).is_none()),
            Act::Driver(i) => self.loading.is_none() && self.drivers.get(i).is_some_and(|d| !self.added.contains(&d.path)),
            Act::Start => self.sure,
            Act::Stop => !self.asked_stop,
            Act::Back => match self.page {
                Page::Disks => self.backups.len() > 1,
                Page::Sure => true,
                Page::Ended => self.end.as_ref().is_some_and(|e| !matches!(e.0, Ended::Done | Ended::Warned)),
                _ => false,
            },
            _ => true,
        }
    }

    pub fn act(&mut self, a: Act) -> Do {
        if !self.can(a) || !self.hits.iter().any(|h| h.act == a) {
            return Do::Nothing;
        }
        match a {
            Act::Backup(i) => self.backup = i,
            Act::Disk(i) => self.disk = Some(i),
            Act::Driver(i) => self.load(i),
            Act::Next => {
                self.page = if self.page == Page::Backups { Page::Disks } else { Page::Sure };
                (self.sure, self.scroll, self.focus) = (false, 0, None);
            }
            Act::Back => {
                self.page = match self.page {
                    Page::Sure => Page::Disks,
                    Page::Ended => {
                        self.disks = if self.quiet { std::mem::take(&mut self.disks) } else { disks::list() };
                        self.disk = None;
                        Page::Disks
                    }
                    _ => Page::Backups,
                };
                (self.sure, self.scroll, self.focus) = (false, 0, None);
            }
            Act::Rescan => {
                if !self.quiet {
                    self.look(false);
                }
            }
            Act::Tick => self.sure = !self.sure,
            Act::Verify => self.verify = !self.verify,
            Act::Start => self.start(),
            Act::Stop => {
                self.asked_stop = true;
                self.control.stop();
            }
            Act::Details => self.details = !self.details,
            Act::Restart => return Do::Restart,
            Act::Off => return Do::Off,
        }
        Do::Nothing
    }

    fn load(&mut self, i: usize) {
        let d = self.drivers[i].clone();
        self.loading = Some(d.path.clone());
        let tx = self.news.0.clone();
        std::thread::spawn(move || {
            let n = d.disks.iter().filter(|f| wm_core::tools::quiet("drvload.exe", &[&f.display().to_string()]).is_ok()).count();
            // (a new controller shows its disks a moment later)
            std::thread::sleep(Duration::from_secs(if n > 0 { 3 } else { 0 }));
            let _ = tx.send(News::Drivers(d.path, n));
        });
    }

    fn start(&mut self) {
        let (Some(b), Some(d)) = (self.backups.get(self.backup), self.disk.and_then(|i| self.disks.get(i))) else { return };
        let ask = deploy::Ask { image: b.file.clone(), index: b.point.index, disk: Chosen { number: d.number, mark: d.mark.clone() }, computer: None, drivers: self.added.clone(), check: self.verify && !d.blank };
        (self.page, self.focus, self.percent, self.end, self.asked_stop) = (Page::Working, None, 0.0, None, false);
        self.steps.clear();
        self.lines.clear();
        self.started = Instant::now();
        self.control = Arc::default();
        if self.quiet {
            return;
        }
        let (tx, control) = (std::sync::Mutex::new(self.news.0.clone()), self.control.clone());
        std::thread::spawn(move || {
            Request::Deploy(ask).run(control, Arc::new(move |e| drop(tx.lock().map(|t| t.send(News::Job(e))))), b"");
        });
    }

    pub fn wheel(&mut self, up: bool) {
        self.scroll = if up { self.scroll.saturating_sub(1) } else { self.scroll + 1 };
    }

    /// What Enter does: it presses what has the focus; on the row that is chosen already it goes on. It never erases by
    /// itself.
    pub fn enter(&self) -> Option<Act> {
        match (self.page, self.focus) {
            (Page::Backups, Some(Act::Backup(i))) if i == self.backup => Some(Act::Next),
            (Page::Disks, Some(Act::Disk(i))) if self.disk == Some(i) => Some(Act::Next),
            (Page::Backups | Page::Disks, None) => Some(Act::Next),
            (Page::Nothing, None) => Some(Act::Rescan),
            (_, f) => f,
        }
    }

    /// The keyboard's way through what can be pressed.
    pub fn step(&mut self, back: bool) {
        // (as it is read: row by row, from the left)
        let mut hits: Vec<&Hit> = self.hits.iter().filter(|h| self.can(h.act)).collect();
        hits.sort_by(|a, b| (a.at.y, a.at.x).partial_cmp(&(b.at.y, b.at.x)).unwrap_or(std::cmp::Ordering::Equal));
        let all: Vec<Act> = hits.iter().map(|h| h.act).collect();
        if all.is_empty() {
            return;
        }
        let now = self.focus.and_then(|f| all.iter().position(|a| *a == f));
        let next = match (now, back) {
            (None, false) => 0,
            (None, true) => all.len() - 1,
            (Some(i), false) => (i + 1) % all.len(),
            (Some(i), true) => (i + all.len() - 1) % all.len(),
        };
        self.focus = Some(all[next]);
    }

    // ------------------------------------------------------------------------------------------------ drawing

    fn state(&self, r: Rect, a: Act) -> (bool, bool, bool) {
        let can = self.can(a);
        (can, can && r.has(self.mouse.0, self.mouse.1), can && self.focus == Some(a))
    }

    fn button(&mut self, c: &mut Canvas, right: f32, y: f32, s: &str, look: Look, a: Act) -> f32 {
        let w = (c.wide(s, 15.0, look != Look::Plain) + 44.0).max(96.0);
        let r = rect(right - w, y, w, 42.0);
        let (can, over, focus) = self.state(r, a);
        let (fill, text) = match look {
            Look::Main => (ACCENT, DARK),
            Look::Danger => (BAD_FILL, 0xFFFFFF),
            Look::Plain => (0x3A3A3A, TEXT),
        };
        c.fill_with(r, 12.0, fill, if can { 1.0 } else { 0.28 });
        if over {
            c.fill_with(r, 12.0, 0xFFFFFF, 0.10);
        }
        c.text(r, s, 15.0, look != Look::Plain, if can { text } else { FAINT }, At::Center);
        if focus {
            c.line(rect(r.x - 4.0, r.y - 4.0, r.w + 8.0, r.h + 8.0), 16.0, 2.0, ACCENT);
        }
        self.hits.push(Hit { at: r, act: a });
        r.x - 12.0
    }

    fn row(&mut self, c: &mut Canvas, r: Rect, on: bool, a: Act) -> bool {
        let (can, over, focus) = self.state(r, a);
        c.fill_with(r, 14.0, if on { ROW_ON } else { ROW }, if can { 1.0 } else { 0.5 });
        if over && !on {
            c.fill_with(r, 14.0, 0xFFFFFF, 0.05);
        }
        c.line(r, 14.0, if on { 1.6 } else { 1.0 }, if on { ACCENT } else { LINE });
        if focus {
            c.line(rect(r.x - 3.0, r.y - 3.0, r.w + 6.0, r.h + 6.0), 17.0, 2.0, ACCENT);
        }
        self.hits.push(Hit { at: r, act: a });
        can
    }

    fn radio(c: &mut Canvas, x: f32, y: f32, on: bool, can: bool) {
        let r = rect(x - 9.0, y - 9.0, 18.0, 18.0);
        c.line(r, 9.0, 1.6, if on { ACCENT } else if can { MUTED } else { FAINT });
        if on {
            c.fill(r.inset(4.5), 4.5, ACCENT);
        }
    }

    fn head(c: &mut Canvas, card: Rect, title: &str, under: &str) {
        c.text(rect(card.x + 36.0, card.y + 28.0, card.w - 72.0, 34.0), title, 24.0, true, TEXT, At::Left);
        c.lines(rect(card.x + 36.0, card.y + 64.0, card.w - 72.0, 44.0), under, 14.5, false, MUTED, At::Left);
    }

    fn mark(c: &mut Canvas, x: f32, y: f32, s: &str) {
        c.picture(rect(x, y - 2.0, 34.0, 34.0), ICON, 128);
        c.text(rect(x + 46.0, y - 2.0, 400.0, 34.0), s, 18.0, true, TEXT, At::Left);
    }

    pub fn draw(&mut self, c: &mut Canvas) {
        self.hits.clear();
        c.clear(BG);
        let (w, h) = (c.w as f32 / c.scale, c.h as f32 / c.scale);
        let card = rect((w - 780.0) / 2.0, (h - 560.0) / 2.0 + 14.0, 780.0, 560.0);
        Self::mark(c, card.x + 4.0, card.y - 48.0, "WinMint");
        c.text(rect(card.x, card.y - 48.0, card.w - 6.0, 30.0), &tf!("Sürüm {}", "Version {}", env!("CARGO_PKG_VERSION")), 12.5, false, FAINT, At::Right);
        for (i, a) in [(3.0, 0.10), (2.0, 0.10), (1.0, 0.12)] {
            c.fill_with(rect(card.x - i, card.y + 4.0 - i, card.w + 2.0 * i, card.h + 2.0 * i), 24.0 + i, 0, a);
        }
        c.fill(card, 24.0, CARD);
        c.line(card, 24.0, 1.0, LINE);
        let foot = card.y + card.h - 70.0;
        match self.page {
            Page::Looking => self.looking(c, card),
            Page::Nothing => self.nothing(c, card, foot),
            Page::Backups => self.backups_page(c, card, foot),
            Page::Disks => self.disks_page(c, card, foot),
            Page::Sure => self.sure_page(c, card, foot),
            Page::Working => self.working(c, card, foot),
            Page::Ended => self.ended(c, card, foot),
        }
    }

    fn looking(&mut self, c: &mut Canvas, k: Rect) {
        let (x, y) = (k.x + k.w / 2.0, k.y + k.h / 2.0 - 24.0);
        c.arc(x, y, 24.0, 4.0, 0.0, 1.0, LINE);
        c.arc(x, y, 24.0, 4.0, self.turn, 0.28, ACCENT);
        c.text(rect(k.x, y + 44.0, k.w, 28.0), t("Yedekler ve diskler aranıyor", "Looking for backups and disks"), 17.0, false, TEXT, At::Center);
    }

    fn nothing(&mut self, c: &mut Canvas, k: Rect, foot: f32) {
        Self::head(c, k, t("Yedek bulunamadı", "No backup found"), t("Yedeğin olduğu diski ya da USB belleği takıp yeniden arayın. Yedek dosyası (.wim) diskin en üstünde ya da oradaki bir klasörde olmalı.", "Connect the disk or USB drive with the backup and look again. The backup file (.wim) has to be at the top of the disk, or in a folder there."));
        let x = self.button(c, k.x + k.w - 36.0, foot, t("Yeniden ara", "Look again"), Look::Main, Act::Rescan);
        self.button(c, x, foot, t("Bilgisayarı kapat", "Turn off"), Look::Plain, Act::Off);
    }

    /// The rows of a list that fit, from the scrolled one on.
    fn shown(&mut self, all: usize, fit: usize) -> std::ops::Range<usize> {
        self.scroll = self.scroll.min(all.saturating_sub(fit));
        self.scroll..(self.scroll + fit).min(all)
    }

    fn bar(&self, c: &mut Canvas, x: f32, y: f32, h: f32, all: usize, fit: usize) {
        if all > fit {
            let one = h / all as f32;
            c.fill(rect(x, y + one * self.scroll as f32, 5.0, one * fit as f32), 2.5, LINE);
        }
    }

    fn backups_page(&mut self, c: &mut Canvas, k: Rect, foot: f32) {
        let own = self.backups.first().is_some_and(|b| b.on_disc) && self.backups.iter().any(|b| !b.on_disc);
        let order = if own { t("Önce bu diskteki, altında bulunan ötekiler; yeniden eskiye.", "The one on this disc comes first, then the others found; newest first.") } else { t("En yenisi en üstte.", "The newest is at the top.") };
        Self::head(c, k, t("Hangi yedek kurulsun?", "Which backup?"), order);
        let (x, y, w) = (k.x + 36.0, k.y + 104.0, k.w - 72.0);
        for (n, i) in self.shown(self.backups.len(), 4).enumerate() {
            let r = rect(x, y + n as f32 * 90.0, w, 80.0);
            self.row(c, r, self.backup == i, Act::Backup(i));
            Self::radio(c, r.x + 28.0, r.y + 40.0, self.backup == i, true);
            let b = self.backups[i].clone();
            c.text(rect(r.x + 54.0, r.y + 12.0, r.w - 230.0, 26.0), &b.point.name, 17.0, true, TEXT, At::Left);
            c.text(rect(r.x + r.w - 190.0, r.y + 12.0, 170.0, 26.0), &date(&b.point.date), 13.5, false, MUTED, At::Right);
            c.text(rect(r.x + 54.0, r.y + 42.0, r.w - 74.0, 24.0), &format!("{} · {} · {} · {}", if b.on_disc { t("Bu diskten", "From this disc").into() } else { b.file.display().to_string() }, b.point.windows, b.point.computer, bytes(b.point.bytes)), 13.5, false, MUTED, At::Left);
        }
        self.bar(c, x + w + 10.0, y, 350.0, self.backups.len(), 4);
        let left = self.button(c, k.x + k.w - 36.0, foot, t("Devam", "Next"), Look::Main, Act::Next);
        self.button(c, left, foot, t("Yeniden ara", "Look again"), Look::Plain, Act::Rescan);
    }

    fn disks_page(&mut self, c: &mut Canvas, k: Rect, foot: f32) {
        Self::head(c, k, t("Hangi diske kurulsun?", "Onto which disk?"), t("Seçtiğiniz diskin içindeki her şey silinir. Emin değilseniz önce diskin adına ve boyutuna bakın.", "Everything on the disk you choose is erased. If you are not sure, look at its name and size first."));
        let (x, y, w) = (k.x + 36.0, k.y + 116.0, k.w - 72.0);
        let extra: Vec<usize> = (0..self.drivers.len()).filter(|&i| !self.drivers[i].disks.is_empty()).take(1).collect();
        let fit = if extra.is_empty() { 4 } else { 3 };
        for (n, i) in self.shown(self.disks.len(), fit).enumerate() {
            let r = rect(x, y + n as f32 * 88.0, w, 78.0);
            let on = self.disk == Some(i);
            let can = self.row(c, r, on, Act::Disk(i));
            let d = self.disks[i].clone();
            Self::radio(c, r.x + 28.0, r.y + 39.0, on, can);
            c.text(rect(r.x + 54.0, r.y + 11.0, r.w - 230.0, 26.0), &d.model, 17.0, true, if can { TEXT } else { MUTED }, At::Left);
            c.text(rect(r.x + r.w - 170.0, r.y + 11.0, 150.0, 26.0), &[d.bus, &bytes(d.size)].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(" · "), 14.5, false, if can { TEXT } else { MUTED }, At::Right);
            let (s, color) = match self.why_not(&d) { Some(w) => (w, WARN), None => (content(&d), MUTED) };
            c.text(rect(r.x + 54.0, r.y + 41.0, r.w - 74.0, 24.0), &s, 13.5, false, color, At::Left);
        }
        self.bar(c, x + w + 10.0, y, fit as f32 * 88.0 - 10.0, self.disks.len(), fit);
        if self.disks.is_empty() {
            c.lines(rect(x, y + 20.0, w, 60.0), t("Disk görünmüyor. Bilgisayarın disk sürücüsü eksik olabilir: sürücü klasörünü bir USB belleğe koyup yeniden arayın.", "No disk can be seen. Its driver may be missing: put the driver folder on a USB drive and look again."), 14.5, false, WARN, At::Left);
        }
        for i in extra {
            let d = self.drivers[i].clone();
            let r = rect(x, y + 3.0 * 88.0 + 2.0, w, 52.0);
            let busy = self.loading.is_some();
            let done = self.added.contains(&d.path);
            self.row(c, r, false, Act::Driver(i));
            let s = if busy {
                t("Sürücüler yükleniyor…", "Loading the drivers…").to_string()
            } else if done {
                tf!("{} sürücüleri eklendi, {} tanesi hemen yüklendi", "Drivers of {} added, {} loaded at once", d.path.display(), self.loaded)
            } else {
                tf!("Disk görünmüyorsa {} klasöründeki sürücüleri yükle ({})", "Disk missing? Load the drivers in {} ({})", d.path.display(), d.count)
            };
            c.text(rect(r.x + 20.0, r.y, r.w - 40.0, r.h), &s, 14.0, false, if done { MINT } else { ACCENT }, At::Left);
        }
        let left = self.button(c, k.x + k.w - 36.0, foot, t("Devam", "Next"), Look::Main, Act::Next);
        let left = self.button(c, left, foot, t("Yeniden ara", "Look again"), Look::Plain, Act::Rescan);
        if self.backups.len() > 1 {
            self.button(c, left, foot, t("Geri", "Back"), Look::Plain, Act::Back);
        }
    }

    fn tick(&mut self, c: &mut Canvas, r: Rect, on: bool, text: &str, act: Act) {
        self.row(c, r, on, act);
        let b = rect(r.x + 18.0, r.y + (r.h - 20.0) / 2.0, 20.0, 20.0);
        if on {
            c.fill(b, 6.0, ACCENT);
            c.stroke((b.x + 5.0, b.y + 10.5), (b.x + 8.8, b.y + 14.2), 2.2, DARK);
            c.stroke((b.x + 8.8, b.y + 14.2), (b.x + 15.0, b.y + 6.4), 2.2, DARK);
        } else {
            c.line(b, 6.0, 1.6, MUTED);
        }
        c.text(rect(r.x + 52.0, r.y, r.w - 70.0, r.h), text, 15.0, false, TEXT, At::Left);
    }

    fn sure_page(&mut self, c: &mut Canvas, k: Rect, foot: f32) {
        Self::head(c, k, t("Son bir kontrol", "One last look"), t("Bu adımdan sonra diskteki eski dosyalar geri getirilemez.", "After this step the old files on the disk cannot be brought back."));
        let (Some(b), Some(d)) = (self.backups.get(self.backup).cloned(), self.disk.and_then(|i| self.disks.get(i)).cloned()) else { return };
        let (x, w) = (k.x + 36.0, k.w - 72.0);
        for (y, label, name, under, color) in [
            (k.y + 112.0, t("Kurulacak yedek", "The backup"), b.point.name.clone(), format!("{} · {}", b.point.windows, date(&b.point.date)), ACCENT),
            (k.y + 220.0, t("Silinecek disk", "The disk that is erased"), tf!("{} ({})", "{} ({})", d.model, bytes(d.size)), content(&d), BAD),
        ] {
            let r = rect(x, y, w, 96.0);
            c.fill(r, 14.0, ROW);
            c.fill(rect(r.x, r.y + 18.0, 4.0, r.h - 36.0), 2.0, color);
            c.text(rect(r.x + 24.0, r.y + 10.0, r.w - 48.0, 22.0), label, 13.0, false, color, At::Left);
            c.text(rect(r.x + 24.0, r.y + 32.0, r.w - 48.0, 28.0), &name, 18.0, true, TEXT, At::Left);
            c.text(rect(r.x + 24.0, r.y + 62.0, r.w - 48.0, 22.0), &under, 13.5, false, MUTED, At::Left);
        }
        self.tick(c, rect(x, k.y + 334.0, w, 50.0), self.sure, t("Bu diskteki her şeyin silineceğini anladım", "I understand that everything on this disk is erased"), Act::Tick);
        // (an empty disk has nothing to lose: the backup shows while it is unpacked whether it is whole)
        if !d.blank {
            self.tick(c, rect(x, k.y + 394.0, w, 50.0), self.verify, t("Silmeden önce yedeği baştan sona denetle (daha uzun sürer)", "Check the whole backup before erasing (takes longer)"), Act::Verify);
        }
        let left = self.button(c, k.x + k.w - 36.0, foot, t("Sil ve kur", "Erase and install"), Look::Danger, Act::Start);
        self.button(c, left, foot, t("Geri", "Back"), Look::Plain, Act::Back);
    }

    fn steps_list(&self, c: &mut Canvas, x: f32, y: f32, w: f32) {
        for (i, (name, state, note)) in self.steps.iter().enumerate() {
            let y = y + i as f32 * 40.0;
            let (cx, cy) = (x + 10.0, y + 16.0);
            let color = match state { StepState::Done => MINT, StepState::Warned => WARN, StepState::Failed => BAD, StepState::Running => ACCENT, StepState::Waiting => FAINT };
            match state {
                StepState::Waiting => c.fill(rect(cx - 3.0, cy - 3.0, 6.0, 6.0), 3.0, FAINT),
                StepState::Running => {
                    c.arc(cx, cy, 8.0, 2.2, 0.0, 1.0, LINE);
                    c.arc(cx, cy, 8.0, 2.2, self.turn, 0.3, ACCENT);
                }
                StepState::Done => {
                    c.stroke((cx - 6.0, cy), (cx - 1.8, cy + 4.4), 2.4, MINT);
                    c.stroke((cx - 1.8, cy + 4.4), (cx + 6.4, cy - 5.0), 2.4, MINT);
                }
                StepState::Warned => {
                    c.stroke((cx, cy - 6.0), (cx, cy + 1.0), 2.4, WARN);
                    c.stroke((cx, cy + 6.0), (cx, cy + 6.2), 2.6, WARN);
                }
                StepState::Failed => {
                    c.stroke((cx - 5.0, cy - 5.0), (cx + 5.0, cy + 5.0), 2.4, BAD);
                    c.stroke((cx + 5.0, cy - 5.0), (cx - 5.0, cy + 5.0), 2.4, BAD);
                }
            }
            let wide = c.wide(name, 15.5, *state == StepState::Running);
            c.text(rect(x + 34.0, y, w - 34.0, 32.0), name, 15.5, *state == StepState::Running, if *state == StepState::Waiting { MUTED } else { TEXT }, At::Left);
            c.text(rect(x + 34.0 + wide + 14.0, y + 1.0, (w - 48.0 - wide).max(0.0), 32.0), note, 13.0, false, if matches!(state, StepState::Warned | StepState::Failed) { color } else { MUTED }, At::Left);
        }
    }

    fn log(&self, c: &mut Canvas, r: Rect) {
        c.fill(r, 14.0, PIT);
        let fit = ((r.h - 20.0) / 19.0) as usize;
        let from = self.lines.len().saturating_sub(fit);
        for (i, l) in self.lines[from..].iter().enumerate() {
            c.text(rect(r.x + 16.0, r.y + 10.0 + i as f32 * 19.0, r.w - 32.0, 19.0), l.trim_start(), 12.0, false, MUTED, At::Left);
        }
    }

    fn working(&mut self, c: &mut Canvas, k: Rect, foot: f32) {
        Self::head(c, k, if self.asked_stop { t("Durduruluyor", "Stopping") } else { t("Yedek kuruluyor", "Installing the backup") }, t("Bilgisayarı kapatmayın, diski ve USB belleği çıkarmayın.", "Do not turn the computer off, and leave the disc and the USB drive in."));
        let (x, w) = (k.x + 36.0, k.w - 72.0);
        let y = k.y + 112.0;
        c.fill(rect(x, y, w, 10.0), 5.0, PIT);
        c.fill(rect(x, y, (w * self.percent as f32 / 100.0).max(10.0), 10.0), 5.0, ACCENT);
        c.text(rect(x, y + 16.0, 300.0, 24.0), &tf!("%{:.0}", "{:.0}%", self.percent), 15.0, true, TEXT, At::Left);
        let took = self.started.elapsed();
        // (a guess is honest only once there is something to go by)
        let left = if self.percent > 6.0 && took.as_secs() > 30 { tf!("{} geçti, yaklaşık {} kaldı", "{} gone, about {} left", time(took), time(took.mul_f64((100.0 - self.percent) / self.percent))) } else { time(took) };
        c.text(rect(x, y + 16.0, w, 24.0), &left, 13.5, false, MUTED, At::Right);
        let area = rect(x, y + 58.0, w, foot - y - 76.0);
        if self.details { self.log(c, area) } else { self.steps_list(c, area.x, area.y, area.w) }
        let r = self.button(c, k.x + k.w - 36.0, foot, t("Durdur", "Stop"), Look::Plain, Act::Stop);
        self.button(c, r, foot, if self.details { t("Adımlar", "Steps") } else { t("Ayrıntılar", "Details") }, Look::Plain, Act::Details);
    }

    fn ended(&mut self, c: &mut Canvas, k: Rect, foot: f32) {
        let Some((how, text)) = self.end.clone() else { return };
        let good = matches!(how, Ended::Done | Ended::Warned);
        let (title, under) = match how {
            Ended::Done | Ended::Warned => (
                t("Yedek kuruldu", "The backup is installed"),
                tf!("{} sürdü. Kurulum diskini ya da USB belleği çıkarın, sonra yeniden başlatın. İlk açılış birkaç dakika sürebilir.", "It took {}. Take out the disc or the USB drive, then restart. The first start may take a few minutes.", time(self.took)),
            ),
            Ended::Stopped => (t("Durduruldu", "Stopped"), t("Disk silinmiş olabilir; kurulumu baştan başlatın.", "The disk may already be erased; start the installation again.").to_string()),
            Ended::Failed => (t("Kurulum tamamlanamadı", "The installation did not finish"), text),
        };
        Self::head(c, k, title, &under);
        let area = rect(k.x + 36.0, k.y + 124.0, k.w - 72.0, foot - k.y - 142.0);
        if self.details { self.log(c, area) } else { self.steps_list(c, area.x, area.y, area.w) }
        let mut r = self.button(c, k.x + k.w - 36.0, foot, t("Yeniden başlat", "Restart"), if good { Look::Main } else { Look::Plain }, Act::Restart);
        if !good {
            r = self.button(c, r, foot, t("Yeniden dene", "Try again"), Look::Main, Act::Back);
        }
        self.button(c, r, foot, if self.details { t("Adımlar", "Steps") } else { t("Ayrıntılar", "Details") }, Look::Plain, Act::Details);
    }

    /// Made-up things for pictures and tests.
    pub fn sample(page: Page) -> App {
        use wm_core::disks::{Kind, Part};
        use wm_core::machine::Drive;
        use wm_core::points::Point;
        let mut a = App::new(true);
        let point = |index, name: &str, date: &str, gb: u64| Backup {
            file: r"Z:\WinMint\yedek.wim".into(),
            point: Point { index, name: name.into(), date: date.into(), computer: "Lenovo Yoga Pro 7".into(), windows: "Windows 11 Pro 25H2 (26200.7462)".into(), bytes: gb << 30, recovery: 9, ours: true, ..Point::default() },
            on_disc: true,
            home: disks::Home::Elsewhere,
        };
        a.backups = vec![point(2, t("Tatilden önce", "Before the holidays"), "2026-12-30T11:05:00", 74), point(1, t("Temiz hâli", "Fresh"), "2026-11-02T20:41:00", 38)];
        let drive = |letter: &str, label: &str, used: u64, size: u64, windows| Some(Drive { letter: letter.into(), label: label.into(), format: "NTFS".into(), removable: false, free: (size - used) << 30, size: size << 30, windows });
        let part = |number, kind, drive| Part { number, kind, size: 1, drive, id: Default::default(), start: 0 };
        let disk = |number, model: &str, bus, gb: u64, parts: Vec<Part>| Disk { number, model: model.into(), bus, size: gb << 30, blank: parts.is_empty(), parts, ours: false, mark: model.into(), signature: None };
        a.disks = vec![
            disk(20, "Samsung SSD 990 PRO", "NVMe", 931, vec![part(1, Kind::Boot, None), part(3, Kind::Data, drive("C:", "Windows", 412, 930, true))]),
            disk(21, "Kingston A400", "SATA", 447, vec![]),
            disk(22, "SanDisk Ultra", "USB", 57, vec![part(1, Kind::Data, drive("E:", "KURULUM", 44, 57, false))]),
        ];
        a.drivers = vec![DriverFolder { path: r"E:\Suruculer".into(), count: 124, disks: vec!["x".into()] }];
        a.disk = Some(0);
        a.page = page;
        if matches!(page, Page::Working | Page::Ended) {
            let names = [t("Ön kontrol", "First checks"), t("Disk hazırlanıyor", "Preparing the disk"), t("Yedek diske açılıyor", "Unpacking the backup"), t("Bilgisayara uyarlanıyor", "Fitting it to this computer"), t("Kurtarma ortamı", "Recovery environment")];
            a.steps = names.iter().enumerate().map(|(i, n)| (n.to_string(), if page == Page::Ended || i < 2 { StepState::Done } else if i == 2 { StepState::Running } else { StepState::Waiting }, if i == 0 { "Samsung SSD 990 PRO · 931 GB".into() } else { String::new() })).collect();
            a.percent = 47.0;
            a.turn = 0.6;
            a.started = Instant::now() - Duration::from_secs(251);
            a.took = Duration::from_secs(541);
            a.end = Some((Ended::Done, String::new()));
        }
        a
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(a: &mut App, c: &mut Canvas, x: Act) -> bool {
        a.draw(c);
        let there = a.hits.iter().any(|h| h.act == x) && a.can(x);
        a.act(x);
        a.draw(c);
        there
    }

    #[test]
    fn nothing_is_erased_without_the_tick() {
        let mut c = Canvas::new(1280, 800, 1.0);
        let mut a = App::sample(Page::Backups);
        a.disk = None;
        assert!(press(&mut a, &mut c, Act::Next));
        assert_eq!(a.page, Page::Disks);
        assert!(!press(&mut a, &mut c, Act::Next), "no disk chosen");
        assert!(!press(&mut a, &mut c, Act::Disk(2)), "too small");
        assert!(press(&mut a, &mut c, Act::Disk(1)));
        assert!(press(&mut a, &mut c, Act::Next));
        assert_eq!(a.page, Page::Sure);
        assert!(!press(&mut a, &mut c, Act::Start));
        assert_eq!(a.page, Page::Sure);
        assert!(press(&mut a, &mut c, Act::Tick));
        // going back takes the tick away
        press(&mut a, &mut c, Act::Back);
        press(&mut a, &mut c, Act::Next);
        assert!(!a.sure);
        press(&mut a, &mut c, Act::Tick);
        assert!(press(&mut a, &mut c, Act::Start));
        assert_eq!(a.page, Page::Working);
        // what is not on the page cannot be pressed
        a.act(Act::Start);
        a.act(Act::Restart);
        assert_eq!(a.page, Page::Working);
    }

    #[test]
    fn every_page_fits_and_the_keyboard_reaches_everything() {
        for (w, h, s) in [(1024, 768, 1.0), (1920, 1080, 1.42), (3840, 2160, 2.84), (800, 600, 0.83)] {
            let mut c = Canvas::new(w, h, s);
            for p in [Page::Looking, Page::Nothing, Page::Backups, Page::Disks, Page::Sure, Page::Working, Page::Ended] {
                let mut a = App::sample(p);
                a.draw(&mut c);
                for h1 in &a.hits {
                    assert!(h1.at.x >= 0.0 && h1.at.y >= 0.0 && (h1.at.x + h1.at.w) * s <= w as f32 && (h1.at.y + h1.at.h) * s <= h as f32, "{p:?} {:?}", h1.act);
                }
                let can = a.hits.iter().filter(|h| a.can(h.act)).count();
                let mut seen = Vec::new();
                for _ in 0..can {
                    a.step(false);
                    if !seen.contains(&a.focus) {
                        seen.push(a.focus);
                    }
                }
                assert_eq!(seen.len(), can, "{p:?}");
            }
        }
    }

    #[test]
    fn times_and_dates() {
        assert_eq!(time(Duration::from_secs(65)), "1:05");
        assert_eq!(time(Duration::from_secs(3725)), "1:02:05");
        assert_eq!(date("2026-12-30T11:05:00"), "30 Aralık 2026, 11:05");
        assert_eq!(date("?"), "?");
    }
}
