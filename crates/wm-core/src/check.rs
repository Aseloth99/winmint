//! Reads a whole image file back: every part is taken from the disk, unpacked and compared with the sum (SHA-1) that
//! was written beside it. Windows' own library has no such call (its "no apply" only lists the names), and a backup
//! nobody has read is only a hope. The format is described in Microsoft's "Windows Imaging File Format" paper, the
//! packing in [MS-XCA] (XPRESS) and [MS-PATCH] (LZX).
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::sync_channel;

use crate::fail::{Fail, Res, io};

const CHUNK: usize = 32 << 10;
/// How much is read at a time.
const PORTION: usize = 32 << 20;

const PACKED: u8 = 4;
const PART_OF_A_ROW: u8 = 8;
const SOLID: u8 = 16;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Way {
    Plain,
    Xpress,
    Lzx,
}

/// A stretch of the file: where, how long there, how long unpacked.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Place {
    flags: u8,
    packed: u64,
    at: u64,
    whole: u64,
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

fn u64_at(b: &[u8], at: usize) -> u64 {
    u64::from(u32_at(b, at)) | u64::from(u32_at(b, at + 4)) << 32
}

fn place(b: &[u8]) -> Place {
    let first = u64_at(b, 0);
    Place { flags: (first >> 56) as u8, packed: first & ((1 << 56) - 1), at: u64_at(b, 8), whole: u64_at(b, 16) }
}

#[derive(Debug, Clone, Copy)]
struct Part {
    place: Place,
    sum: [u8; 20],
}

struct List {
    way: Way,
    parts: Vec<Part>,
}

/// None: a kind of file this cannot read (the tightest packing of Microsoft's .esd files, or one cut into pieces).
fn list(f: &mut File, bad: &dyn Fn(std::io::Error) -> Fail) -> Res<Option<List>> {
    let broken = || Fail::key("image_broken");
    let length = f.metadata().map_err(bad)?.len();
    let mut head = [0u8; 208];
    f.read_exact(&mut head).map_err(bad)?;
    if !head.starts_with(b"MSWIM\0\0\0") {
        return Err(broken());
    }
    let flags = u32_at(&head, 16);
    let way = match flags & 0xE_0002 {
        0 | 2 if flags & 2 == 0 => Way::Plain,
        0x2_0002 => Way::Xpress,
        0x4_0002 => Way::Lzx,
        _ => return Ok(None),
    };
    if u32_at(&head, 12) != 0x1_0D00 || way != Way::Plain && u32_at(&head, 20) as usize != CHUNK || head[42] > 1 {
        return Ok(None);
    }
    let table = place(&head[48..72]);
    if table.flags & PACKED != 0 || table.at.saturating_add(table.packed) > length || table.packed % 50 != 0 {
        return Err(broken());
    }
    let mut b = vec![0u8; table.packed as usize];
    f.seek(SeekFrom::Start(table.at)).and_then(|_| f.read_exact(&mut b)).map_err(bad)?;
    let mut parts: Vec<Part> = b.chunks_exact(50).map(|e| Part { place: place(e), sum: e[30..50].try_into().expect("20 bytes") }).filter(|p| p.place.whole > 0).collect();
    if parts.iter().any(|p| p.place.flags & (PART_OF_A_ROW | SOLID) != 0) {
        return Ok(None);
    }
    if parts.is_empty() || parts.iter().any(|p| p.place.at.saturating_add(p.place.packed) > length) {
        return Err(broken());
    }
    // (a few bytes that say they are terabytes: their table alone would fill the memory)
    if parts.iter().any(|p| if p.place.flags & PACKED != 0 { table_size(&p.place) > p.place.packed } else { p.place.whole != p.place.packed }) {
        return Err(broken());
    }
    parts.sort_unstable_by_key(|p| p.place.at);
    Ok(Some(List { way, parts }))
}

/// A piece of the file in memory, with what is in it.
struct Portion {
    data: Vec<u8>,
    /// Whole parts: (where in `data`, the part).
    parts: Vec<(usize, Part)>,
    /// Or some chunks of one big part: (where each begins and ends in `data`, how long it is unpacked), and at its end
    /// the sum.
    chunks: Vec<(usize, usize, usize)>,
    last: Option<[u8; 20]>,
    done: u64,
}

fn chunk_count(p: &Place) -> usize {
    p.whole.div_ceil(CHUNK as u64) as usize
}

/// Where the chunks of a packed part begin, from the table in front of them; one more for the end.
fn starts(p: &Place, table: &[u8]) -> Option<Vec<u64>> {
    let n = chunk_count(p);
    let wide = p.whole > u64::from(u32::MAX);
    let mut all = Vec::with_capacity(n + 1);
    all.push(0);
    all.extend((0..n - 1).map(|i| if wide { u64_at(table, 8 * i) } else { u32_at(table, 4 * i).into() }));
    all.push(p.packed.checked_sub(table_size(p))?);
    all.is_sorted().then_some(all)
}

fn table_size(p: &Place) -> u64 {
    (chunk_count(p) as u64 - 1) * if p.whole > u64::from(u32::MAX) { 8 } else { 4 }
}

fn unpacked(whole: u64, i: usize) -> usize {
    (whole - i as u64 * CHUNK as u64).min(CHUNK as u64) as usize
}

fn read(f: &mut File, l: &List, send: &mut dyn FnMut(Portion) -> bool) -> std::io::Result<()> {
    let empty = || Portion { data: Vec::new(), parts: Vec::new(), chunks: Vec::new(), last: None, done: 0 };
    let mut now = empty();
    for p in &l.parts {
        let at = p.place;
        if at.packed > PORTION as u64 || at.whole > 4 * PORTION as u64 {
            if !now.parts.is_empty() && !send(std::mem::replace(&mut now, empty())) {
                return Ok(());
            }
            f.seek(SeekFrom::Start(at.at))?;
            // (a part that is not packed is cut into chunks all the same)
            let begin = if at.flags & PACKED != 0 {
                let mut table = vec![0u8; table_size(&at) as usize];
                f.read_exact(&mut table)?;
                starts(&at, &table).ok_or(std::io::ErrorKind::InvalidData)?
            } else {
                (0..chunk_count(&at) as u64).map(|i| i * CHUNK as u64).chain([at.whole]).collect()
            };
            let n = begin.len() - 1;
            let mut i = 0;
            while i < n {
                let mut to = i + 1;
                while to < n && (begin[to + 1] - begin[i]) as usize <= PORTION && to - i < PORTION / CHUNK {
                    to += 1;
                }
                let mut data = vec![0u8; (begin[to] - begin[i]) as usize];
                f.read_exact(&mut data)?;
                let chunks = (i..to).map(|c| ((begin[c] - begin[i]) as usize, (begin[c + 1] - begin[i]) as usize, unpacked(at.whole, c))).collect();
                let done = data.len() as u64;
                if !send(Portion { data, parts: Vec::new(), chunks, last: (to == n).then_some(p.sum), done }) {
                    return Ok(());
                }
                i = to;
            }
            continue;
        }
        if now.data.len() + at.packed as usize > PORTION && !send(std::mem::replace(&mut now, empty())) {
            return Ok(());
        }
        f.seek(SeekFrom::Start(at.at))?;
        let from = now.data.len();
        now.data.resize(from + at.packed as usize, 0);
        f.read_exact(&mut now.data[from..])?;
        now.parts.push((from, *p));
        now.done += at.packed;
    }
    if !now.parts.is_empty() {
        send(now);
    }
    Ok(())
}

type Sum = ring::digest::Context;

fn new_sum() -> Sum {
    Sum::new(&ring::digest::SHA1_FOR_LEGACY_USE_ONLY)
}

/// One chunk, unpacked. One that did not get smaller lies there as it is.
fn chunk<'a>(way: Way, packed: &'a [u8], whole: usize, u: &'a mut Unpacker) -> Option<&'a [u8]> {
    if packed.len() == whole {
        return Some(packed);
    }
    let out = u.out.get_mut(..whole)?;
    match way {
        Way::Plain => return None,
        Way::Xpress => xpress(packed, out, &mut u.table)?,
        Way::Lzx => lzx(packed, out, &mut u.lzx, &mut u.table)?,
    }
    Some(&u.out[..whole])
}

fn part_is_whole(way: Way, data: &[u8], p: &Part, u: &mut Unpacker) -> bool {
    let mut sum = new_sum();
    if p.place.flags & PACKED == 0 {
        sum.update(data);
        return p.place.packed == p.place.whole && sum.finish().as_ref() == p.sum;
    }
    let table = table_size(&p.place) as usize;
    let Some(begin) = data.get(..table).and_then(|t| starts(&p.place, t)) else { return false };
    for i in 0..begin.len() - 1 {
        let Some(piece) = data.get(table + begin[i] as usize..table + begin[i + 1] as usize) else { return false };
        match chunk(way, piece, unpacked(p.place.whole, i), u) {
            Some(b) => sum.update(b),
            None => return false,
        }
    }
    sum.finish().as_ref() == p.sum
}

/// Every part of the file. `seen` gets how much of it is done (0–100) and says whether to stop. False: it cannot be
/// checked this way (see `list`).
pub fn whole(file: &Path, seen: &mut dyn FnMut(f64) -> bool) -> Res<bool> {
    let bad = |e: std::io::Error| if e.kind() == std::io::ErrorKind::InvalidData || e.kind() == std::io::ErrorKind::UnexpectedEof { Fail::key("image_broken").with(file.display()) } else { io("file_read")(e).with(file.display()) };
    let mut f = File::open(file).map_err(bad)?;
    let Some(l) = list(&mut f, &bad).map_err(|e| if e.is("image_broken") { e.with(file.display()) } else { e })? else { return Ok(false) };
    let all: u64 = l.parts.iter().map(|p| p.place.packed).sum::<u64>().max(1);
    let workers = std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(1, 12);
    let way = l.way;
    let (tx, rx) = sync_channel::<Portion>(2);
    std::thread::scope(|s| {
        let reader = s.spawn(move || read(&mut f, &l, &mut |p| tx.send(p).is_ok()));
        let mut big = new_sum();
        let mut done = 0u64;
        for p in rx {
            let good = if p.chunks.is_empty() {
                let (next, good) = (AtomicUsize::new(0), AtomicBool::new(true));
                std::thread::scope(|s| {
                    for _ in 0..workers.min(p.parts.len()) {
                        s.spawn(|| {
                            let mut u = Unpacker::default();
                            while good.load(Ordering::Relaxed)
                                && let Some((at, part)) = p.parts.get(next.fetch_add(1, Ordering::Relaxed))
                            {
                                if !part_is_whole(way, &p.data[*at..*at + part.place.packed as usize], part, &mut u) {
                                    good.store(false, Ordering::Relaxed);
                                }
                            }
                        });
                    }
                });
                good.into_inner()
            } else {
                let each = p.chunks.len().div_ceil(workers);
                let mut out: Vec<Option<Vec<u8>>> = Vec::new();
                std::thread::scope(|s| {
                    let jobs: Vec<_> = p
                        .chunks
                        .chunks(each)
                        .map(|c| {
                            let data = &p.data;
                            s.spawn(move || {
                                let mut u = Unpacker::default();
                                let mut all = Vec::with_capacity(c.len() * CHUNK);
                                for (a, b, n) in c {
                                    all.extend_from_slice(chunk(way, &data[*a..*b], *n, &mut u)?);
                                }
                                Some(all)
                            })
                        })
                        .collect();
                    out = jobs.into_iter().map(|j| j.join().ok().flatten()).collect();
                });
                let whole = out.iter().all(Option::is_some);
                out.iter().flatten().for_each(|b| big.update(b));
                match p.last {
                    Some(sum) => whole && std::mem::replace(&mut big, new_sum()).finish().as_ref() == sum,
                    None => whole,
                }
            };
            if !good {
                return Err(Fail::key("image_broken").with(file.display()));
            }
            done += p.done;
            if !seen(done as f64 / all as f64 * 100.0) {
                return Err(Fail::Stopped);
            }
        }
        reader.join().map_err(|_| Fail::key("file_read"))?.map_err(bad)?;
        Ok(true)
    })
}

// ------------------------------------------------------------------ unpacking

/// The rooms the two ways work in, kept between chunks.
struct Unpacker {
    out: Vec<u8>,
    table: Vec<u16>,
    lzx: Box<Lzx>,
}

impl Default for Unpacker {
    fn default() -> Unpacker {
        Unpacker { out: vec![0; CHUNK], table: vec![0; 1 << 16], lzx: Box::default() }
    }
}

/// Bits come in little words of 16, the highest bit first.
struct Bits<'a> {
    b: &'a [u8],
    at: usize,
    hold: u64,
    have: u32,
}

impl<'a> Bits<'a> {
    fn new(b: &'a [u8]) -> Bits<'a> {
        Bits { b, at: 0, hold: 0, have: 0 }
    }

    /// At least `n` bits (≤ 32) in hand; behind the end come zeros.
    #[inline]
    fn need(&mut self, n: u32) {
        while self.have < n {
            let w = match self.b.get(self.at..self.at + 2) {
                Some(w) => u16::from_le_bytes([w[0], w[1]]),
                None => 0,
            };
            self.at += 2;
            self.hold |= u64::from(w) << (48 - self.have);
            self.have += 16;
        }
    }

    #[inline]
    fn peek(&self, n: u32) -> usize {
        if n == 0 { 0 } else { (self.hold >> (64 - n)) as usize }
    }

    #[inline]
    fn drop(&mut self, n: u32) {
        self.hold <<= n;
        self.have -= n;
    }

    #[inline]
    fn take(&mut self, n: u32) -> usize {
        self.need(n);
        let v = self.peek(n);
        self.drop(n);
        v
    }

    /// Where the bytes begin that are not packed: on the next word, and a whole word further when this one is just over.
    fn next_word(&mut self) -> usize {
        self.need(1);
        self.at - 2 * ((self.have - 1) / 16) as usize
    }

    /// Went on far behind the end: what comes is not a packed chunk.
    fn beyond(&self) -> bool {
        self.at > self.b.len() + 8
    }
}

const LONGEST: u32 = 16;

/// For every `bits` ahead: which symbol, and how long it is (in the low bits). `lengths`: of each symbol, 0 = unused.
fn build(lengths: &[u8], bits: u32, table: &mut [u16]) -> Option<()> {
    let table = &mut table[..1 << bits];
    let mut count = [0u32; LONGEST as usize + 1];
    for &l in lengths {
        *count.get_mut(l as usize)? += 1;
    }
    count[0] = 0;
    let mut at = [0usize; LONGEST as usize + 2];
    for l in 1..=LONGEST as usize {
        at[l + 1] = at[l] + if l as u32 <= bits { (count[l] as usize) << (bits - l as u32) } else if count[l] > 0 { return None } else { 0 };
    }
    let end = at[LONGEST as usize + 1];
    if end > table.len() {
        return None;
    }
    for (s, &l) in lengths.iter().enumerate() {
        if l > 0 {
            let n = 1usize << (bits - u32::from(l));
            let from = &mut at[l as usize];
            table[*from..*from + n].fill((s as u16) << 4 | u16::from(l - 1));
            *from += n;
        }
    }
    // (bits that stand for nothing: an empty tree, or a damaged one)
    table[end..].fill(NOTHING);
    Some(())
}

const NOTHING: u16 = u16::MAX;

#[inline]
fn symbol(b: &mut Bits, bits: u32, table: &[u16]) -> Option<usize> {
    b.need(bits);
    let e = table[b.peek(bits)];
    if e == NOTHING {
        return None;
    }
    b.drop(u32::from(e & 15) + 1);
    Some((e >> 4) as usize)
}

/// Copies what was there `back` bytes ago; the two may overlap.
#[inline]
fn again(out: &mut [u8], at: usize, back: usize, n: usize) -> Option<()> {
    if back == 0 || back > at || at + n > out.len() {
        return None;
    }
    if back >= n {
        out.copy_within(at - back..at - back + n, at);
    } else {
        for i in at..at + n {
            out[i] = out[i - back];
        }
    }
    Some(())
}

fn xpress(packed: &[u8], out: &mut [u8], table: &mut [u16]) -> Option<()> {
    let mut lengths = [0u8; 512];
    for (i, b) in packed.get(..256)?.iter().enumerate() {
        (lengths[2 * i], lengths[2 * i + 1]) = (b & 15, b >> 4);
    }
    build(&lengths, 15, table)?;
    // (the bits are read 16 at a time as they are used up, and long lengths lie between them as bytes: the order in
    // which words are fetched is a part of the format)
    let b = &packed[256..];
    let word = |at: usize| b.get(at..at + 2).map_or(0, |w| u32::from(u16::from_le_bytes([w[0], w[1]])));
    let mut hold = word(0) << 16 | word(2);
    let (mut pos, mut extra) = (4usize, 16i32);
    let mut at = 0;
    while at < out.len() {
        let e = table[(hold >> 17) as usize];
        if e == NOTHING || pos > b.len() + 8 {
            return None;
        }
        let mut eat = |n: i32, pos: &mut usize| {
            hold = if n == 32 { 0 } else { hold << n };
            extra -= n;
            if extra < 0 {
                hold |= word(*pos) << -extra;
                extra += 16;
                *pos += 2;
            }
            hold
        };
        let mut h = eat(i32::from(e & 15) + 1, &mut pos);
        let s = (e >> 4) as usize;
        if s < 256 {
            out[at] = s as u8;
            at += 1;
            continue;
        }
        let (mut n, bits) = (s & 15, (s >> 4) & 15);
        if n == 15 {
            n = usize::from(*b.get(pos)?);
            pos += 1;
            if n == 255 {
                n = word(pos) as usize;
                pos += 2;
            } else {
                n += 15;
            }
        }
        let mut back = 1usize << bits;
        if bits > 0 {
            back |= (h >> (32 - bits)) as usize;
            h = eat(bits as i32, &mut pos);
        }
        let _ = h;
        again(out, at, back, n + 3)?;
        at += n + 3;
    }
    Some(())
}

const SLOTS: usize = 30;
const MAIN: usize = 256 + 8 * SLOTS;
const LENGTHS: usize = 249;

struct Lzx {
    main: [u8; MAIN],
    lengths: [u8; LENGTHS],
}

impl Default for Lzx {
    fn default() -> Lzx {
        Lzx { main: [0; MAIN], lengths: [0; LENGTHS] }
    }
}

/// The lengths of a tree's symbols: told as differences to the tree before, packed with a small tree of their own.
fn tree(b: &mut Bits, lengths: &mut [u8], table: &mut [u16]) -> Option<()> {
    let mut small = [0u8; 20];
    for l in &mut small {
        *l = b.take(4) as u8;
    }
    build(&small, 15, table)?;
    let less = |old: u8, s: usize| ((17 + usize::from(old) - s) % 17) as u8;
    let mut i = 0;
    while i < lengths.len() {
        let (n, v) = match symbol(b, 15, table)? {
            17 => (4 + b.take(4), 0),
            18 => (20 + b.take(5), 0),
            19 => {
                let n = 4 + b.take(1);
                let s = symbol(b, 15, table)?;
                (n, less(lengths[i], if s <= 16 { s } else { return None }))
            }
            s => (1, less(lengths[i], s)),
        };
        let to = (i + n).min(lengths.len());
        lengths[i..to].fill(v);
        i = to;
    }
    Some(())
}

/// Of an offset's slot: where it begins, and how many bits follow.
const fn slots() -> [(u32, u32); SLOTS] {
    let mut all = [(0, 0); SLOTS];
    let (mut i, mut base) = (0, 0);
    while i < SLOTS {
        let bits = if i < 4 { 0 } else { (i as u32 - 2) / 2 };
        all[i] = (base, bits);
        base += 1 << bits;
        i += 1;
    }
    all
}

const SLOT: [(u32, u32); SLOTS] = slots();

fn lzx(packed: &[u8], out: &mut [u8], l: &mut Lzx, table: &mut [u16]) -> Option<()> {
    const BITS: u32 = 16;
    *l = Lzx::default();
    let mut b = Bits::new(packed);
    let mut last = [1usize; 3];
    let mut at = 0;
    let mut calls = false;
    let mut main = vec![0u16; 1 << BITS];
    let mut long = vec![0u16; 1 << BITS];
    let mut aligned = [0u16; 1 << 7];
    while at < out.len() {
        let kind = b.take(3);
        let size = if b.take(1) == 1 { CHUNK } else { b.take(16) };
        let end = at.checked_add(size).filter(|&e| size > 0 && e <= out.len())?;
        if kind == 3 {
            // as it is: from the next word on, with the three last offsets in front
            let from = b.next_word();
            let head = packed.get(from..from + 12)?;
            last = [0, 4, 8].map(|i| u32_at(head, i) as usize);
            out[at..end].copy_from_slice(packed.get(from + 12..from + 12 + size)?);
            calls = true;
            b = Bits { b: packed, at: from + 12 + size + (size & 1), hold: 0, have: 0 };
            at = end;
            continue;
        }
        if kind == 2 {
            let mut lengths = [0u8; 8];
            for x in &mut lengths {
                *x = b.take(3) as u8;
            }
            build(&lengths, 7, &mut aligned)?;
        } else if kind != 1 {
            return None;
        }
        tree(&mut b, &mut l.main[..256], table)?;
        tree(&mut b, &mut l.main[256..], table)?;
        build(&l.main, BITS, &mut main)?;
        tree(&mut b, &mut l.lengths, table)?;
        build(&l.lengths, BITS, &mut long)?;
        calls |= l.main[0xE8] != 0;
        while at < end {
            let s = symbol(&mut b, BITS, &main)?;
            if s < 256 {
                out[at] = s as u8;
                at += 1;
                continue;
            }
            let s = s - 256;
            let mut n = s & 7;
            if n == 7 {
                n += symbol(&mut b, BITS, &long)?;
            }
            n += 2;
            let back = match s >> 3 {
                i @ 0..3 => {
                    last.swap(0, i);
                    last[0]
                }
                slot => {
                    let (base, bits) = *SLOT.get(slot)?;
                    let more = if kind == 2 && bits >= 3 { (b.take(bits - 3) << 3) + symbol(&mut b, 7, &aligned)? } else { b.take(bits) };
                    last = [(base as usize + more).checked_sub(2)?, last[0], last[1]];
                    last[0]
                }
            };
            if at + n > end {
                return None;
            }
            again(out, at, back, n)?;
            at += n;
        }
        if b.beyond() {
            return None;
        }
    }
    if calls {
        put_calls_back(out);
    }
    Some(())
}

/// Before packing, the targets of x86 calls were written as absolute places: the same call then looks the same.
fn put_calls_back(b: &mut [u8]) {
    const SIZE: i32 = 12_000_000;
    if b.len() <= 10 {
        return;
    }
    let mut i = 0;
    while i < b.len() - 10 {
        if b[i] != 0xE8 {
            i += 1;
            continue;
        }
        let v = u32_at(b, i + 1) as i32;
        let new = if v >= 0 { (v < SIZE).then(|| v - i as i32) } else { (v >= -(i as i32)).then(|| v + SIZE) };
        if let Some(n) = new {
            b[i + 1..i + 5].copy_from_slice(&n.to_le_bytes());
        }
        i += 5;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lengths_of(pairs: &[(usize, u8)], n: usize) -> Vec<u8> {
        let mut l = vec![0; n];
        pairs.iter().for_each(|(s, x)| l[*s] = *x);
        l
    }

    #[test]
    fn a_tree_is_read_from_the_highest_bit() {
        // a: 0, b: 10, c: 110, d: 111
        let mut t = vec![0u16; 1 << 15];
        build(&lengths_of(&[(1, 1), (2, 2), (3, 3), (4, 3)], 8), 15, &mut t).unwrap();
        let word = 0b0_10_110_111_0000000u16.to_le_bytes();
        let mut b = Bits::new(&word);
        assert_eq!((0..4).map(|_| symbol(&mut b, 15, &t).unwrap()).collect::<Vec<_>>(), [1, 2, 3, 4]);
        // more codes than bits can tell
        assert!(build(&lengths_of(&[(1, 1), (2, 1), (3, 1)], 8), 15, &mut t).is_none());
        // an empty one is fine until it is used
        build(&[0; 8], 15, &mut t).unwrap();
        assert!(symbol(&mut Bits::new(&[1, 2, 3, 4]), 15, &t).is_none());
    }

    #[test]
    fn plain_bytes_begin_behind_a_whole_word() {
        let b = [0u8; 16];
        for (bits, from) in [(4, 2), (15, 2), (16, 4), (17, 4), (20, 4), (31, 4), (32, 6)] {
            for ahead in [0, 17, 32] {
                let mut r = Bits::new(&b);
                r.need(ahead);
                (0..bits).for_each(|_| { r.take(1); });
                assert_eq!(r.next_word(), from, "{bits} bits, {ahead} ahead");
            }
        }
        // a whole chunk as it is: the kind (3), all of it (1), three offsets, the bytes
        let bytes: Vec<u8> = (0..CHUNK).map(|i| (i * 7 / 3) as u8 & 0x7F).collect();
        let mut packed = 0b0111_0000_0000_0000u16.to_le_bytes().to_vec();
        packed.extend([1u32, 1, 1].iter().flat_map(|n| n.to_le_bytes()));
        packed.extend(&bytes);
        assert!(chunk(Way::Lzx, &packed, CHUNK, &mut Unpacker::default()) == Some(&bytes[..]));
    }

    #[test]
    fn a_few_bytes_that_say_they_are_terabytes_are_no_image() {
        let mut f = vec![0u8; 208];
        f[..8].copy_from_slice(b"MSWIM\0\0\0");
        f[8..12].copy_from_slice(&208u32.to_le_bytes());
        f[12..16].copy_from_slice(&0x1_0D00u32.to_le_bytes());
        f[16..20].copy_from_slice(&0x4_0002u32.to_le_bytes());
        f[20..24].copy_from_slice(&(CHUNK as u32).to_le_bytes());
        f[40] = 1;
        f[42] = 1;
        let entry = |flags: u64, packed: u64, whole: u64| {
            let mut e = (flags << 56 | packed).to_le_bytes().to_vec();
            e.extend(208u64.to_le_bytes());
            e.extend(whole.to_le_bytes());
            e.extend([1, 0, 1, 0, 0, 0]);
            e.extend([0u8; 20]);
            e
        };
        let to = std::env::temp_dir().join(format!("wm_huge_{}.wim", std::process::id()));
        for e in [entry(PACKED.into(), 40, 1 << 50), entry(0, 40, 1 << 50)] {
            let mut b = f.clone();
            b[48..56].copy_from_slice(&50u64.to_le_bytes());
            b[56..64].copy_from_slice(&208u64.to_le_bytes());
            b[64..72].copy_from_slice(&50u64.to_le_bytes());
            b.extend(e);
            std::fs::write(&to, b).unwrap();
            assert!(whole(&to, &mut |_| true).unwrap_err().is("image_broken"));
        }
        std::fs::remove_file(to).unwrap();
    }

    #[test]
    fn the_slots_are_those_of_the_format() {
        assert_eq!(SLOT[..12].iter().map(|s| s.0).collect::<Vec<_>>(), [0, 1, 2, 3, 4, 6, 8, 12, 16, 24, 32, 48]);
        assert_eq!(SLOT[SLOTS - 1], (24576, 13));
    }

    /// Windows' own packer says whether the unpacker is right.
    #[test]
    fn what_windows_packs_is_unpacked() {
        #[link(name = "ntdll", kind = "raw-dylib")]
        unsafe extern "system" {
            fn RtlGetCompressionWorkSpaceSize(kind: u16, room: *mut u32, piece: *mut u32) -> i32;
            fn RtlCompressBuffer(kind: u16, from: *const u8, n: u32, to: *mut u8, m: u32, chunk: u32, done: *mut u32, room: *mut u8) -> i32;
        }
        const XPRESS_HUFF: u16 = 4;
        let mut text = Vec::new();
        for i in 0..4000u32 {
            text.extend(format!("{} yedek {} ", i * 7919 % 1000, "abcabcabd".repeat((i % 40) as usize)).into_bytes());
        }
        text.extend(std::iter::repeat_n(b'x', 70_000));
        let mut u = Unpacker::default();
        let (mut a, mut p) = (0, 0);
        unsafe { RtlGetCompressionWorkSpaceSize(XPRESS_HUFF, &mut a, &mut p) };
        let mut room = vec![0u8; a.max(p) as usize];
        let mut tried = 0;
        for piece in text.chunks(CHUNK) {
            let (mut to, mut n) = (vec![0u8; CHUNK * 2], 0u32);
            let r = unsafe { RtlCompressBuffer(XPRESS_HUFF, piece.as_ptr(), piece.len() as u32, to.as_mut_ptr(), to.len() as u32, 4096, &mut n, room.as_mut_ptr()) };
            if r == 0 && (n as usize) < piece.len() {
                assert!(chunk(Way::Xpress, &to[..n as usize], piece.len(), &mut u) == Some(piece));
                tried += 1;
                // cut off or changed it is no chunk, or another one; never a crash
                for k in (0..n as usize).step_by(97) {
                    let mut bad = to[..n as usize].to_vec();
                    bad[k] ^= 0x55;
                    let _ = chunk(Way::Xpress, &bad, piece.len(), &mut u);
                    let _ = chunk(Way::Xpress, &to[..k], piece.len(), &mut u);
                    let _ = chunk(Way::Lzx, &bad, piece.len(), &mut u);
                }
            }
        }
        assert!(tried > 3);
    }

    #[test]
    fn calls_go_back_to_what_they_were() {
        let mut b = vec![0u8; 64];
        b[20] = 0xE8;
        b[21..25].copy_from_slice(&1020i32.to_le_bytes());
        b[40] = 0xE8;
        b[41..45].copy_from_slice(&(-5i32).to_le_bytes());
        put_calls_back(&mut b);
        assert_eq!(i32::from_le_bytes(b[21..25].try_into().unwrap()), 1000);
        assert_eq!(i32::from_le_bytes(b[41..45].try_into().unwrap()), 12_000_000 - 5);
    }

    #[test]
    fn what_is_no_image_is_told() {
        let f = std::env::temp_dir().join(format!("wm_check_{}.wim", std::process::id()));
        std::fs::write(&f, vec![0u8; 5000]).unwrap();
        assert!(whole(&f, &mut |_| true).unwrap_err().is("image_broken"));
        std::fs::write(&f, b"MSWIM").unwrap();
        assert!(whole(&f, &mut |_| true).is_err());
        std::fs::remove_file(f).unwrap();
    }
}
