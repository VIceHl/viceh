//! viceh-reads: which textures the card copies into the title's memory with every frame ([`super::textures::InPlace`]) its processor really reads.
//!
//! For the developer only, `VICEH_WHO_READS=1`. The pages such a copy fills are closed to the processor (the card writes them all the same). Whoever
//! touches one is written down with the place in the engine it came from, and the pages are open for the next [`REST`] copies. Every so many copies the
//! log has all of them, with how often each was copied and touched. Costs frames whenever something is touched: never measure with it.
use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering::*};
use std::sync::{Mutex, OnceLock, PoisonError};

use windows_sys::Win32::Foundation::EXCEPTION_ACCESS_VIOLATION;
use windows_sys::Win32::System::Diagnostics::Debug::{AddVectoredExceptionHandler, EXCEPTION_CONTINUE_EXECUTION, EXCEPTION_CONTINUE_SEARCH, EXCEPTION_POINTERS};
use windows_sys::Win32::System::Memory::{PAGE_NOACCESS, PAGE_READWRITE, VirtualProtect};

const PLACES: usize = 512;
const REST: u32 = 60;
const TOLD: u64 = 30_000;
const PAGE: usize = 4096;

/// Pages with a texture's rows. The handler reads it without a lock.
struct Place {
    first: AtomicUsize,
    /// 0: open; 1: closed.
    closed: AtomicU32,
    bytes: AtomicUsize,
    copies: AtomicU32,
    /// Copies until the pages are closed again.
    rest: AtomicU32,
    reads: AtomicU32,
    writes: AtomicU32,
    /// The last three places that touched it.
    by: [AtomicUsize; 3],
}

static ALL: [Place; PLACES] = [const {
    Place {
        first: AtomicUsize::new(0),
        closed: AtomicU32::new(0),
        bytes: AtomicUsize::new(0),
        copies: AtomicU32::new(0),
        rest: AtomicU32::new(0),
        reads: AtomicU32::new(0),
        writes: AtomicU32::new(0),
        by: [const { AtomicUsize::new(0) }; 3],
    }
}; PLACES];
static NAMES: Mutex<Vec<(usize, String, u64)>> = Mutex::new(Vec::new());
static COPIES: AtomicU64 = AtomicU64::new(0);
static REFUSED: AtomicU64 = AtomicU64::new(0);

pub(super) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("VICEH_WHO_READS").is_ok_and(|v| v.trim() == "1");
        if on {
            // SAFETY: a handler that is there for good.
            unsafe { AddVectoredExceptionHandler(1, Some(touched)) };
        }
        on
    })
}

/// The whole pages inside of it: what lies beside a texture is nobody's business.
fn pages(address: usize, bytes: usize) -> (usize, usize) {
    let first = address.next_multiple_of(PAGE);
    (first, ((address + bytes) / PAGE * PAGE).saturating_sub(first))
}

fn protect(first: usize, bytes: usize, how: u32) -> bool {
    let mut before = 0;
    // SAFETY: committed memory of the title's; whoever is shut out comes to `touched`.
    unsafe { VirtualProtect(first as *const _, bytes, how, &mut before) != 0 }
}

/// A copy into these bytes was recorded.
pub(super) fn copied(address: u64, bytes: u64, name: impl FnOnce() -> String) {
    let (first, len) = pages(address as usize, bytes as usize);
    if len == 0 {
        return;
    }
    let place = {
        let mut names = NAMES.lock().unwrap_or_else(PoisonError::into_inner);
        match names.iter().position(|n| n.0 == first) {
            Some(i) => &ALL[i],
            None if names.len() < PLACES => {
                names.push((first, name(), bytes));
                let place = &ALL[names.len() - 1];
                place.bytes.store(len, Relaxed);
                place.first.store(first, Release);
                place
            }
            None => return,
        }
    };
    place.copies.fetch_add(1, Relaxed);
    if place.rest.fetch_update(Relaxed, Relaxed, |r| r.checked_sub(1)).is_err() && place.closed.swap(1, AcqRel) == 0 && !protect(first, len, PAGE_NOACCESS) {
        place.closed.store(0, Release);
        place.rest.store(100_000, Relaxed);
        // SAFETY: a plain question.
        let why = unsafe { windows_sys::Win32::Foundation::GetLastError() };
        if REFUSED.fetch_add(1, Relaxed) < 4 {
            let one = protect(first, PAGE, PAGE_NOACCESS);
            if one {
                protect(first, PAGE, PAGE_READWRITE);
            }
            tracing::warn!("viceh-reads: {len} bytes at {first:#x} cannot be closed: error {why}; its first page alone {}", if one { "can" } else { "cannot either" });
        }
    }
    if COPIES.fetch_add(1, Relaxed) % TOLD == TOLD - 1 {
        tell();
    }
}

/// The engine gave the texture up: its memory is anybody's.
pub(super) fn over(address: u64, bytes: u64) {
    let (first, len) = pages(address as usize, bytes as usize);
    if let Some(place) = ALL.iter().find(|p| len != 0 && p.first.load(Acquire) == first) {
        protect(first, len, PAGE_READWRITE);
        place.closed.store(0, Release);
        place.rest.store(REST, Relaxed);
    }
}

unsafe extern "system" fn touched(info: *mut EXCEPTION_POINTERS) -> i32 {
    // SAFETY: what Windows hands to a handler.
    let record = unsafe { &*(*info).ExceptionRecord };
    if record.ExceptionCode != EXCEPTION_ACCESS_VIOLATION {
        return EXCEPTION_CONTINUE_SEARCH;
    }
    let (write, at) = (record.ExceptionInformation[0] == 1, record.ExceptionInformation[1]);
    let Some(place) = ALL.iter().find(|p| at.wrapping_sub(p.first.load(Acquire)) < p.bytes.load(Relaxed) && p.first.load(Relaxed) != 0) else {
        return EXCEPTION_CONTINUE_SEARCH;
    };
    if !protect(place.first.load(Relaxed), place.bytes.load(Relaxed), PAGE_READWRITE) {
        return EXCEPTION_CONTINUE_SEARCH;
    }
    // (Two at once: both go on.)
    if place.closed.swap(0, AcqRel) == 1 {
        place.rest.store(REST, Relaxed);
        let n = if write { &place.writes } else { &place.reads }.fetch_add(1, Relaxed) as usize;
        place.by[n % 3].store(record.ExceptionAddress as usize, Relaxed);
    }
    EXCEPTION_CONTINUE_EXECUTION
}

fn tell() {
    let base = super::hooks::base().unwrap_or(0);
    let names = NAMES.lock().unwrap_or_else(PoisonError::into_inner);
    let n = |a: &AtomicU32| a.load(Relaxed);
    tracing::info!("viceh-reads: {} places, {} could not be closed", names.len(), REFUSED.load(Relaxed));
    for ((_, name, bytes), p) in names.iter().zip(&ALL) {
        let by: Vec<String> = p.by.iter().map(|b| b.load(Relaxed)).filter(|&b| b != 0).map(|b| format!("+{:#x}", b.wrapping_sub(base))).collect();
        tracing::info!("viceh-reads: {name}, {} KiB: {} copies, read {}, written {} by {}", bytes >> 10, n(&p.copies), n(&p.reads), n(&p.writes), by.join(" "));
    }
}
