//! viceh-leave: reads from the faster disk that are left alone when it stands still.
//!
//! A cheap disk without memory of its own stops now and then, for half a second and more, and every thread that reads is asleep in it by then: the world
//! came late, and the game stood until the ground was there. What lies on that disk lies in the game's own files too. So a read waits for it for
//! [`LEAVE`] only. Then it is left to itself, with its buffer, and the caller goes to the other disk; and as long as one that was left has not ended,
//! nobody asks this disk at all. No thread more, and none that spins.
//!
//! It goes past Windows' memory of files: only so does it end apart from the call that begins it. The trial `leave-slow`, `VICEH_LEAVE_MS=<number>`.
use std::cell::RefCell;
use std::io;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::*};
use std::sync::{Mutex, OnceLock, PoisonError};

use windows_sys::Win32::Foundation::{CloseHandle, ERROR_IO_PENDING, GENERIC_READ, GetLastError, HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_NO_BUFFERING, FILE_FLAG_OVERLAPPED, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING, ReadFile,
};
use windows_sys::Win32::System::IO::{GetOverlappedResult, OVERLAPPED};
use windows_sys::Win32::System::Threading::{CreateEventW, INFINITE, WaitForSingleObject};

/// Milliseconds. (Usually one of 35 KiB is there within one, nine of ten within 0.7.)
const LEAVE: u32 = 8;
/// Bytes that a disk is given one more millisecond for.
const MORE: usize = 256 << 10;
/// Longer ones are read the usual way.
pub(super) const LONGEST: usize = 4 << 20;
/// What such a read has to begin and end at.
const SECTOR: usize = 4096;

/// A file, opened past Windows' memory.
pub(super) struct Direct(HANDLE);
// SAFETY: a handle that any thread may read through.
unsafe impl Send for Direct {}
// SAFETY: as above.
unsafe impl Sync for Direct {}

/// Why there are no bytes.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Not {
    /// The disk stands still.
    Slow,
    Failed,
}

/// One read: all of it stays where it is until the disk is through with it.
struct Flight {
    place: OVERLAPPED,
    event: HANDLE,
    room: Vec<u8>,
}
// SAFETY: it belongs to whoever has it; what it points at is its own.
unsafe impl Send for Flight {}

impl Flight {
    fn new() -> Option<Box<Flight>> {
        // SAFETY: a new event, which is set by hand and is not yet.
        let event = unsafe { CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()) };
        // SAFETY: a structure of numbers.
        (!event.is_null()).then(|| Box::new(Flight { place: unsafe { std::mem::zeroed() }, event, room: Vec::new() }))
    }
}

/// (Only of one whose read has ended, or never began.)
impl Drop for Flight {
    fn drop(&mut self) {
        // SAFETY: its own event.
        unsafe { CloseHandle(self.event) };
    }
}

/// Those that were left, and how many: while there is one the disk is not asked.
static LEFT: Mutex<Vec<Box<Flight>>> = Mutex::new(Vec::new());
static STILL: AtomicUsize = AtomicUsize::new(0);
/// Since the last line: reads from there, those that were left, those that went elsewhere at once.
static COUNTS: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

/// Whether the disk stands still. Those that have ended meanwhile go.
fn stands() -> bool {
    if STILL.load(Acquire) == 0 {
        return false;
    }
    // (Whoever finds somebody at it takes the disk for standing.)
    let Ok(mut left) = LEFT.try_lock() else { return true };
    // SAFETY: the event of a read that began; it is set when the disk is through.
    left.retain(|flight| unsafe { WaitForSingleObject(flight.event, 0) } != WAIT_OBJECT_0);
    STILL.store(left.len(), Release);
    !left.is_empty()
}

fn patience(bytes: usize) -> u32 {
    static FIRST: OnceLock<u32> = OnceLock::new();
    *FIRST.get_or_init(|| std::env::var("VICEH_LEAVE_MS").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(LEAVE).max(1)) + (bytes / MORE) as u32
}

impl Direct {
    /// `path` ends with a nought.
    pub(super) fn open(path: &[u16]) -> io::Result<Direct> {
        assert_eq!(path.last(), Some(&0));
        let share = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
        // SAFETY: a path that ends.
        let handle = unsafe {
            CreateFileW(path.as_ptr(), GENERIC_READ, share, std::ptr::null(), OPEN_EXISTING, FILE_FLAG_OVERLAPPED | FILE_FLAG_NO_BUFFERING, std::ptr::null_mut())
        };
        if handle == INVALID_HANDLE_VALUE { Err(io::Error::last_os_error()) } else { Ok(Direct(handle)) }
    }

    /// Shows `look` so many bytes from `at` on, if they are there in time.
    pub(super) fn read<T>(&self, at: u64, bytes: usize, look: impl FnOnce(&[u8]) -> T) -> Result<T, Not> {
        // (Under test other tests may hold the disk up: nothing is left there unless a test means it.)
        self.read_within(at, bytes, if cfg!(test) { INFINITE } else { patience(bytes) }, look)
    }

    fn read_within<T>(&self, at: u64, bytes: usize, within: u32, look: impl FnOnce(&[u8]) -> T) -> Result<T, Not> {
        thread_local!(static FLIGHT: RefCell<Option<Box<Flight>>> = const { RefCell::new(None) });
        if stands() {
            COUNTS[2].fetch_add(1, Relaxed);
            return Err(Not::Slow);
        }
        let mut flight = FLIGHT.take().or_else(Flight::new).ok_or(Not::Failed)?;
        let before = (at % SECTOR as u64) as usize;
        let all = (before + bytes).next_multiple_of(SECTOR);
        if flight.room.len() < all + SECTOR {
            flight.room.resize(all + SECTOR, 0);
        }
        let first = flight.room.as_ptr().align_offset(SECTOR);
        let from = at - before as u64;
        let Flight { place, event, room } = &mut *flight;
        // SAFETY: a structure of numbers. No read is under way in it: one that is left takes its flight along.
        *place = unsafe { std::mem::zeroed() };
        place.Anonymous.Anonymous.Offset = from as u32;
        place.Anonymous.Anonymous.OffsetHigh = (from >> 32) as u32;
        place.hEvent = *event;
        let mut n = 0;
        // SAFETY: the file's handle. Bytes and structure lie in the box, and stay there until the read has ended: below, or among those that were left.
        let ended = unsafe {
            if ReadFile(self.0, room[first..first + all].as_mut_ptr(), all as u32, std::ptr::null_mut(), &raw mut *place) == 0 && GetLastError() != ERROR_IO_PENDING {
                FLIGHT.set(Some(flight));
                return Err(Not::Failed);
            }
            WaitForSingleObject(*event, within) == WAIT_OBJECT_0
        };
        if !ended {
            COUNTS[1].fetch_add(1, Relaxed);
            let mut left = LEFT.lock().unwrap_or_else(PoisonError::into_inner);
            left.push(flight);
            STILL.store(left.len(), Release);
            return Err(Not::Slow);
        }
        // SAFETY: as above; it has ended.
        let right = unsafe { GetOverlappedResult(self.0, &raw const *place, &mut n, 0) } != 0;
        let found = (right && n as usize >= before + bytes).then(|| look(&room[first + before..first + before + bytes]));
        // (What only one read in many has needed goes again.)
        if room.len() > 1 << 20 {
            *room = Vec::new();
        }
        FLIGHT.set(Some(flight));
        COUNTS[0].fetch_add(1, Relaxed);
        found.ok_or(Not::Failed)
    }
}

impl Drop for Direct {
    fn drop(&mut self) {
        // (Reads that were left end by themselves; Windows keeps the file for them.)
        // SAFETY: its own handle.
        unsafe { CloseHandle(self.0) };
    }
}

/// For the log.
pub(super) fn line() -> String {
    let [read, left, elsewhere] = COUNTS.each_ref().map(|n| n.swap(0, Relaxed));
    format!("viceh-leave: {read} reads past Windows' memory, {left} left after {} ms, {elsewhere} went to the other disk at once, {} still out", patience(0), STILL.load(Relaxed))
}

/// For tests that read from a [`Direct`], or let the disk stand: the state above is one for all, so they go one after the other.
#[cfg(test)]
pub(super) fn alone() -> std::sync::MutexGuard<'static, ()> {
    static ALONE: Mutex<()> = Mutex::new(());
    ALONE.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::ffi::OsStrExt;

    fn file(name: &str, bytes: &[u8]) -> (std::path::PathBuf, Direct) {
        let path = std::env::temp_dir().join(format!("viceh-leave-{}-{name}", std::process::id()));
        std::fs::write(&path, bytes).expect("a temporary file");
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        let direct = Direct::open(&wide).expect("it is there");
        (path, direct)
    }

    /// (One after the other: the disk that stands is the same for all.)
    #[test]
    fn bytes_are_the_files_and_a_disk_that_stands_is_left_alone() {
        let _alone = alone();
        let says: Vec<u8> = (0..100_000u32).map(|n| (n * 31 % 251) as u8).collect();
        let (path, direct) = file("bytes", &says);
        for (at, bytes) in [(0, 1), (4095, 2), (4096, 4096), (12_345, 35_000), (99_999, 1), (0, 100_000)] {
            assert_eq!(direct.read_within(at as u64, bytes, INFINITE, |b| b == &says[at..at + bytes]), Ok(true), "{bytes} from {at}");
        }
        assert_eq!(direct.read_within(99_999, 2, INFINITE, |_| ()), Err(Not::Failed), "past its end");
        // One that never ends, as a disk that stands: a flight whose event nobody sets.
        let stuck = Flight::new().expect("an event");
        let event = stuck.event;
        LEFT.lock().unwrap().push(stuck);
        STILL.store(1, Release);
        assert_eq!(direct.read_within(0, 10, INFINITE, |_| ()), Err(Not::Slow), "nobody asks a disk that stands");
        // SAFETY: the event of the flight above, which is still among those left.
        unsafe { windows_sys::Win32::System::Threading::SetEvent(event) };
        assert_eq!(direct.read_within(0, 10, INFINITE, |b| b == &says[..10]), Ok(true), "it is asked again once that has ended");
        assert_eq!((STILL.load(Acquire), LEFT.lock().unwrap().len()), (0, 0));
        // With no patience at all reads are left under way, by many threads at once; none of them harms what comes after.
        std::thread::scope(|scope| {
            for t in 0..8usize {
                let (direct, says) = (&direct, &says);
                scope.spawn(move || {
                    for i in 0..300usize {
                        let at = (t * 7919 + i * 4099) % 60_000;
                        match direct.read_within(at as u64, 30_000, 0, |b| b == &says[at..at + 30_000]) {
                            Ok(right) => assert!(right, "thread {t}, read {i}"),
                            Err(why) => assert_eq!(why, Not::Slow),
                        }
                    }
                });
            }
        });
        while stands() {
            std::thread::yield_now();
        }
        assert_eq!(direct.read_within(5, 50_000, INFINITE, |b| b == &says[5..50_005]), Ok(true));
        drop(direct);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn a_long_one_has_more_time() {
        assert_eq!([patience(35 << 10), patience(1 << 20)], [LEAVE, LEAVE + 4]);
    }
}
