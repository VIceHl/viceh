//! viceh-ranks: the engine's threads there is one of each, and how they stand among its many workers.
//!
//! On the console each has a processor nearly for itself. On a PC with fewer of them than the engine has threads, whoever stands beside the workers waits
//! for a processor as they do. The one that makes a frame's jobs and gives them out is needed by all of them: it stands before them. (The one that brings
//! the world in stands below. Beside the workers it cost half a millisecond a frame. But the worlds of flights with the same settings differ, and the emptier
//! ones are those where bringing it in was slow: `streams-beside` and `streams-before` are there to try that, and [`line`] says what the thread gets.)
//!
//! A thread is known by the function it begins with, and is given its rank from the thread that shows the frames ([`frame`]).
//!
//! Some of the renderer's own threads hold what a worker waits for ([`ours`]). Standing beside the workers they may get no processor until all of those
//! sleep. (Which ones, and how high, is from Macko's hustler-amd, where the longest frame of a flight went from 41 to 30 ms with it. GPL-3.0.)
use std::arch::x86_64::_rdtsc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, PoisonError};

use windows_sys::Win32::Foundation::{DUPLICATE_SAME_ACCESS, DuplicateHandle, HANDLE};
use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetCurrentThread, GetCurrentThreadId, GetThreadPriority, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL};
use windows_sys::Win32::System::WindowsProgramming::QueryThreadCycleTime;

use super::viceh_trial::{self, Trial};

#[derive(Clone, Copy, PartialEq, Debug)]
enum One {
    /// Makes a frame's jobs and gives them out.
    Renders,
    /// Brings textures and models in and lets them go.
    Streams,
    /// One of the renderer's, with the rank it can have, and whether it has a hand in bringing textures to the card ([`hurry`]).
    Ours(i32, bool),
}
/// Before all others.
const FIRST: i32 = THREAD_PRIORITY_TIME_CRITICAL;
/// Ours that get a rank, by the beginning of their names; and whether they bring textures.
const OURS: [(&str, i32, bool); 4] = [("pc-mapping", FIRST, false), ("pc-files", 2, true), ("pc-memory", 1, false), ("pc-loads", 1, true)];
/// The functions they begin with.
const BEGIN: [(usize, One); 2] = [(0x259_2C40, One::Streams), (0x23C_EFB0, One::Renders)];

struct Known {
    one: One,
    /// Ours, for good.
    thread: usize,
    /// The rank the engine gave it, and the one it has from here (none yet: the engine's).
    own: i32,
    given: Option<i32>,
}
static KNOWN: Mutex<Vec<Known>> = Mutex::new(Vec::new());

/// The calling thread begins for the engine, with what is at `own`: its function is there.
pub(crate) fn begins(own: usize) {
    let mut words = [0usize; 8];
    let mut read = 0;
    // SAFETY: the process's own memory, read by Windows, which says so if some of it is not there.
    if unsafe { ReadProcessMemory(GetCurrentProcess(), own as *const _, words.as_mut_ptr().cast(), size_of_val(&words), &mut read) } == 0 {
        return;
    }
    let base = crate::system::base();
    if let Some(&(_, one)) = BEGIN.iter().find(|(rva, _)| words.contains(&(base + rva))) {
        known(one);
    }
}

/// The calling thread is one of the renderer's, and this is its name.
pub(crate) fn ours(name: &str) {
    if let Some(&(_, rank, brings)) = OURS.iter().find(|(begins, ..)| name.starts_with(begins)) {
        known(One::Ours(rank, brings));
    }
}

/// The calling thread is this one.
fn known(one: One) {
    let mut thread: HANDLE = std::ptr::null_mut();
    // SAFETY: the calling thread's own, for a handle that stays.
    let (made, id, own) = unsafe {
        let me = GetCurrentProcess();
        (DuplicateHandle(me, GetCurrentThread(), me, &mut thread, 0, 0, DUPLICATE_SAME_ACCESS), GetCurrentThreadId(), GetThreadPriority(GetCurrentThread()))
    };
    if made != 0 {
        tracing::info!("viceh-ranks: thread {id} {one:?}");
        KNOWN.lock().unwrap_or_else(PoisonError::into_inner).push(Known { one, thread: thread as usize, own, given: None });
    }
}

/// The rank one is to have now, if not the engine's.
fn wish(one: One) -> Option<i32> {
    match one {
        One::Renders => viceh_trial::on(Trial::RenderBefore).then_some(2),
        One::Streams if viceh_trial::on(Trial::StreamsBefore) => Some(2),
        One::Streams => viceh_trial::on(Trial::StreamsBeside).then_some(1),
        One::Ours(rank, _) => (viceh_trial::on(Trial::OwnRanks) || rank == FIRST && viceh_trial::on(Trial::MappingFirst)).then_some(rank),
    }
}

/// Another frame of the world is shown.
pub(crate) fn frame() {
    for k in KNOWN.lock().unwrap_or_else(PoisonError::into_inner).iter_mut() {
        let wish = wish(k.one);
        if wish == k.given {
            continue;
        }
        let thread = k.thread as HANDLE;
        // SAFETY: a handle of ours.
        unsafe {
            if k.given.is_none() && matches!(k.one, One::Renders | One::Streams) {
                // (The engine gives it its rank after it has begun.)
                k.own = GetThreadPriority(thread);
                static SAID: [std::sync::Once; 2] = [const { std::sync::Once::new() }; 2];
                SAID[usize::from(k.one == One::Streams)].call_once(|| tracing::info!("viceh-ranks: {:?} stood at {}", k.one, k.own));
            }
            // (One that has ended is of no more use to anybody.)
            // (Those that hurry get it when nobody waits any more.)
            if !(matches!(k.one, One::Ours(_, true)) && WAITING.load(Relaxed) > 0) {
                SetThreadPriority(thread, wish.unwrap_or(k.own));
            }
        }
        k.given = wish;
    }
}

/// What mappings took by the processor's clock, how long their threads had a processor meanwhile, and how many there were; since the last line.
static MAPPINGS: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

/// Measures one mapping, from here until it is dropped. (Two calls of Windows each, for some hundred mappings a second.)
pub(crate) struct Mapping(u64, u64);

pub(crate) fn mapping() -> Mapping {
    // SAFETY: a clock of the processor's.
    Mapping(unsafe { _rdtsc() }, ran(unsafe { GetCurrentThread() }))
}

impl Drop for Mapping {
    fn drop(&mut self) {
        // SAFETY: as above.
        let (took, had) = unsafe { (_rdtsc().saturating_sub(self.0), ran(GetCurrentThread()).saturating_sub(self.1)) };
        for (sum, n) in MAPPINGS.iter().zip([took, had, 1]) {
            sum.fetch_add(n, Relaxed);
        }
    }
}

/// How long a thread has had a processor so far, by its clock.
fn ran(thread: HANDLE) -> u64 {
    let mut cycles = 0;
    // SAFETY: a handle of ours, or the calling thread's own.
    unsafe { QueryThreadCycleTime(thread, &mut cycles) };
    cycles
}

/// For the log: the rank of the thread that brings the world in, as Windows has it, and how much of the time since the last line it had a processor; and how
/// much of a mapping's time its thread had one. (What is missing there it waited, for a processor or a lock.)
pub(crate) fn line() -> String {
    static BEFORE: Mutex<(u64, u64)> = Mutex::new((0, 0));
    let share = |part: u64, all: u64| 100.0 * part as f64 / all.max(1) as f64;
    let streams = {
        let all = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
        // SAFETY: a clock, and a handle of ours.
        all.iter().rfind(|k| k.one == One::Streams).map(|k| unsafe { (GetThreadPriority(k.thread as HANDLE), k.given, _rdtsc(), ran(k.thread as HANDLE)) })
    };
    let thread = streams.map_or("the thread that brings the world in was not seen".to_string(), |(stands, given, now, had)| {
        let (then, before) = std::mem::replace(&mut *BEFORE.lock().unwrap_or_else(PoisonError::into_inner), (now, had));
        let by = if given.is_some() { "ours" } else { "the engine's" };
        format!("the thread that brings the world in stands at {stands} ({by}) and had a processor for {:.1} % of the time", share(had - before, now - then))
    });
    let [took, had, n] = [0, 1, 2].map(|i| MAPPINGS[i].swap(0, Relaxed));
    format!("viceh-ranks: {thread}; {n} mappings since the last line, whose threads had one for {:.1} % of what they took", share(had, took))
}

/// So many threads wait for a texture now. (It changes under [`KNOWN`]'s lock.)
static WAITING: AtomicU32 = AtomicU32::new(0);

/// As long as it lives, the threads that bring textures to the card go before all others.
///
/// A recording thread that needs one the engine has just loaded can do nothing but wait ([`Views::bring`](crate::render)): the bytes are read, and all that
/// is missing are two short turns of a thread that hands the copy to the card and says when it is done. Where every processor has a worker on it, that thread
/// got none for up to 20 ms, and with it stood the frame.
pub(crate) struct Hurry(());

pub(crate) fn hurry() -> Option<Hurry> {
    if !viceh_trial::on(Trial::HurryTextures) {
        return None;
    }
    let all = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    if WAITING.fetch_add(1, Relaxed) == 0 {
        stand(&all, |_| THREAD_PRIORITY_TIME_CRITICAL);
    }
    Some(Hurry(()))
}

impl Drop for Hurry {
    fn drop(&mut self) {
        let all = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
        if WAITING.fetch_sub(1, Relaxed) == 1 {
            stand(&all, |k| k.given.unwrap_or(k.own));
        }
    }
}

fn stand(all: &[Known], rank: impl Fn(&Known) -> i32) {
    for k in all.iter().filter(|k| matches!(k.one, One::Ours(_, true))) {
        // SAFETY: a handle of ours.
        unsafe { SetThreadPriority(k.thread as HANDLE, rank(k)) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_brings_textures_goes_first_while_somebody_waits_and_only_then() {
        let (go_on, waits) = std::sync::mpsc::channel::<()>();
        let (says, id) = std::sync::mpsc::channel();
        let brings = std::thread::spawn(move || {
            ours("pc-files");
            says.send(()).unwrap();
            let _ = waits.recv();
        });
        id.recv().unwrap();
        let rank = || {
            let all = KNOWN.lock().unwrap();
            // SAFETY: a handle of ours.
            all.iter().filter(|k| matches!(k.one, One::Ours(_, true))).map(|k| unsafe { GetThreadPriority(k.thread as HANDLE) }).next_back().unwrap()
        };
        let usual = rank();
        assert!(usual < THREAD_PRIORITY_TIME_CRITICAL);
        let (one, two) = (hurry(), hurry());
        assert!(one.is_some());
        assert_eq!(rank(), THREAD_PRIORITY_TIME_CRITICAL);
        drop(one);
        assert_eq!(rank(), THREAD_PRIORITY_TIME_CRITICAL, "the other still waits");
        drop(two);
        assert_eq!(rank(), usual);
        drop(go_on);
        brings.join().unwrap();
    }

    #[test]
    fn a_mapping_says_what_its_thread_had_of_it() {
        drop(mapping());
        let line = line();
        assert!(line.contains("mappings since the last line") && !line.contains("; 0 mappings"), "{line}");
    }
}
