//! What packed streams unpack to, kept on a fast disk from one run of the game to the next: unpacking them again takes a processor the frame wants,
//! reading them unpacked hardly any.
//!
//! In one folder, segments of [`SEGMENT`] bytes: `<number>.seg` has the entries one behind the other, the file's name and then the bytes, packed with
//! LZ4 where that saves a tenth. `<number>.idx` has an entry of a fixed size for each: the key, where it begins, three lengths, a sum over the packed
//! bytes and one over itself. It is written behind the data, so whatever the program was doing when it ended, an entry is whole or it is none.
//! `used.bin` says how often each was used and in which run last; it is written beside and then put in place.
//!
//! When there is no more room the segment used least goes, and what of it is used again and again is written into the newest one first. A thread that
//! still reads from it goes on: Windows keeps a deleted file until its last handle is closed, and numbers are not used twice.
//!
//! No lock is held while the disk is read or while anything is unpacked.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::fs::OpenOptions;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::{FileExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, RwLock, RwLockReadGuard, RwLockWriteGuard};
use std::time::{Duration, Instant};

use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};
use zlib_rs::crc32::crc32;

use super::Patience;
use super::files::File;
use super::saves::free_on_disk;
use super::store::Key;

const GIB: u64 = 1 << 30;
const SEGMENT: u64 = 256 << 20;
/// Shorter ones are unpacked sooner than a disk answers.
const WORTH: usize = 16 << 10;
/// So many bytes may wait to be written. What is more is not kept.
const WAITING: usize = 64 << 20;
/// How each index begins.
const MARK: &[u8; 16] = b"viceh streams 1\0";
const USED_MARK: &[u8; 16] = b"viceh used 1\0\0\0\0";
const KEY: usize = 48;
/// The key, where it begins, the lengths of name, packed and unpacked, the sum of the packed, the entry's own.
const ENTRY: usize = KEY + 8 + 5 * 4;
/// A key, how often, in how many runs, the last of them.
const USE: usize = KEY + 3 * 4;
/// So often used, or in two runs, and it is taken along when its segment goes.
const OFTEN: u32 = 4;
/// Not used in so many runs: it goes with its segment whatever it was before.
const FORGOTTEN: u32 = 8;
/// How often what is used is written down while the game runs.
const SAVED_EVERY: Duration = Duration::from_secs(60);

/// How much it may take.
#[derive(Clone, Copy)]
struct Limits {
    most: u64,
    segment: u64,
    /// So much of the disk stays free.
    leaves: u64,
}

/// Where an entry lies.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Place {
    segment: u32,
    at: u64,
    name: u32,
    packed: u32,
    raw: u32,
    sum: u32,
}

impl Place {
    fn all(&self) -> usize {
        self.name as usize + self.packed as usize
    }

    fn entry(&self, key: &Key) -> [u8; ENTRY] {
        let mut entry = [0; ENTRY];
        entry[..KEY].copy_from_slice(&key.0);
        entry[KEY..KEY + 8].copy_from_slice(&self.at.to_le_bytes());
        for (place, word) in entry[KEY + 8..].chunks_exact_mut(4).zip([self.name, self.packed, self.raw, self.sum]) {
            place.copy_from_slice(&word.to_le_bytes());
        }
        let sum = crc32(0, &entry[..ENTRY - 4]);
        entry[ENTRY - 4..].copy_from_slice(&sum.to_le_bytes());
        entry
    }

    /// Nothing: this is no whole entry.
    fn of(segment: u32, entry: &[u8]) -> Option<(Key, Place)> {
        if crc32(0, &entry[..ENTRY - 4]) != word(entry, ENTRY - 4) {
            return None;
        }
        let at = u64::from(word(entry, KEY)) | u64::from(word(entry, KEY + 4)) << 32;
        let place = Place { segment, at, name: word(entry, KEY + 8), packed: word(entry, KEY + 12), raw: word(entry, KEY + 16), sum: word(entry, KEY + 20) };
        Some((Key(entry[..KEY].try_into().ok()?), place))
    }
}

fn word(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap_or_default())
}

struct Entry {
    place: Place,
    hits: AtomicU32,
    runs: AtomicU32,
    last: AtomicU32,
}

impl Entry {
    fn new(place: Place, hits: u32, runs: u32, last: u32) -> Entry {
        Entry { place, hits: hits.into(), runs: runs.into(), last: last.into() }
    }

    fn used(&self, run: u32) {
        self.hits.fetch_add(1, Relaxed);
        if self.last.swap(run, Relaxed) != run {
            self.runs.fetch_add(1, Relaxed);
        }
    }

    /// What it counts for its segment: half as much for each run it was not used in.
    fn worth(&self, run: u32) -> u64 {
        u64::from(self.hits.load(Relaxed)) >> run.saturating_sub(self.last.load(Relaxed)).min(31)
    }

    fn taken_along(&self, run: u32) -> bool {
        run.saturating_sub(self.last.load(Relaxed)) < FORGOTTEN && (self.runs.load(Relaxed) > 1 || self.hits.load(Relaxed) >= OFTEN)
    }
}

/// The entries, and each segment's data for reading.
#[derive(Default)]
struct Known {
    entries: HashMap<Key, Entry>,
    segments: BTreeMap<u32, Arc<File>>,
}

/// The newest segment, and where its two files end.
struct Newest {
    number: u32,
    data: std::fs::File,
    index: std::fs::File,
    ends: [u64; 2],
}

/// What only the one that writes touches.
struct Writing {
    newest: Option<Newest>,
    /// The bytes of each segment's two files.
    sizes: BTreeMap<u32, u64>,
    next: u32,
}

/// One to be written.
struct New {
    key: Key,
    name: Box<str>,
    bytes: Vec<u8>,
}

#[derive(Default)]
struct Queue {
    new: VecDeque<New>,
    bytes: usize,
}

struct Cache {
    folder: PathBuf,
    limits: Limits,
    run: u32,
    known: RwLock<Known>,
    writing: Mutex<Writing>,
    queue: Mutex<Queue>,
    more: Condvar,
    saving: Mutex<()>,
    /// Writing failed: nothing more is taken.
    stopped: AtomicBool,
    hits: AtomicU64,
    misses: AtomicU64,
    let_go: AtomicU64,
    /// Held open, shared with nobody: one program writes to a folder.
    _alone: std::fs::File,
}

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(|e| e.into_inner())
}

fn read<T>(what: &RwLock<T>) -> RwLockReadGuard<'_, T> {
    what.read().unwrap_or_else(|e| e.into_inner())
}

fn write<T>(what: &RwLock<T>) -> RwLockWriteGuard<'_, T> {
    what.write().unwrap_or_else(|e| e.into_inner())
}

fn write_at(file: &std::fs::File, mut bytes: &[u8], mut at: u64) -> io::Result<()> {
    while !bytes.is_empty() {
        match file.seek_write(bytes, at)? {
            0 => return Err(io::ErrorKind::WriteZero.into()),
            n => {
                bytes = &bytes[n..];
                at += n as u64;
            }
        }
    }
    Ok(())
}

fn path(folder: &Path, number: u32, kind: &str) -> PathBuf {
    folder.join(format!("{number:08}.{kind}"))
}

fn opened(folder: &Path, number: u32, kind: &str) -> io::Result<std::fs::File> {
    // (Others may read it and may delete it.)
    const SHARE: u32 = 1 | 4;
    Patience::of(Duration::from_secs(2)).with(|| OpenOptions::new().read(true).write(true).create(true).truncate(false).share_mode(SHARE).open(path(folder, number, kind)))
}

fn reader(folder: &Path, number: u32) -> io::Result<Arc<File>> {
    let name: Vec<u16> = path(folder, number, "seg").as_os_str().encode_wide().chain([0]).collect();
    File::open(&name, "").map(Arc::new)
}

fn remove(folder: &Path, number: u32) {
    // (The index first: data without one is thrown away at the next start.)
    for kind in ["idx", "seg"] {
        if let Err(why) = std::fs::remove_file(path(folder, number, kind))
            && why.kind() != io::ErrorKind::NotFound
        {
            tracing::warn!("viceh-cache: segment {number} cannot be removed: {why}");
        }
    }
}

/// What `used.bin` says: its run, and for each key how often, in how many runs, and the last.
fn used_before(folder: &Path) -> (u32, HashMap<Key, [u32; 3]>) {
    let none = (0, HashMap::new());
    let Ok(all) = std::fs::read(folder.join("used.bin")) else { return none };
    let Some(end) = all.len().checked_sub(4).filter(|&end| end >= 20) else { return none };
    if all[..16] != USED_MARK[..] || crc32(0, &all[..end]) != word(&all, end) {
        return none;
    }
    let uses = all[20..end].chunks_exact(USE).filter_map(|one| Some((Key(one[..KEY].try_into().ok()?), [word(one, KEY), word(one, KEY + 4), word(one, KEY + 8)])));
    (word(&all, 16), uses.collect())
}

impl Cache {
    fn open(folder: &Path, limits: Limits) -> io::Result<Cache> {
        std::fs::create_dir_all(folder)?;
        let alone = OpenOptions::new().write(true).create(true).truncate(false).share_mode(0).open(folder.join("alone"))?;
        let (before, used) = used_before(folder);
        let run = before.wrapping_add(1);
        let numbers: std::collections::BTreeSet<u32> = std::fs::read_dir(folder)?
            .filter_map(|e| Some(e.ok()?.path()))
            .filter(|p| p.extension().is_some_and(|x| x == "seg" || x == "idx"))
            .filter_map(|p| p.file_stem()?.to_str()?.parse().ok())
            .collect();
        let mut known = Known::default();
        let mut writing = Writing { newest: None, sizes: BTreeMap::new(), next: numbers.last().map_or(0, |n| n + 1) };
        let mut last = None;
        // (In their order: a later entry of a key was written because the earlier one went or was wrong.)
        for number in numbers {
            let there = std::fs::metadata(path(folder, number, "seg")).map_or(0, |about| about.len());
            let index = std::fs::read(path(folder, number, "idx")).unwrap_or_default();
            if there == 0 || !index.starts_with(MARK) {
                remove(folder, number);
                continue;
            }
            let Ok(data) = reader(folder, number) else { continue };
            let mut end = 0;
            for (key, place) in index[MARK.len()..].chunks_exact(ENTRY).filter_map(|entry| Place::of(number, entry)) {
                let to = place.at.saturating_add(place.all() as u64);
                if to <= there {
                    let [hits, runs, last] = used.get(&key).copied().unwrap_or([1, 1, before]);
                    known.entries.insert(key, Entry::new(place, hits, runs, last));
                    end = end.max(to);
                }
            }
            let whole = MARK.len() + (index.len() - MARK.len()) / ENTRY * ENTRY;
            known.segments.insert(number, data);
            writing.sizes.insert(number, there + index.len() as u64);
            last = Some((number, [end, whole as u64]));
        }
        // The newest goes on, if it has room: what the last run did not finish is cut off.
        if let Some((number, ends)) = last.filter(|(_, ends)| ends[0] < limits.segment) {
            let (data, index) = (opened(folder, number, "seg")?, opened(folder, number, "idx")?);
            // (A file somebody has open for reading can be cut as long as nothing of it is mapped.)
            data.set_len(ends[0])?;
            index.set_len(ends[1])?;
            writing.sizes.insert(number, ends[0] + ends[1]);
            writing.newest = Some(Newest { number, data, index, ends });
        }
        Ok(Cache {
            folder: folder.to_owned(),
            limits,
            run,
            known: RwLock::new(known),
            writing: Mutex::new(writing),
            queue: Mutex::default(),
            more: Condvar::new(),
            saving: Mutex::new(()),
            stopped: AtomicBool::new(false),
            hits: AtomicU64::new(0),
            misses: AtomicU64::new(0),
            let_go: AtomicU64::new(0),
            _alone: alone,
        })
    }

    /// Unpacks what was kept for `key` to the beginning of `out`, and says how far.
    fn get(&self, key: &Key, name: &str, out: &mut [u8], room: &mut Vec<u8>) -> Option<usize> {
        let found = {
            let known = read(&self.known);
            known.entries.get(key).and_then(|entry| {
                entry.used(self.run);
                Some((entry.place, known.segments.get(&entry.place.segment)?.clone()))
            })
        };
        let Some((place, data)) = found else {
            self.misses.fetch_add(1, Relaxed);
            return None;
        };
        let got = fetched(&place, &data, name, out, room);
        if got.is_none() {
            // Wrong: it goes, is read from the game's own file, and is kept anew.
            let mut known = write(&self.known);
            if known.entries.get(key).is_some_and(|entry| entry.place == place) {
                known.entries.remove(key);
            }
            self.misses.fetch_add(1, Relaxed);
        } else {
            self.hits.fetch_add(1, Relaxed);
        }
        got
    }

    /// Keeps these for the next time, if there is time to write them.
    fn keep(&self, key: Key, name: &str, bytes: &[u8]) {
        if self.stopped.load(Relaxed) || read(&self.known).entries.contains_key(&key) {
            return;
        }
        {
            let mut queue = lock(&self.queue);
            if queue.bytes + bytes.len() > WAITING {
                return;
            }
            queue.bytes += bytes.len();
        }
        let new = New { key, name: name.into(), bytes: bytes.to_vec() };
        lock(&self.queue).new.push_back(new);
        self.more.notify_one();
    }

    /// Writes what is to be kept, and now and then what was used: what one thread does.
    fn work(&self) {
        let mut saved = Instant::now();
        let mut room = Vec::new();
        self.save();
        loop {
            let next = {
                let mut queue = lock(&self.queue);
                if queue.new.is_empty() {
                    queue = self.more.wait_timeout(queue, SAVED_EVERY).unwrap_or_else(|e| e.into_inner()).0;
                }
                queue.new.pop_front()
            };
            if let Some(new) = next {
                let written = self.write(&new, &mut room);
                lock(&self.queue).bytes -= new.bytes.len();
                if let Err(why) = written {
                    tracing::warn!("viceh-cache: nothing more is kept: {why}");
                    self.stopped.store(true, Relaxed);
                    return;
                }
            }
            if saved.elapsed() >= SAVED_EVERY {
                self.save();
                saved = Instant::now();
            }
        }
    }

    /// Packs one and puts it into the newest segment, if there is room or room can be made.
    fn write(&self, new: &New, room: &mut Vec<u8>) -> io::Result<()> {
        if read(&self.known).entries.contains_key(&new.key) {
            return Ok(());
        }
        let raw = new.bytes.len();
        room.resize(lz4_flex::block::get_maximum_output_size(raw), 0);
        let packed = match lz4_flex::block::compress_into(&new.bytes, room) {
            Ok(n) if n < raw && n <= raw - raw / 10 => &room[..n],
            _ => &new.bytes[..],
        };
        let mut writing = lock(&self.writing);
        let need = (new.name.len() + packed.len() + ENTRY + MARK.len()) as u64;
        if need > self.limits.segment || !self.make_room(&mut writing, need)? {
            return Ok(());
        }
        self.append(&mut writing, new.key, new.name.as_bytes(), packed, raw as u32, (1, 1, self.run))
    }

    /// Whether `need` bytes more may be taken. Segments go for it: as many as the limit asks, and one for the disk's sake, which then grows no
    /// further if that was not enough.
    fn make_room(&self, writing: &mut Writing, need: u64) -> io::Result<bool> {
        let free = || free_on_disk(&self.folder);
        let mut for_the_disk = false;
        loop {
            let there: u64 = writing.sizes.values().sum();
            let full = there + need > self.limits.most;
            let tight = free() < self.limits.leaves.saturating_add(need);
            if !full && !tight {
                return Ok(true);
            }
            if !full && for_the_disk {
                return Ok(false);
            }
            for_the_disk |= tight;
            if !self.let_one_go(writing)? {
                return Ok(false);
            }
        }
    }

    /// The segment used least goes; what of it is used again and again is written anew, up to a quarter of a segment.
    fn let_one_go(&self, writing: &mut Writing) -> io::Result<bool> {
        let newest = writing.newest.as_ref().map(|newest| newest.number);
        let (number, data, mut along) = {
            let known = read(&self.known);
            let mut worth: BTreeMap<u32, u64> = writing.sizes.keys().filter(|&&n| Some(n) != newest).map(|&n| (n, 0)).collect();
            for entry in known.entries.values() {
                if let Some(sum) = worth.get_mut(&entry.place.segment) {
                    *sum += entry.worth(self.run);
                }
            }
            // (Of equals the oldest.)
            let Some((&number, _)) = worth.iter().min_by_key(|&(&number, &sum)| (sum, number)) else { return Ok(false) };
            let along: Vec<_> = known
                .entries
                .iter()
                .filter(|(_, entry)| entry.place.segment == number && entry.taken_along(self.run))
                .map(|(&key, entry)| (entry.worth(self.run), key, entry.place, [entry.hits.load(Relaxed), entry.runs.load(Relaxed), entry.last.load(Relaxed)]))
                .collect();
            (number, known.segments.get(&number).cloned(), along)
        };
        along.sort_unstable_by_key(|one| std::cmp::Reverse(one.0));
        let mut share = self.limits.segment / 4;
        along.retain(|one| {
            let fits = one.2.all() as u64 <= share;
            share -= if fits { one.2.all() as u64 } else { 0 };
            fits
        });
        // Read before it goes, written after: the room is there then.
        let along: Vec<_> = along
            .into_iter()
            .filter_map(|(_, key, place, uses)| {
                let mut bytes = vec![0; place.all()];
                data.as_ref()?.read(place.at, &mut bytes).ok()?;
                (crc32(0, &bytes[place.name as usize..]) == place.sum).then_some((key, place, uses, bytes))
            })
            .collect();
        {
            let mut known = write(&self.known);
            known.entries.retain(|_, entry| entry.place.segment != number);
            known.segments.remove(&number);
        }
        drop(data);
        writing.sizes.remove(&number);
        remove(&self.folder, number);
        self.let_go.fetch_add(1, Relaxed);
        for (key, place, [hits, runs, last], bytes) in along {
            let (name, packed) = bytes.split_at(place.name as usize);
            // (Half as often: it has to go on being used to be taken along once more.)
            self.append(writing, key, name, packed, place.raw, (hits / 2, runs, last))?;
        }
        Ok(true)
    }

    fn append(&self, writing: &mut Writing, key: Key, name: &[u8], packed: &[u8], raw: u32, (hits, runs, last): (u32, u32, u32)) -> io::Result<()> {
        let need = (name.len() + packed.len()) as u64;
        if writing.newest.as_ref().is_none_or(|newest| newest.ends[0] + need > self.limits.segment) {
            let number = writing.next;
            writing.next += 1;
            let (data, index) = (opened(&self.folder, number, "seg")?, opened(&self.folder, number, "idx")?);
            write_at(&index, MARK, 0)?;
            write(&self.known).segments.insert(number, reader(&self.folder, number)?);
            writing.newest = Some(Newest { number, data, index, ends: [0, MARK.len() as u64] });
        }
        let Some(newest) = writing.newest.as_mut() else { return Ok(()) };
        let place = Place { segment: newest.number, at: newest.ends[0], name: name.len() as u32, packed: packed.len() as u32, raw, sum: crc32(0, packed) };
        write_at(&newest.data, &[name, packed].concat(), place.at)?;
        write_at(&newest.index, &place.entry(&key), newest.ends[1])?;
        newest.ends = [place.at + need, newest.ends[1] + ENTRY as u64];
        writing.sizes.insert(newest.number, newest.ends[0] + newest.ends[1]);
        write(&self.known).entries.insert(key, Entry::new(place, hits, runs, last));
        Ok(())
    }

    /// Writes down what was used.
    fn save(&self) {
        let _one = lock(&self.saving);
        let mut all = [&USED_MARK[..], &self.run.to_le_bytes()].concat();
        for (key, entry) in &read(&self.known).entries {
            all.extend_from_slice(&key.0);
            for n in [&entry.hits, &entry.runs, &entry.last] {
                all.extend_from_slice(&n.load(Relaxed).to_le_bytes());
            }
        }
        let sum = crc32(0, &all);
        all.extend_from_slice(&sum.to_le_bytes());
        let (beside, place) = (self.folder.join("used.new"), self.folder.join("used.bin"));
        if let Err(why) = std::fs::write(&beside, all).and_then(|()| std::fs::rename(&beside, &place)) {
            tracing::warn!("viceh-cache: what was used cannot be written down: {why}");
        }
    }

    fn line(&self) -> String {
        let (entries, packed, raw) = {
            let known = read(&self.known);
            let sums = known.entries.values().fold((0u64, 0u64), |sum, e| (sum.0 + u64::from(e.place.packed), sum.1 + u64::from(e.place.raw)));
            (known.entries.len(), sums.0, sums.1)
        };
        format!(
            "{entries} streams kept, {} MiB for {} MiB unpacked, {} hits, {} misses, {} segments let go",
            packed >> 20,
            raw >> 20,
            self.hits.load(Relaxed),
            self.misses.load(Relaxed),
            self.let_go.load(Relaxed)
        )
    }
}

/// Reads an entry and unpacks it to the beginning of `out`. Nothing: it is not what it should be.
fn fetched(place: &Place, data: &File, name: &str, out: &mut [u8], room: &mut Vec<u8>) -> Option<usize> {
    let (raw, all, names) = (place.raw as usize, place.all(), place.name as usize);
    if raw > out.len() || names != name.len() {
        return None;
    }
    if room.len() < all {
        room.resize(all, 0);
    }
    let there = &mut room[..all];
    data.read(place.at, there).ok()?;
    let (found, packed) = there.split_at(names);
    if found != name.as_bytes() || crc32(0, packed) != place.sum {
        return None;
    }
    if packed.len() == raw {
        out[..raw].copy_from_slice(packed);
        return Some(raw);
    }
    (lz4_flex::block::decompress_into(packed, &mut out[..raw]).ok()? == raw).then_some(raw)
}

static CACHE: OnceLock<Cache> = OnceLock::new();

fn number(name: &str, usual: u64) -> u64 {
    std::env::var(name).ok().and_then(|v| v.trim().parse().ok()).unwrap_or(usual)
}

fn folder_of(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).filter(|f| !f.is_empty()).map(PathBuf::from)
}

/// The two files the streams were kept in before, in the usual folder: they are of no use to anybody now.
fn clear_the_old(folder: &Path) {
    for name in ["data.bin", "index.bin"] {
        let old = folder.join(name);
        let mut start = [0; 13];
        let ours = std::fs::File::open(&old).is_ok_and(|file| matches!(file.seek_read(&mut start, 0), Ok(13)) && &start == b"larp dstorage");
        if ours && let Err(why) = std::fs::remove_file(&old) {
            tracing::warn!("viceh-cache: {} is of no use now and cannot be removed: {why}", old.display());
        }
    }
}

/// `VICEH_STREAM_FOLDER=<folder>`, else `streams` in `VICEH_FAST_FOLDER`; `VICEH_FAST_STREAMS_GB=<number>` at the most (8; 0: none), and
/// `VICEH_FAST_LEAVES_GB=<number>` of the disk stays free (15).
pub(super) fn install() -> Result<(), String> {
    let most = number("VICEH_FAST_STREAMS_GB", 8).saturating_mul(GIB);
    let usual = folder_of("VICEH_FAST_FOLDER").map(|fast| fast.join("streams"));
    let Some(folder) = folder_of("VICEH_STREAM_FOLDER").or_else(|| usual.clone()).filter(|_| most != 0) else { return Ok(()) };
    if usual.as_ref() == Some(&folder) {
        clear_the_old(&folder);
    }
    let limits = Limits { most, segment: SEGMENT.min(most / 4), leaves: number("VICEH_FAST_LEAVES_GB", 15).saturating_mul(GIB) };
    let cache = match Cache::open(&folder, limits) {
        Ok(cache) => cache,
        Err(why) => {
            tracing::warn!("viceh-cache: {} cannot be used, streams are unpacked each time: {why}", folder.display());
            return Ok(());
        }
    };
    tracing::info!("viceh-cache: up to {} MiB in {}; {}", most >> 20, folder.display(), cache.line());
    if CACHE.set(cache).is_err() {
        return Ok(());
    }
    let work = || {
        // SAFETY: the calling thread's own.
        let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) };
        CACHE.get().into_iter().for_each(Cache::work);
    };
    std::thread::Builder::new().name("viceh-cache".into()).spawn(work).map(drop).map_err(|e| format!("the thread that keeps unpacked streams: {e}"))
}

/// Fills `out` from its beginning on with what `stored` bytes of the file at `at` unpack to, if it is there, and says how far.
pub(super) fn unpacked(file: &File, at: u64, stored: u32, out: &mut [u8], room: &mut Vec<u8>) -> Option<usize> {
    let cache = CACHE.get().filter(|_| out.len() >= WORTH)?;
    cache.get(&Key::new(file, at, stored, out.len() as u32, UNPACKED), &file.name, out, room)
}

/// They unpacked to `bytes`, in a place of `place` bytes.
pub(super) fn keep_unpacked(file: &File, at: u64, stored: u32, place: u32, bytes: &[u8]) {
    let Some(cache) = CACHE.get().filter(|_| place as usize >= WORTH && !bytes.is_empty()) else { return };
    cache.keep(Key::new(file, at, stored, place, UNPACKED), &file.name, bytes);
}

/// (No format of a texture has this number.)
const UNPACKED: u8 = 0x7E;

/// At the end of the game.
pub(super) fn save() {
    if let Some(cache) = CACHE.get() {
        cache.save();
    }
}

/// For the log.
pub(super) fn line() -> Option<String> {
    CACHE.get().map(Cache::line)
}

#[cfg(test)]
#[path = "viceh_cache_tests.rs"]
mod tests;
