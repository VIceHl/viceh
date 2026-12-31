//! viceh-fast: what the game reads, a second time on a faster disk.
//!
//! The game takes more room than many a fast disk has left, and of all of it a drive through the world reads some seven gigabytes, in small pieces from all
//! over. So those pieces are kept in a folder on whatever disk is good at that, as they come, and are read from there the next time. The game's files stay
//! where they are and are only read. The folder can go at any time: what is missing comes from the game's files again.
//!
//! `VICEH_FAST_FOLDER=<folder>` says where; without it everything is read where the game is. It takes `VICEH_FAST_GB=<number>` at the most (16), and leaves
//! the disk `VICEH_FAST_LEAVES_GB=<number>` free (15), or takes nothing more. The textures that are kept unpacked go there too ([`textures`]): they are large,
//! and on a slow disk they held up everything else.
//!
//! The game's own disk goes first. Where it is a good one, a second disk is no quicker while the game runs, and the slowest frames were a little longer with
//! it. But some disks fall to a tenth of their pace after minutes of many small reads, and others never have more. So the time each small read takes is
//! watched ([`Pace`]): while they are slow, what is on the faster disk comes from there; a few seconds later the game's disk is asked again.
//! `VICEH_FAST_ALWAYS=1`: always from the faster one.
//!
//! Each piece is known by its file's name, size and time, so a new version of the game, or a copy of it elsewhere, never gets the wrong ones. How they lie on
//! the disk, and that each is whole, is the business of [`Store`], which keeps unpacked textures the same way.
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use super::files::File;
use super::saves::free_on_disk;
use super::store::{Key, Store};
use super::viceh_cache;

/// (No format of a texture has this number.)
const AS_STORED: u8 = 0x7F;
const GIB: u64 = 1 << 30;

static FAST: OnceLock<Option<Store>> = OnceLock::new();
/// Pieces that came from there, their bytes, and those that did not.
static COUNTS: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

/// How quick the game's own disk is with small reads.
struct Pace {
    /// Of the last reads, in microseconds: each new one counts for a [`Pace::OF`]th.
    usual: AtomicU64,
    /// Until then it counts as slow, in milliseconds since the start.
    slow_until: AtomicU64,
    /// How often it became slow.
    fell: AtomicU64,
}

impl Pace {
    const OF: u64 = 32;
    /// Slower than this on average is slow. A good disk takes about 1 ms with many reads at a time, one that has fallen 16.
    const SLOW: u64 = 6_000;
    /// What larger reads take says nothing about it.
    const SMALL: usize = 256 << 10;
    /// So long it is left alone then.
    const REST: u64 = 5_000;

    const fn new() -> Pace {
        Pace { usual: AtomicU64::new(0), slow_until: AtomicU64::new(0), fell: AtomicU64::new(0) }
    }

    /// Whether it is slow at `now`.
    fn slow(&self, now: u64) -> bool {
        now < self.slow_until.load(Relaxed)
    }

    /// A read of so many bytes took so many microseconds. (Two threads at once may lose one of them.)
    fn took(&self, now: u64, bytes: usize, micros: u64) {
        if bytes > Self::SMALL {
            return;
        }
        let usual = self.usual.load(Relaxed);
        let usual = usual - usual / Self::OF + micros.min(100_000) / Self::OF;
        if usual < Self::SLOW {
            self.usual.store(usual, Relaxed);
            return;
        }
        // (After its rest a few slow reads are enough to give it another.)
        self.usual.store(Self::SLOW * 3 / 4, Relaxed);
        if !self.slow(now) {
            self.fell.fetch_add(1, Relaxed);
        }
        self.slow_until.store(now + Self::REST, Relaxed);
    }
}

static PACE: Pace = Pace::new();

/// Milliseconds since the first question.
fn now() -> u64 {
    static SINCE: OnceLock<Instant> = OnceLock::new();
    SINCE.get_or_init(Instant::now).elapsed().as_millis() as u64
}

fn always() -> bool {
    static ALWAYS: OnceLock<bool> = OnceLock::new();
    *ALWAYS.get_or_init(|| std::env::var("VICEH_FAST_ALWAYS").is_ok_and(|v| v.trim() == "1"))
}

fn number(name: &str, usual: u64) -> u64 {
    std::env::var(name).ok().and_then(|v| v.trim().parse().ok()).unwrap_or(usual)
}

/// So many bytes it may have in all, with `there` of them written already, on a disk with so many free.
fn most(there: u64, free: u64, asked: u64, leaves: u64) -> u64 {
    asked.min(there + free.saturating_sub(leaves))
}

/// Of so many bytes that are asked for, how many a store in this folder may have.
fn most_in(folder: &Path, asked: u64) -> u64 {
    let there = std::fs::metadata(folder.join("data.bin")).map_or(0, |about| about.len());
    most(there, free_on_disk(folder), asked, number("VICEH_FAST_LEAVES_GB", 15) * GIB)
}

fn wanted() -> Option<PathBuf> {
    std::env::var_os("VICEH_FAST_FOLDER").filter(|f| !f.is_empty()).map(PathBuf::from)
}

/// Where the textures are kept unpacked, and how many bytes of them: on the faster disk, if there is to be one.
pub(super) fn textures(folder: &Path, bytes: u64) -> (PathBuf, u64) {
    let Some(ours) = wanted().map(|fast| fast.join("textures")) else { return (folder.to_owned(), bytes) };
    match std::fs::create_dir_all(&ours) {
        Ok(()) => {
            let bytes = most_in(&ours, bytes);
            (ours, bytes)
        }
        Err(why) => {
            tracing::warn!("viceh-fast: {} cannot be used for textures: {why}", ours.display());
            (folder.to_owned(), bytes)
        }
    }
}

fn open(folder: &Path) -> Option<Store> {
    let opened = std::fs::create_dir_all(folder).and_then(|()| {
        let most = most_in(folder, number("VICEH_FAST_GB", 16) * GIB);
        tracing::info!("viceh-fast: up to {} MiB of what is read are kept in {}", most >> 20, folder.display());
        Store::open(folder, most)
    });
    opened.inspect_err(|why| tracing::warn!("viceh-fast: {} cannot be used, all is read from the game's own files: {why}", folder.display())).ok()
}

/// Opens it, if there is to be one, and begins the thread that writes to it.
pub(super) fn install() -> Result<(), String> {
    viceh_cache::install()?;
    if FAST.set(wanted().and_then(|folder| open(&folder))).is_err() || store().is_none() {
        return Ok(());
    }
    let work = || store().into_iter().for_each(Store::work);
    std::thread::Builder::new().name("viceh-fast".into()).spawn(work).map(drop).map_err(|e| format!("the thread that keeps what is read: {e}"))
}

fn store() -> Option<&'static Store> {
    FAST.get()?.as_ref()
}

fn key(file: &File, at: u64, bytes: usize) -> Key {
    Key::new(file, at, bytes as u32, bytes as u32, AS_STORED)
}

/// Fills `out` with these bytes of the file, if they are there and the game's own disk is slow.
pub(super) fn get(file: &File, at: u64, out: &mut [u8]) -> bool {
    thread_local!(static ROOM: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) });
    let Some(store) = store().filter(|_| always() || PACE.slow(now())) else { return false };
    let got = ROOM.with_borrow_mut(|room| {
        let got = store.get(&key(file, at, out.len()), &file.name, out, room) == Some(out.len());
        // (What only one read in many has needed goes again.)
        if room.capacity() > 16 << 20 {
            *room = Vec::new();
        }
        got
    });
    if got {
        COUNTS[0].fetch_add(1, Relaxed);
        COUNTS[1].fetch_add(out.len() as u64, Relaxed);
    } else {
        COUNTS[2].fetch_add(1, Relaxed);
    }
    got
}

/// These bytes were read from the file, and it took so long.
pub(super) fn keep(file: &File, at: u64, bytes: &[u8], took: Duration) {
    if let Some(store) = store().filter(|_| !bytes.is_empty()) {
        PACE.took(now(), bytes.len(), took.as_micros() as u64);
        let key = key(file, at, bytes.len());
        if !store.knows(&key) {
            store.keep(key, &file.name, bytes);
        }
    }
}

/// For the log.
pub(super) fn line() -> String {
    let [got, bytes, not] = COUNTS.each_ref().map(|n| n.load(Relaxed));
    let streams = viceh_cache::line().map_or_else(String::new, |line| format!("; {line}")) + "; " + &super::viceh_leave::line();
    store().map_or_else(|| "nothing is read from a second disk".into(), |store| format!("from the fast disk {got} reads with {} MiB, {not} were not there; the game's own disk was slow {} times; {}", bytes >> 20, PACE.fell.load(Relaxed), store.line().replace("textures", "pieces"))) + &streams
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_disk_that_falls_gets_a_rest_and_is_asked_again() {
        let pace = Pace::new();
        (0..500).for_each(|n| pace.took(n, 32 << 10, 1_200));
        assert!(!pace.slow(500));
        // One slow read, or a large one that takes its time, is nothing.
        pace.took(501, 32 << 10, 60_000);
        (0..100).for_each(|_| pace.took(502, 8 << 20, 50_000));
        assert!(!pace.slow(502));
        let mut reads = 0;
        while !pace.slow(600) {
            pace.took(600, 32 << 10, 16_000);
            reads += 1;
        }
        assert!((5..40).contains(&reads), "{reads}");
        assert!(pace.slow(600 + Pace::REST - 1) && !pace.slow(600 + Pace::REST));
        // Still slow: known at once. Well again: it stays.
        let later = 600 + Pace::REST;
        (0..8).for_each(|_| pace.took(later, 32 << 10, 16_000));
        assert!(pace.slow(later) && pace.fell.load(Relaxed) == 2);
        (0..200).for_each(|_| pace.took(later + Pace::REST, 32 << 10, 1_000));
        assert!(!pace.slow(later + Pace::REST));
    }

    #[test]
    fn the_disk_keeps_its_room() {
        let g = |n: u64| n * GIB;
        assert_eq!(most(0, g(44), g(16), g(15)), g(16));
        assert_eq!(most(0, g(20), g(16), g(15)), g(5));
        assert_eq!(most(g(10), g(16), g(16), g(15)), g(11), "what is there already counts as its own");
        assert_eq!(most(g(10), g(3), g(16), g(15)), g(10), "nothing more, and nothing goes");
    }
}
