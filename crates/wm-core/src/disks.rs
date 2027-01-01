//! The physical disks: what is about to be erased has to be shown exactly, and has to be the same disk when it happens.
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Storage::FileSystem::{
    BusTypeAta, BusTypeNvme, BusTypeSata, BusTypeSd, BusTypeMmc, BusTypeUsb, CreateFileW, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
    GetFinalPathNameByHandleW, OPEN_EXISTING, VOLUME_NAME_NT,
};
use windows::Win32::Storage::Vhd::{GET_STORAGE_DEPENDENCY_FLAG_HOST_VOLUMES, GetStorageDependencyInformation, STORAGE_DEPENDENCY_INFO, STORAGE_DEPENDENCY_INFO_TYPE_2, STORAGE_DEPENDENCY_INFO_VERSION_2};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Ioctl::{
    DISK_GEOMETRY_EX, DRIVE_LAYOUT_INFORMATION_EX, IOCTL_DISK_GET_DRIVE_GEOMETRY_EX, IOCTL_DISK_GET_DRIVE_LAYOUT_EX, IOCTL_STORAGE_GET_DEVICE_NUMBER,
    IOCTL_STORAGE_QUERY_PROPERTY, PARTITION_INFORMATION_EX, STORAGE_DEVICE_DESCRIPTOR, STORAGE_DEVICE_NUMBER, STORAGE_PROPERTY_QUERY, StorageDeviceSeekPenaltyProperty, VOLUME_DISK_EXTENTS,
};
use windows::core::{GUID, HSTRING};

use crate::fail::{Fail, Res};
use crate::machine::{self, Drive};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    /// The boot (EFI) partition.
    Boot,
    /// Microsoft's reserved one: nobody's files.
    Reserved,
    Recovery,
    Data,
    /// One half of something that lies on other disks too: a dynamic disk, a storage pool.
    Shared,
    Other,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Part {
    pub number: u32,
    pub kind: Kind,
    pub size: u64,
    /// What people see of it in the Explorer.
    pub drive: Option<Drive>,
    #[serde(skip)]
    pub id: GUID,
    /// The first byte of it on the disk.
    #[serde(skip)]
    pub start: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Disk {
    pub number: u32,
    pub model: String,
    /// "NVMe", "SATA", "USB", …
    pub bus: &'static str,
    pub size: u64,
    pub parts: Vec<Part>,
    /// Nothing at all is on it: its first megabytes were read (administrators only) and are zeros. Without partitions
    /// Windows knows, but not blank, it may well be full of another system's files.
    pub blank: bool,
    /// The Windows that runs now is on it: never to be erased from here.
    pub ours: bool,
    /// Says that it is still the same disk.
    pub mark: String,
    /// The number of a disk with an old (MBR) partition table.
    #[serde(skip)]
    pub signature: Option<u32>,
}

/// The disk the user has chosen, as it was shown.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Chosen {
    pub number: u32,
    pub mark: String,
}

const EFI: GUID = GUID::from_u128(0xc12a7328_f81f_11d2_ba4b_00a0c93ec93b);
const MSR: GUID = GUID::from_u128(0xe3c9e316_0b5c_4db8_817d_f92df00215ae);
const RECOVERY: GUID = GUID::from_u128(0xde94bba4_06d1_4d40_a16a_bfd50179d6ac);
const BASIC: GUID = GUID::from_u128(0xebd0a0a2_b9e5_4433_87c0_68b6b72699c7);
const DYNAMIC: GUID = GUID::from_u128(0x5808c8aa_7e8f_42e0_85d2_e1e90434cfb3);
const DYNAMIC_DATA: GUID = GUID::from_u128(0xaf9b60a0_1431_4f62_bc68_3311714a69ad);
const POOL: GUID = GUID::from_u128(0xe75caf8f_f680_4cee_afa3_b001e56efc2d);

/// Which disks a volume lies on (winioctl.h: IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS).
const IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS: u32 = 0x0056_0000;

pub(crate) struct Device(HANDLE);

impl Drop for Device {
    fn drop(&mut self) {
        // SAFETY: closed once.
        unsafe { let _ = CloseHandle(self.0); }
    }
}

impl Device {
    /// Without any access: enough to ask, and allowed to everybody.
    pub(crate) fn open(path: &str) -> Option<Device> {
        // SAFETY: a string that lives until the call returns.
        unsafe { CreateFileW(&HSTRING::from(path), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None) }.ok().map(Device)
    }

    /// The disks a volume is made of.
    fn disks(&self) -> Option<Vec<u32>> {
        let a = self.ask(IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS, None)?;
        // SAFETY: the answer to this question is this structure, with as many entries as it says and as fit into it.
        unsafe {
            let l = a.as_ptr() as *const VOLUME_DISK_EXTENTS;
            let first = &raw const (*l).Extents as *const windows::Win32::System::Ioctl::DISK_EXTENT;
            let room = (a.len() * 8 - std::mem::offset_of!(VOLUME_DISK_EXTENTS, Extents)) / size_of::<windows::Win32::System::Ioctl::DISK_EXTENT>();
            let n = (*l).NumberOfDiskExtents as usize;
            (n > 0 && n <= room).then(|| (0..n).map(|i| (*first.add(i)).DiskNumber).collect())
        }
    }

    /// The volumes that hold the file this one lives in, when it is an opened .iso or .vhdx.
    fn hosts(&self) -> Vec<String> {
        let mut b = vec![0u64; 2048];
        let i = b.as_mut_ptr() as *mut STORAGE_DEPENDENCY_INFO;
        let mut used = 0u32;
        // SAFETY: the buffer's own length; the entries and their strings lie in it.
        unsafe {
            (*i).Version = STORAGE_DEPENDENCY_INFO_VERSION_2;
            if GetStorageDependencyInformation(self.0, GET_STORAGE_DEPENDENCY_FLAG_HOST_VOLUMES, (b.len() * 8) as u32, i, Some(&mut used)).is_err() {
                return Vec::new();
            }
            let first = &raw const (*i).Anonymous as *const STORAGE_DEPENDENCY_INFO_TYPE_2;
            (0..(*i).NumberEntries as usize).filter_map(|n| (*first.add(n)).HostVolumeName.to_string().ok()).collect()
        }
    }

    /// It is spun up, or has nothing to spin. (Where Windows does not say: yes.)
    pub(crate) fn awake(&self) -> bool {
        let mut on = windows::core::BOOL(1);
        // SAFETY: an open handle and a place of ours.
        let said = unsafe { windows::Win32::System::Power::GetDevicePowerState(self.0, &mut on) };
        !said.as_bool() || on.as_bool()
    }

    /// The answer to a question that is no structure of Windows' headers, as bytes; as long as it is.
    pub(crate) fn raw(&self, code: u32, question: &[u8], room: usize) -> Option<Vec<u8>> {
        let mut out = vec![0u8; room.max(question.len())];
        out[..question.len()].copy_from_slice(question);
        let mut n = 0u32;
        let b = out.as_mut_ptr();
        // SAFETY: the buffer's own lengths; question and answer share it, as these questions want it.
        unsafe { DeviceIoControl(self.0, code, (!question.is_empty()).then_some(b as *const _), question.len() as u32, Some(b as *mut _), out.len() as u32, Some(&mut n), None) }.ok()?;
        out.truncate(n as usize);
        Some(out)
    }

    /// The answer, aligned for the structures it is read as.
    fn ask(&self, code: u32, question: Option<&STORAGE_PROPERTY_QUERY>) -> Option<Vec<u64>> {
        let mut out = vec![0u64; 4096];
        let mut n = 0u32;
        // SAFETY: the buffers' own lengths.
        unsafe {
            DeviceIoControl(
                self.0,
                code,
                question.map(|q| &raw const *q as *const _),
                question.map_or(0, |_| size_of::<STORAGE_PROPERTY_QUERY>() as u32),
                Some(out.as_mut_ptr() as *mut _),
                (out.len() * 8) as u32,
                Some(&mut n),
                None,
            )
        }
        .ok()?;
        Some(out)
    }
}

fn text_at(b: &[u8], at: u32) -> String {
    let at = at as usize;
    if at == 0 || at >= b.len() {
        return String::new();
    }
    let end = b[at..].iter().position(|&c| c == 0).map_or(b.len(), |n| at + n);
    String::from_utf8_lossy(&b[at..end]).trim().to_string()
}

/// The part of a disk's mark that stays when it is partitioned anew.
pub fn make_of(mark: &str) -> &str {
    mark.rsplit_once('|').map_or(mark, |m| m.0)
}

/// Does this letter lie on that disk?
pub fn letter_on(letter: char, make: &str) -> bool {
    place(&format!("{letter}:")).is_some_and(|(n, _)| list().iter().any(|d| d.number == n && make_of(&d.mark) == make))
}

/// Are the first megabytes zeros? (Whoever may not read them says no.)
fn blank(number: u32) -> bool {
    use std::io::Read;
    let mut b = vec![0u8; 4 << 20];
    std::fs::File::open(format!(r"\\.\PhysicalDrive{number}")).and_then(|mut f| f.read_exact(&mut b)).is_ok() && untouched(&b)
}

/// Windows signs every disk it meets, a brand new one too: four bytes at 440 that say nothing about what is on it.
fn untouched(start: &[u8]) -> bool {
    start.iter().enumerate().all(|(i, &x)| x == 0 || (440..444).contains(&i))
}

/// Where a drive letter lies: (disk, partition).
fn place(letter: &str) -> Option<(u32, u32)> {
    let a = Device::open(&format!(r"\\.\{letter}"))?.ask(IOCTL_STORAGE_GET_DEVICE_NUMBER, None)?;
    // SAFETY: the answer to this question is this structure.
    on_disk(unsafe { &*(a.as_ptr() as *const STORAGE_DEVICE_NUMBER) })
}

/// Does this drive's disk have moving parts? (Where Windows does not say: no.)
pub fn spins(letter: &str) -> bool {
    Device::open(&format!(r"\\.\{letter}")).is_some_and(|d| turns(&d) == Some(true))
}

/// None: Windows does not say.
pub(crate) fn turns(d: &Device) -> Option<bool> {
    let q = STORAGE_PROPERTY_QUERY { PropertyId: StorageDeviceSeekPenaltyProperty, ..Default::default() };
    // DEVICE_SEEK_PENALTY_DESCRIPTOR: its version, its size (12), and then the word itself
    d.ask(IOCTL_STORAGE_QUERY_PROPERTY, Some(&q)).filter(|a| a[0] >> 32 == 12).map(|a| a[1] & 0xff != 0)
}

/// Disc drives have numbers of their own: the first of them is 0 like the first disk, and a backup on a disc lies on no
/// disk that could be erased.
fn on_disk(n: &STORAGE_DEVICE_NUMBER) -> Option<(u32, u32)> {
    const DISK: u32 = 7;
    (n.DeviceType == DISK).then_some((n.DeviceNumber, n.PartitionNumber))
}

/// What a file, a folder or a drive lies on.
#[derive(Debug, Clone, PartialEq)]
pub enum Home {
    /// The network, a real disc: nothing that could be erased here.
    Elsewhere,
    On(Vec<u32>),
    /// Windows does not say. Then it could be any disk.
    Unknown,
}

impl Home {
    pub fn first(&self) -> Option<u32> {
        match self {
            Home::On(l) => l.first().copied(),
            _ => None,
        }
    }
}

/// `\Device\HarddiskVolume3` out of `\Device\HarddiskVolume3\Users\Ada`.
fn device_of(nt: &str) -> Option<&str> {
    let rest = nt.strip_prefix(r"\Device\")?;
    Some(&nt[..8 + rest.find('\\').unwrap_or(rest.len())])
}

/// The disks under a volume; with the disks its file lies on, when it is an opened .iso or .vhdx itself.
fn under(device: &str, depth: u32) -> Home {
    let name = device.trim_start_matches(r"\\?\GLOBALROOT").to_lowercase();
    if [r"\device\mup", r"\device\lanmanredirector", r"\device\ramdisk"].iter().any(|n| name.starts_with(n)) {
        return Home::Elsewhere;
    }
    let Some(d) = Device::open(device) else { return Home::Unknown };
    let disc = name.starts_with(r"\device\cdrom");
    let mut all = match d.disks() {
        Some(l) => l,
        None if disc => Vec::new(),
        None => return Home::Unknown,
    };
    for h in d.hosts() {
        match under(h.trim_end_matches('\\'), depth + 1) {
            _ if depth > 4 => return Home::Unknown,
            Home::On(l) => all.extend(l),
            Home::Elsewhere => {}
            Home::Unknown => return Home::Unknown,
        }
    }
    all.sort_unstable();
    all.dedup();
    if all.is_empty() { Home::Elsewhere } else { Home::On(all) }
}

/// Where a file really is, in Windows' own words: `\Device\HarddiskVolume3\Users\Ada`.
fn nt_path(path: &Path) -> Option<String> {
    let all = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
    // SAFETY: a string that lives until the call returns; the handle is closed with the value; the buffer's own length.
    unsafe {
        let h = Device(CreateFileW(&HSTRING::from(path), 0, all, None, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, None).ok()?);
        let mut b = vec![0u16; 33_000];
        let n = GetFinalPathNameByHandleW(h.0, &mut b, VOLUME_NAME_NT) as usize;
        (n > 0 && n < b.len()).then(|| String::from_utf16_lossy(&b[..n]))
    }
}

/// Two paths lead to the same volume.
pub fn same_volume(a: &Path, b: &Path) -> bool {
    let of = |p: &Path| nt_path(p).and_then(|n| device_of(&n).map(str::to_lowercase));
    of(a).is_some_and(|v| of(b) == Some(v))
}

/// Links, folders that are disks of their own and `subst` letters are followed to where the file really is.
pub fn home(path: &Path) -> Home {
    let Some(nt) = nt_path(path) else { return Home::Unknown };
    device_of(&nt).map_or(Home::Unknown, |d| under(&format!(r"\\?\GLOBALROOT{d}"), 0))
}

/// The disks this Windows needs to run and to start. None = nobody can say.
fn ours() -> Option<Vec<u32>> {
    let mut all = match home(Path::new(&format!("{}\\", machine::system_drive()))) {
        Home::On(l) => l,
        // (the small Windows of a disc lives in memory)
        _ if machine::from_a_disc() => return Some(Vec::new()),
        _ => return None,
    };
    if !machine::from_a_disc() {
        // (where it starts from can be another disk; nobody knows where: then every disk could be the one)
        let p = machine::reg_text(r"SYSTEM\Setup", "SystemPartition").filter(|p| p.starts_with(r"\Device\"))?;
        let Home::On(l) = under(&format!(r"\\?\GLOBALROOT{p}"), 0) else { return None };
        all.extend(l);
    }
    Some(all)
}

/// Why this disk is not to be erased. `kept`: where the things lie that are still needed (the backup, the drivers).
pub fn refusal(d: &Disk, kept: &[Home], why: &'static str) -> Option<Fail> {
    if d.ours {
        Some(Fail::key("disk_ours"))
    } else if d.parts.iter().any(|p| p.kind == Kind::Shared) {
        Some(Fail::key("disk_shared"))
    } else if kept.contains(&Home::Unknown) {
        Some(Fail::key("disk_unsure"))
    } else if kept.iter().any(|h| matches!(h, Home::On(l) if l.contains(&d.number))) {
        Some(Fail::key(why))
    } else {
        None
    }
}

impl Disk {
    /// The partitions with files on them that nobody can look into from here: locked by BitLocker, of another system,
    /// or without a letter.
    pub fn unseen(&self) -> impl Iterator<Item = &Part> {
        self.parts.iter().filter(|p| p.drive.is_none() && matches!(p.kind, Kind::Data | Kind::Shared | Kind::Other) && p.size > 64 << 20)
    }
}

/// While it lives, Windows gives the disk's number to no other disk, even when it is pulled out.
pub struct Held(Device);

pub fn hold(number: u32) -> Res<Held> {
    Device::open(&format!(r"\\.\PhysicalDrive{number}")).map(Held).ok_or(Fail::key("disk_gone"))
}

impl Held {
    pub fn there(&self) -> Res<()> {
        self.0.ask(IOCTL_DISK_GET_DRIVE_GEOMETRY_EX, None).map(|_| ()).ok_or(Fail::key("disk_gone"))
    }
}

fn kind(e: &PARTITION_INFORMATION_EX) -> (Kind, GUID) {
    // SAFETY: the style says which half of the union it is.
    unsafe {
        if e.PartitionStyle.0 == 1 {
            let g = e.Anonymous.Gpt;
            let k = match g.PartitionType {
                EFI => Kind::Boot,
                MSR => Kind::Reserved,
                RECOVERY => Kind::Recovery,
                BASIC => Kind::Data,
                DYNAMIC | DYNAMIC_DATA | POOL => Kind::Shared,
                _ => Kind::Other,
            };
            return (k, g.PartitionId);
        }
        let m = e.Anonymous.Mbr;
        let k = match m.PartitionType {
            0x27 => Kind::Recovery,
            0x42 => Kind::Shared,
            0x06 | 0x07 | 0x0B | 0x0C | 0x0E => Kind::Data,
            _ => Kind::Other,
        };
        (k, GUID::zeroed())
    }
}

#[allow(non_upper_case_globals)] // Windows' own names in the patterns
/// Its maker's words for it, its serial number and how it is connected. Windows remembers them: no disk is woken up for it.
fn who(d: &Device) -> (String, String, &'static str) {
    let q = STORAGE_PROPERTY_QUERY::default(); // StorageDeviceProperty, PropertyStandardQuery
    let Some(a) = d.ask(IOCTL_STORAGE_QUERY_PROPERTY, Some(&q)) else { return Default::default() };
    // SAFETY: the answer starts with this structure; the offsets are read inside the buffer.
    let (h, b) = unsafe { (&*(a.as_ptr() as *const STORAGE_DEVICE_DESCRIPTOR), std::slice::from_raw_parts(a.as_ptr() as *const u8, a.len() * 8)) };
    let vendor = text_at(b, h.VendorIdOffset);
    let product = text_at(b, h.ProductIdOffset);
    let model = if vendor.is_empty() || product.to_lowercase().starts_with(&vendor.to_lowercase()) || vendor == "NVMe" { product } else { format!("{vendor} {product}") };
    let bus = match h.BusType {
        BusTypeNvme => "NVMe",
        BusTypeSata | BusTypeAta => "SATA",
        BusTypeUsb => "USB",
        BusTypeSd | BusTypeMmc => "SD",
        _ => "",
    };
    (model, text_at(b, h.SerialNumberOffset), bus)
}

fn one(number: u32, drives: &[(Drive, (u32, u32))], ours: Option<&[u32]>) -> Option<Disk> {
    let d = Device::open(&format!(r"\\.\PhysicalDrive{number}"))?;
    let g = d.ask(IOCTL_DISK_GET_DRIVE_GEOMETRY_EX, None)?;
    // SAFETY: the answer to this question is this structure.
    let size = unsafe { &*(g.as_ptr() as *const DISK_GEOMETRY_EX) }.DiskSize as u64;
    if size == 0 {
        return None; // an empty card reader
    }
    let (model, serial, bus) = who(&d);
    let mut parts = Vec::new();
    let mut table = String::new();
    let mut signature = None;
    if let Some(a) = d.ask(IOCTL_DISK_GET_DRIVE_LAYOUT_EX, None) {
        // SAFETY: the answer starts with this structure and holds `PartitionCount` entries, as far as the buffer goes.
        unsafe {
            let l = a.as_ptr() as *const DRIVE_LAYOUT_INFORMATION_EX;
            let first = &raw const (*l).PartitionEntry as *const PARTITION_INFORMATION_EX;
            let room = (a.len() * 8 - std::mem::offset_of!(DRIVE_LAYOUT_INFORMATION_EX, PartitionEntry)) / size_of::<PARTITION_INFORMATION_EX>();
            table = if (*l).PartitionStyle == 1 { format!("{:?}", (*l).Anonymous.Gpt.DiskId) } else { format!("{:x}", (*l).Anonymous.Mbr.Signature) };
            signature = ((*l).PartitionStyle == 0).then(|| (*l).Anonymous.Mbr.Signature);
            for i in 0..((*l).PartitionCount as usize).min(room) {
                let e = &*first.add(i);
                if e.PartitionNumber == 0 || e.PartitionLength <= 0 {
                    continue; // MBR's empty rows
                }
                let (kind, id) = kind(e);
                table += &format!("|{id:?}:{}:{}", e.StartingOffset, e.PartitionLength);
                let drive = drives.iter().find(|d| d.1 == (number, e.PartitionNumber)).map(|d| d.0.clone());
                parts.push(Part { number: e.PartitionNumber, kind, size: e.PartitionLength as u64, drive, id, start: e.StartingOffset as u64 });
            }
        }
    }
    // (two alike without a number of their own differ by what is on them)
    let sum = ring::digest::digest(&ring::digest::SHA256, table.as_bytes());
    let mark = format!("{model}|{serial}|{size}|{}", sum.as_ref()[..8].iter().map(|b| format!("{b:02x}")).collect::<String>());
    let blank = parts.is_empty() && blank(number);
    Some(Disk { blank, number, model: if model.is_empty() { format!("Disk {number}") } else { model }, bus, size, parts, ours: ours.is_none_or(|l| l.contains(&number)), mark, signature })
}

/// A disk that is there. `who`: the same disk has the same, whatever its number is today.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct There {
    pub number: u32,
    pub who: String,
    /// Their drives are not looked into.
    pub letters: Vec<String>,
}

/// The disks that are awake, and those that are not; nothing here reads from a disk, so none is woken up.
pub(crate) fn awake() -> (Vec<(Disk, There)>, Vec<There>) {
    let letters: Vec<(String, u32)> = machine::letters().into_iter().filter_map(|l| place(&l).map(|p| (l, p.0))).collect();
    let ours = ours();
    let (mut up, mut asleep) = (Vec::new(), Vec::new());
    for n in 0..64 {
        let Some(d) = Device::open(&format!(r"\\.\PhysicalDrive{n}")) else { continue };
        let (model, serial, _) = who(&d);
        let there = There { number: n, who: format!("{model}|{serial}"), letters: letters.iter().filter(|l| l.1 == n).map(|l| l.0.clone()).collect() };
        if d.awake() {
            up.extend(one(n, &[], ours.as_deref()).map(|d| (d, there)));
        } else {
            asleep.push(there);
        }
    }
    (up, asleep)
}

pub fn list() -> Vec<Disk> {
    let drives: Vec<_> = machine::drives().into_iter().filter_map(|d| place(&d.letter).map(|p| (d, p))).collect();
    // (not known: then every disk could be the one)
    let ours = ours();
    let mut all: Vec<Disk> = (0..64).filter_map(|n| one(n, &drives, ours.as_deref())).collect();
    tell_apart(&mut all);
    all
}

/// Two of the same make and size are told apart by the number Windows gives them.
fn tell_apart(all: &mut [Disk]) {
    let twins: Vec<u32> = all.iter().filter(|d| all.iter().any(|e| e.number != d.number && e.model == d.model && e.size == d.size)).map(|d| d.number).collect();
    for d in all.iter_mut().filter(|d| twins.contains(&d.number)) {
        d.model = format!("{} (Disk {})", d.model, d.number);
    }
}

/// A folder of a partition without a letter (administrators only).
pub fn inside(disk: u32, part: u32) -> PathBuf {
    format!(r"\\?\GLOBALROOT\Device\Harddisk{disk}\Partition{part}\").into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_disk_is_blank_with_windows_signature_and_nothing_else() {
        let mut b = vec![0u8; 4096];
        assert!(untouched(&b));
        b[440..444].copy_from_slice(&[0, 19, 23, 19]);
        assert!(untouched(&b));
        for at in [0, 439, 444, 446, 510, 1024, 4095] {
            let mut c = b.clone();
            c[at] = 1;
            assert!(!untouched(&c), "{at}");
        }
    }

    #[test]
    fn a_disc_drive_is_not_the_first_disk() {
        assert_eq!(on_disk(&STORAGE_DEVICE_NUMBER { DeviceType: 7, DeviceNumber: 0, PartitionNumber: 3 }), Some((0, 3)));
        assert_eq!(on_disk(&STORAGE_DEVICE_NUMBER { DeviceType: 2, DeviceNumber: 0, PartitionNumber: u32::MAX }), None);
    }

    #[test]
    fn twins_are_told_apart() {
        let d = |number, model: &str, size| Disk { number, model: model.into(), bus: "NVMe", size, parts: vec![], blank: false, ours: false, mark: format!("{model}|{number}|{size}"), signature: None };
        let mut all = vec![d(0, "A", 10), d(1, "A", 10), d(2, "A", 20), d(3, "B", 10)];
        tell_apart(&mut all);
        assert_eq!(all.iter().map(|d| d.model.as_str()).collect::<Vec<_>>(), ["A (Disk 0)", "A (Disk 1)", "A", "B"]);
        assert_eq!(all[1].mark, "A|1|10");
    }

    #[test]
    fn our_own_disk_is_found_and_marked() {
        let all = list();
        let ours: Vec<_> = all.iter().filter(|d| d.ours).collect();
        assert_eq!(ours.len(), 1, "{all:#?}");
        let d = ours[0];
        assert!(d.size > 0 && !d.model.is_empty() && d.mark.contains(&d.size.to_string()));
        assert!(d.parts.iter().any(|p| p.drive.as_ref().is_some_and(|v| v.letter == machine::system_drive())), "{d:#?}");
        assert_eq!(home(Path::new(&format!(r"{}\Windows", machine::system_drive()))), Home::On(vec![d.number]));
        assert_eq!(home(&std::env::temp_dir().join("there is no such file")), Home::Unknown);
        assert!(hold(d.number).unwrap().there().is_ok());
        assert_eq!(hold(63).err(), Some(Fail::key("disk_gone")));
    }

    #[test]
    fn the_device_is_cut_out_of_the_path() {
        assert_eq!(device_of(r"\Device\HarddiskVolume3\Users\Ada"), Some(r"\Device\HarddiskVolume3"));
        assert_eq!(device_of(r"\Device\HarddiskVolume3"), Some(r"\Device\HarddiskVolume3"));
        assert_eq!(device_of(r"C:\x"), None);
    }

    /// An opened .iso is a disc, but erasing the disk its file lies on would take it away.
    #[test]
    fn an_opened_iso_leads_to_the_disk_its_file_is_on() {
        let dir = std::env::temp_dir().join(format!("wm_home_{}", std::process::id()));
        std::fs::create_dir_all(dir.join("in")).unwrap();
        std::fs::write(dir.join(r"in\a.txt"), "a").unwrap();
        let iso = dir.join("a.iso");
        {
            let _com = crate::iso::Com::start();
            let parts = crate::iso::Parts { ground: &dir.join("in"), without: vec![], with: vec![], label: "X".into() };
            crate::iso::write(&parts, &iso, &|_, _| true).unwrap();
        }
        let d = crate::iso::Disc::open(&iso).unwrap();
        assert_eq!(home(&d.root().join("a.txt")), home(&iso));
        assert!(matches!(home(&iso), Home::On(_)));
        drop(d);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_disk_is_refused_when_in_doubt() {
        let d = |ours, kind| Disk { number: 2, model: "A".into(), bus: "", size: 1, parts: vec![Part { number: 1, kind, size: 1, drive: None, id: GUID::zeroed(), start: 0 }], blank: false, ours, mark: String::new(), signature: None };
        let no = |d: &Disk, kept: &[Home]| refusal(d, kept, "disk_image");
        assert_eq!(no(&d(false, Kind::Data), &[Home::On(vec![1]), Home::Elsewhere]), None);
        assert!(no(&d(true, Kind::Data), &[]).unwrap().is("disk_ours"));
        assert!(no(&d(false, Kind::Shared), &[]).unwrap().is("disk_shared"));
        assert!(no(&d(false, Kind::Data), &[Home::Elsewhere, Home::Unknown]).unwrap().is("disk_unsure"));
        assert!(no(&d(false, Kind::Data), &[Home::On(vec![1, 2])]).unwrap().is("disk_image"));
    }
}
