//! How the disks are, by what each of them says of itself. Everything here only reads, and needs no administrator
//! rights: an NVMe drive's own health page, and for the older kind (SATA) Windows' "it will fail soon" with the drive's
//! table of numbers. A drive behind a USB cable usually says nothing and is not listed.
use std::sync::{Mutex, PoisonError};

use serde::Serialize;

use crate::disks::{self, Device, Disk, There};

const QUERY: u32 = 0x002D_1400; // IOCTL_STORAGE_QUERY_PROPERTY
const PREDICT: u32 = 0x002D_1100; // IOCTL_STORAGE_PREDICT_FAILURE
const TEMPERATURE: u32 = 52; // StorageDeviceTemperatureProperty
const PROTOCOL: u32 = 50; // StorageDeviceProtocolSpecificProperty
const HEAD: usize = 8 + 40;
const PAGE: usize = 512;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum State {
    Good,
    /// Something to keep an eye on.
    Warn,
    /// It may fail: what is on it belongs in a backup now.
    Bad,
    /// It says how warm it is or how long it has run, and nothing about how well it is.
    Unknown,
}

/// What there is to say about a disk, the worst first. `n`: how many, or how much.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Note {
    /// "failing", "readOnly", "unreliable", "spare", "worn", "aging", "errors", "sectors", "hot"
    pub key: &'static str,
    pub n: u64,
    pub state: State,
}

#[derive(Debug, Clone, Default, PartialEq)]
struct Told {
    temp: Option<i16>,
    /// From here on the drive itself calls it too warm.
    warm: Option<i16>,
    /// Of its life, in per cent; can go over 100.
    used: Option<u8>,
    hours: Option<u64>,
    written: Option<f64>,
    notes: Vec<Note>,
    /// It said whether it is well.
    judged: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Health {
    pub number: u32,
    pub model: String,
    pub bus: &'static str,
    pub size: u64,
    #[serde(skip)]
    who: String,
    /// It said whether it is well.
    #[serde(skip)]
    judged: bool,
    /// Its drives: "C:", "D:"
    pub letters: Vec<String>,
    pub state: State,
    pub notes: Vec<Note>,
    /// Standing still to save power; it was not woken up for this.
    pub asleep: bool,
    pub temp: Option<i16>,
    pub used: Option<u8>,
    pub hours: Option<u64>,
    /// Bytes.
    pub written: Option<f64>,
}

fn number(b: &[u8]) -> u128 {
    b.iter().rev().fold(0, |n, x| n << 8 | *x as u128)
}

/// STORAGE_TEMPERATURE_DATA_DESCRIPTOR: (now, where the drive starts to warn). The first sensor is the drive's own sum
/// of them all.
fn temperature(b: &[u8]) -> Option<(i16, Option<i16>)> {
    let short = |at: usize| b.get(at..at + 2).map(|x| i16::from_le_bytes([x[0], x[1]]));
    let n = short(12)?.max(0) as usize;
    let now = (0..n).map_while(|i| short(24 + 16 * i + 2)).find(|t| *t != 0 && (-40..=150).contains(t))?;
    Some((now, short(10).filter(|w| (40..150).contains(w))))
}

/// The health page of an NVMe drive (log page 2).
fn nvme(b: &[u8]) -> Option<Told> {
    if b.len() < PAGE || b.iter().all(|x| *x == 0) || b.iter().all(|x| *x == 0xFF) {
        return None;
    }
    let count = |at: usize| number(&b[at..at + 16]).min(u64::MAX as u128) as u64;
    let (alarm, spare, least, used) = (b[0], b[3], b[4], b[5]);
    let kelvin = number(&b[1..3]) as i32;
    let mut notes = Vec::new();
    let mut note = |on: bool, key, n: u64, state| {
        if on {
            notes.push(Note { key, n, state });
        }
    };
    note(alarm & 8 != 0, "readOnly", 0, State::Bad);
    note(alarm & 4 != 0, "unreliable", 0, State::Bad);
    note(alarm & 1 != 0 || least > 0 && spare < least, "spare", spare as u64, State::Bad);
    // (the life its maker planned for is over: no sign that it fails, says the standard itself)
    note(used >= 100, "worn", used as u64, State::Warn);
    note((80..100).contains(&used), "aging", used as u64, State::Warn);
    note(count(160) > 0, "errors", count(160), State::Warn);
    Some(Told {
        temp: (233..423).contains(&kelvin).then_some((kelvin - 273) as i16),
        warm: None,
        used: Some(used),
        hours: Some(count(128)),
        written: Some(number(&b[48..64]) as f64 * 512_000.0),
        notes,
        judged: true,
    })
}

/// STORAGE_PREDICT_FAILURE: whether it expects to fail, and the drive's own table (SMART), where that is whole.
fn smart(b: &[u8], spins: Option<bool>) -> Option<Told> {
    let soon = number(b.get(..4)?) != 0;
    let mut t = Told { judged: true, ..Default::default() };
    if soon {
        t.notes.push(Note { key: "failing", n: 0, state: State::Bad });
    }
    let Some(table) = b.get(4..4 + PAGE).filter(|t| t.iter().fold(0u8, |s, x| s.wrapping_add(*x)) == 0 && t[2] != 0) else { return Some(t) };
    let raw = |id: u8| table[2..362].as_chunks::<12>().0.iter().find(|r| r[0] == id).map(|r| &r[5..11]);
    // (makers put other things into the upper bytes)
    let low = |id: u8, n: usize| raw(id).map(|r| number(&r[..n]) as u64);
    t.hours = low(9, 4).filter(|h| (1..1_000_000).contains(h));
    t.temp = low(194, 1).or_else(|| low(190, 1)).filter(|c| (1..100).contains(c)).map(|c| c as i16);
    // Bad places on a turning disk, or on one that does not say that it is none (old ones); what a solid one writes there
    // means something else with every maker.
    if spins != Some(false) {
        let bad = low(5, 2).unwrap_or(0) + low(197, 2).unwrap_or(0).max(low(198, 2).unwrap_or(0));
        if bad > 0 {
            t.notes.push(Note { key: "sectors", n: bad, state: State::Warn });
        }
    }
    Some(t)
}

fn worst(notes: &[Note], judged: bool) -> State {
    if notes.iter().any(|n| n.state == State::Bad) {
        State::Bad
    } else if !notes.is_empty() {
        State::Warn
    } else if judged {
        State::Good
    } else {
        State::Unknown
    }
}

fn sum_up(d: &Disk, at: There, mut t: Told, warmth: Option<(i16, Option<i16>)>) -> Health {
    if let Some((now, warm)) = warmth {
        (t.temp, t.warm) = (Some(now), warm);
    }
    if let (Some(now), Some(warm)) = (t.temp, t.warm)
        && now >= warm
    {
        t.notes.push(Note { key: "hot", n: now.max(0) as u64, state: State::Warn });
    }
    let state = worst(&t.notes, t.judged);
    Health { number: d.number, model: d.model.clone(), bus: d.bus, size: d.size, letters: at.letters, who: at.who, judged: t.judged, state, notes: t.notes, asleep: false, temp: t.temp, used: t.used, hours: t.hours, written: t.written }
}

fn ask_warmth(d: &Device) -> Option<(i16, Option<i16>)> {
    temperature(&d.raw(QUERY, &[TEMPERATURE.to_le_bytes(), [0; 4], [0; 4]].concat(), 1024)?)
}

fn ask_nvme(d: &Device) -> Option<Told> {
    // (NVMe, a log page, page 2, -, where its data starts behind this head, how long it is)
    let mut q: Vec<u8> = [PROTOCOL, 0, 3, 2, 2, 0, 40, PAGE as u32].iter().flat_map(|v| v.to_le_bytes()).collect();
    q.resize(HEAD + PAGE, 0);
    nvme(d.raw(QUERY, &q, HEAD + PAGE)?.get(HEAD..)?)
}

fn one(d: &Disk, at: There) -> Option<Health> {
    // A cable in between: most say nothing, and some stop answering at all when they are asked this.
    if matches!(d.bus, "USB" | "SD") {
        return None;
    }
    let h = Device::open(&format!(r"\\.\PhysicalDrive{}", d.number))?;
    let spins = disks::turns(&h);
    let told = ask_nvme(&h).or_else(|| smart(&h.raw(PREDICT, &[], 4 + PAGE)?, spins));
    let warmth = ask_warmth(&h);
    (told.is_some() || warmth.is_some()).then(|| sum_up(d, at, told.unwrap_or_default(), warmth))
}

/// What was said last: a disk that has gone to sleep since is still the disk it was.
static LAST: Mutex<Vec<Health>> = Mutex::new(Vec::new());

fn with_sleepers(mut now: Vec<Health>, asleep: &[There], last: &[Health]) -> Vec<Health> {
    now.extend(asleep.iter().filter_map(|t| {
        // (the same disk: its number can be another one's by now, and its letters may have changed)
        let h = last.iter().find(|h| h.who == t.who && t.who != "|")?;
        // (how warm it was is over)
        let notes: Vec<Note> = h.notes.iter().filter(|n| n.key != "hot").cloned().collect();
        Some(Health { number: t.number, letters: t.letters.clone(), asleep: true, temp: None, state: worst(&notes, h.judged), notes, ..h.clone() })
    }));
    now
}

/// The disks that say something, Windows' own first. One that sleeps is not woken up for this.
pub fn all() -> Vec<Health> {
    let (mut up, asleep) = disks::awake();
    up.sort_by_key(|d| (!d.0.ours, d.0.number));
    let now = up.into_iter().filter_map(|(d, at)| one(&d, at)).collect();
    let mut last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
    let all = with_sleepers(now, &asleep, &last);
    last.clone_from(&all);
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(change: impl Fn(&mut [u8])) -> Told {
        let mut b = vec![0u8; PAGE];
        b[1..3].copy_from_slice(&323u16.to_le_bytes());
        (b[3], b[4], b[5]) = (100, 10, 4);
        b[48..56].copy_from_slice(&157_617_188u64.to_le_bytes());
        b[128..136].copy_from_slice(&8742u64.to_le_bytes());
        change(&mut b);
        nvme(&b).unwrap()
    }
    fn keys(t: &Told) -> Vec<(&str, State)> {
        t.notes.iter().map(|n| (n.key, n.state)).collect()
    }

    #[test]
    fn an_nvme_drive_says_how_it_is() {
        let t = page(|_| {});
        assert_eq!((t.temp, t.used, t.hours, t.judged), (Some(50), Some(4), Some(8742), true));
        assert!(t.notes.is_empty() && (80.6e12..80.8e12).contains(&t.written.unwrap()));
        assert_eq!(keys(&page(|b| b[5] = 85)), [("aging", State::Warn)]);
        assert_eq!(keys(&page(|b| b[5] = 120)), [("worn", State::Warn)]);
        assert_eq!(keys(&page(|b| b[3] = 5)), [("spare", State::Bad)]);
        assert_eq!(keys(&page(|b| b[0] = 8)), [("readOnly", State::Bad)]);
        assert_eq!(keys(&page(|b| b[160] = 3)), [("errors", State::Warn)]);
        // too warm is no reason to fear for what is on it
        assert!(page(|b| b[0] = 2).notes.is_empty());
        assert!(nvme(&[0; PAGE]).is_none() && nvme(&[0xFF; PAGE]).is_none() && nvme(&[1; 40]).is_none());
    }

    fn table(soon: u32, rows: &[(u8, [u8; 6])], whole: bool) -> Vec<u8> {
        let mut t = vec![0u8; PAGE];
        t[0] = 16;
        for (i, (id, raw)) in rows.iter().enumerate() {
            t[2 + i * 12] = *id;
            t[2 + i * 12 + 5..2 + i * 12 + 11].copy_from_slice(raw);
        }
        t[PAGE - 1] = t.iter().fold(0u8, |s, x| s.wrapping_add(*x)).wrapping_neg().wrapping_add(!whole as u8);
        [&soon.to_le_bytes()[..], &t].concat()
    }

    #[test]
    fn an_older_disk_says_it_in_its_table() {
        let rows = [(9u8, [0x10, 0x27, 0, 0, 7, 0]), (194, [41, 0, 20, 0, 55, 0]), (5, [8, 0, 0, 0, 0, 0]), (197, [2, 0, 0, 0, 0, 0]), (198, [2, 0, 0, 0, 0, 0])];
        let t = smart(&table(0, &rows, true), Some(true)).unwrap();
        assert_eq!((t.hours, t.temp, t.judged), (Some(10_000), Some(41), true));
        assert_eq!(t.notes, [Note { key: "sectors", n: 10, state: State::Warn }]);
        // a solid one means something else with these numbers; one that does not say what it is may be old and turning
        assert!(smart(&table(0, &rows, true), Some(false)).unwrap().notes.is_empty());
        assert_eq!(keys(&smart(&table(0, &rows, true), None).unwrap()), [("sectors", State::Warn)]);
        assert_eq!(keys(&smart(&table(1, &[], true), None).unwrap()), [("failing", State::Bad)]);
        // a table that is not whole is not believed; what Windows says of it is
        let t = smart(&table(0, &rows, false), None).unwrap();
        assert!(t.hours.is_none() && t.notes.is_empty() && t.judged);
        assert!(smart(&[0; 2], None).is_none());
    }

    #[test]
    fn a_warm_disk_is_warned_of_and_no_answer_is_no_praise() {
        let d = Disk { number: 0, model: "m".into(), bus: "NVMe", size: 1, parts: vec![], blank: false, ours: true, mark: String::new(), signature: None };
        let state = |t: Told, w| sum_up(&d, There { number: 0, who: String::new(), letters: vec![] }, t, w).state;
        assert_eq!(state(page(|_| {}), Some((50, Some(82)))), State::Good);
        assert_eq!(state(page(|_| {}), Some((84, Some(82)))), State::Warn);
        assert_eq!(state(page(|b| b[0] = 4), Some((84, Some(82)))), State::Bad);
        assert_eq!(state(Told::default(), Some((40, None))), State::Unknown);
        let mut b = vec![0u8; 56];
        b[10..12].copy_from_slice(&82i16.to_le_bytes());
        b[12] = 2;
        b[26..28].copy_from_slice(&50i16.to_le_bytes());
        assert_eq!(temperature(&b), Some((50, Some(82))));
        assert!(temperature(&b[..20]).is_none() && temperature(&[]).is_none());
    }

    #[test]
    fn a_disk_that_fell_asleep_is_still_the_disk_it_was() {
        let d = Disk { number: 3, model: "m".into(), bus: "SATA", size: 1, parts: vec![], blank: false, ours: false, mark: String::new(), signature: None };
        let at = |number, who: &str, letter: &str| There { number, who: who.into(), letters: vec![letter.into()] };
        let bad = sum_up(&d, at(3, "m|1", "D:"), smart(&table(1, &[], true), Some(true)).unwrap(), Some((70, Some(60))));
        let l = with_sleepers(vec![], &[at(4, "m|1", "E:")], std::slice::from_ref(&bad));
        assert_eq!((l[0].state, l[0].asleep, l[0].temp, l[0].notes.len()), (State::Bad, true, None, 1), "{l:?}");
        assert_eq!((l[0].number, l[0].letters[0].as_str()), (4, "E:"), "where it is now");
        // another disk has its number now; pulled out; asleep from the start: nothing is said
        assert!(with_sleepers(vec![], &[at(3, "m|2", "D:")], std::slice::from_ref(&bad)).is_empty());
        assert!(with_sleepers(vec![], &[], std::slice::from_ref(&bad)).is_empty() && with_sleepers(vec![], &[at(3, "m|1", "D:")], &[]).is_empty());
        // it said only how warm it is: asleep that is no "well"
        let warm = sum_up(&d, at(3, "m|1", "D:"), Told::default(), Some((70, Some(60))));
        assert_eq!((warm.state, with_sleepers(vec![], &[at(3, "m|1", "D:")], &[warm.clone()])[0].state), (State::Warn, State::Unknown));
    }

    #[test]
    fn this_computer_answers_quickly_and_without_rights() {
        let t = std::time::Instant::now();
        let l = all();
        println!("{l:#?} {:?}", t.elapsed());
        assert!(l.iter().all(|h| h.temp.is_none_or(|c| (-40..150).contains(&c)) && h.size > 0));
    }
}
