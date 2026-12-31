//! viceh-image: the engine's program itself in pages of 2 MiB.
//!
//! It is 95 MiB of code, of which a frame uses a little nearly everywhere, and 68 MiB of data beside it. The processor keeps the places of some 500
//! ordinary pages of code, which is 2 MiB. Windows maps a program's file in ordinary pages only. So once everything of ours is in place and before the
//! engine begins, the program moves into large pages at the same address: byte for byte as it stands, with all that was changed in it.
//!
//! The code can be run and not written there, the constants only read, and the data written and not run, as before. Each large page is a view of its own,
//! for others (mods) may want to write to the code later: then only that one becomes writable, by taking it away and putting it back ([`allowed`]).
//!
//! `program` in [`super::viceh_pages`]'s list asks for it, and the memory comes from there. The program may lie
//! wherever Windows has put it, which is somewhere else after every start of the PC: it keeps its place, and lies as far into its first large page as it
//! does in the addresses. What is left of the first and of the last large page is kept free from the beginning on. If anything is missing nothing is moved.
use std::ffi::c_void;
use std::sync::atomic::{AtomicUsize, Ordering::*};
use std::sync::{Mutex, OnceLock, TryLockError};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::System::Diagnostics::Debug::{CONTEXT, CONTEXT_CONTROL_AMD64, FlushInstructionCache, GetThreadContext};
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows_sys::Win32::System::Memory::{
    MEM_COMMIT, MEM_IMAGE, MEM_LARGE_PAGES, MEM_RELEASE, MEM_RESERVE, MEMORY_BASIC_INFORMATION, MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile3, PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE, PAGE_GUARD,
    PAGE_NOACCESS, PAGE_READONLY, PAGE_READWRITE, UnmapViewOfFile2, VirtualAlloc, VirtualFree, VirtualProtect, VirtualQuery, PAGE_EXECUTE, PAGE_EXECUTE_WRITECOPY, PAGE_WRITECOPY,
};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentThread, GetCurrentThreadId, GetThreadId, GetThreadPriority, ResumeThread, SetThreadPriority, SuspendThread, THREAD_GET_CONTEXT,
    THREAD_PRIORITY_TIME_CRITICAL, THREAD_QUERY_LIMITED_INFORMATION, THREAD_SUSPEND_RESUME,
};
use windows_sys::core::w;

/// How many bytes in whole pages of `page` the program at `base` takes where it lies (0: nothing that can be told).
///
/// # Safety
/// A program is mapped there, or it is 0.
pub(crate) unsafe fn size(base: usize, page: usize) -> usize {
    if base == 0 {
        return 0;
    }
    // SAFETY: the caller's.
    unsafe { parts(base) }.map_or(0, |(bytes, _)| (base % page + bytes).next_multiple_of(page))
}

/// What a page of the image is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Use {
    Code,
    Constants,
    Data,
}

impl Use {
    fn protection(self) -> u32 {
        match self {
            Use::Code => PAGE_EXECUTE_READ,
            Use::Constants => PAGE_READONLY,
            Use::Data => PAGE_READWRITE,
        }
    }
}

/// Pages in a row for the same use: the first, how many, and what for.
#[cfg(test)]
fn rows(pages: &[Use]) -> Vec<(usize, usize, Use)> {
    let mut all: Vec<(usize, usize, Use)> = Vec::new();
    for (n, &what) in pages.iter().enumerate() {
        match all.last_mut() {
            Some((_, count, last)) if *last == what => *count += 1,
            _ => all.push((n, 1, what)),
        }
    }
    all
}

/// A stretch of the image, from one byte to another, and what it is for.
type Part = (usize, usize, Use);

/// What each large page is to be: where two parts meet in one, whoever needs more has it. Code and data never meet in one; if they do, there is no way.
/// The image begins `lead` bytes into the first.
fn pages(parts: &[Part], lead: usize, bytes: usize, page: usize) -> Option<Vec<Use>> {
    (0..(lead + bytes).div_ceil(page))
        .map(|n| {
            let here = |of: Use| parts.iter().any(|&(from, to, what)| what == of && lead + from < (n + 1) * page && lead + to > n * page);
            match (here(Use::Code), here(Use::Data)) {
                (true, true) => None,
                (true, false) => Some(Use::Code),
                (false, true) => Some(Use::Data),
                (false, false) => Some(Use::Constants),
            }
        })
        .collect()
}

/// The size of the image at `base`, and its parts. A part that only our own start ran (it lies among the data) is data from here on.
///
/// # Safety
/// A program is mapped there.
unsafe fn parts(base: usize) -> Option<(usize, Vec<Part>)> {
    const RUN: u32 = 0x2000_0000;
    const WRITTEN: u32 = 0x8000_0000;
    // SAFETY: the headers of a mapped program.
    unsafe {
        let u16_at = |at: usize| usize::from((at as *const u16).read_unaligned());
        let u32_at = |at: usize| (at as *const u32).read_unaligned();
        let header = base + u32_at(base + 0x3C) as usize;
        let (count, optional) = (u16_at(header + 6), u16_at(header + 20));
        let told = u32_at(header + 24 + 56) as usize;
        // (Its own headers may name the original's by now: [`names_the_original`].)
        let bytes = match REAL.get() {
            Some(&(of, real)) if of == base => real,
            _ => told,
        };
        let first = header + 24 + optional;
        let mut code_seen = false;
        let all = (0..count)
            .map(|i| {
                let section = first + 40 * i;
                let (size, from, how) = (u32_at(section + 8) as usize, u32_at(section + 12) as usize, u32_at(section + 36));
                let what = match (how & RUN != 0, how & WRITTEN != 0) {
                    (true, _) if !std::mem::replace(&mut code_seen, true) => Use::Code,
                    (false, false) => Use::Constants,
                    _ => Use::Data,
                };
                (from, from + size, what)
            })
            .collect();
        Some((bytes, all))
    }
}

/// Where the program begins and how many bytes it really has, once its headers say something else.
static REAL: OnceLock<(usize, usize)> = OnceLock::new();

/// Has the headers of the program at `base` name the size the original has, `bytes`. Ours is a little larger, by what was added at its end, and mods that
/// look for the original among all that is mapped go by its size and its date.
///
/// # Safety
/// A program is mapped there, and nobody who needs to know its real size reads it from its headers any more, but for this module.
pub(crate) unsafe fn names_the_original(base: usize, bytes: u32) {
    // SAFETY: the headers of a mapped program, made writable for the moment.
    unsafe {
        let Some((real, _)) = parts(base) else { return };
        let at = base + ((base + 0x3C) as *const u32).read_unaligned() as usize + 24 + 56;
        let mut before = 0;
        if bytes as usize > real || VirtualProtect(at as *const c_void, 4, PAGE_READWRITE, &mut before) == 0 {
            return;
        }
        let _ = REAL.set((base, real));
        (at as *mut u32).write_unaligned(bytes);
        VirtualProtect(at as *const c_void, 4, before, &mut before);
    }
}

/// Windows wants it on 16 bytes.
#[repr(C, align(16))]
struct At(CONTEXT);

/// Every other thread of this process stands still for as long as this lives.
///
/// Allocates nothing at all: whoever wants to write to the code may have stopped the others before (hooking libraries do), one of them with a lock.
struct Still {
    threads: [HANDLE; Still::MOST],
    count: usize,
    /// The priority of the thread that stops them.
    before: i32,
}

impl Still {
    const MOST: usize = 2048;

    fn new() -> Still {
        type Next = unsafe extern "system" fn(HANDLE, HANDLE, u32, u32, u32, *mut HANDLE) -> i32;
        static NEXT: OnceLock<usize> = OnceLock::new();
        let mut still = Still { threads: [std::ptr::null_mut(); Still::MOST], count: 0, before: 0 };
        // SAFETY: plain questions, a function of Windows' with this signature, and handles that are closed when this goes.
        unsafe {
            let me = GetCurrentThreadId();
            // (With as many threads as there are processors at work, the others would run on for long before it is this one's turn to stop the next.)
            still.before = GetThreadPriority(GetCurrentThread());
            SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
            // (The list of all threads of the PC, which is the documented way, takes many times as long.)
            let next = *NEXT.get_or_init(|| GetProcAddress(GetModuleHandleW(w!("ntdll.dll")), c"NtGetNextThread".as_ptr().cast()).map_or(0, |f| f as usize));
            if next != 0 {
                let next = std::mem::transmute::<usize, Next>(next);
                let (mut last, mut mine) = (std::ptr::null_mut(), false);
                while still.count < Still::MOST {
                    let mut one = std::ptr::null_mut();
                    let found = next(GetCurrentProcess(), last, THREAD_SUSPEND_RESUME | THREAD_GET_CONTEXT | THREAD_QUERY_LIMITED_INFORMATION, 0, 0, &mut one) >= 0;
                    if mine {
                        CloseHandle(last);
                    }
                    if !found {
                        break;
                    }
                    (last, mine) = (one, GetThreadId(one) == me);
                    if !mine {
                        SuspendThread(one);
                        still.threads[still.count] = one;
                        still.count += 1;
                    }
                }
            }
            // (It is only on its way to stand still until somebody looks at where it is.)
            let mut at = At(CONTEXT { ContextFlags: CONTEXT_CONTROL_AMD64, ..std::mem::zeroed() });
            still.all().iter().for_each(|&thread| _ = GetThreadContext(thread, &mut at.0));
        }
        still
    }

    fn all(&self) -> &[HANDLE] {
        &self.threads[..self.count]
    }
}

impl Drop for Still {
    fn drop(&mut self) {
        // SAFETY: threads that were stopped above.
        unsafe {
            self.all().iter().for_each(|&thread| _ = ResumeThread(thread));
            self.all().iter().for_each(|&thread| _ = CloseHandle(thread));
            SetThreadPriority(GetCurrentThread(), self.before);
        }
    }
}

/// What lies between the beginning of the program's first large page and its own, and between its end and that of its last: kept free from the beginning
/// on. (Code of ours goes to the first free place near the program.)
static AROUND: [AtomicUsize; 2] = [const { AtomicUsize::new(0) }; 2];

/// Keeps the rest of its first and its last large page free around the program at `base`, if it may move.
///
/// # Safety
/// A program is mapped there.
pub(crate) unsafe fn keeps_its_place(base: usize) {
    const PAGE: usize = 2 << 20;
    const GRANULE: usize = 64 << 10;
    if !super::viceh_pages::for_the_program() {
        return;
    }
    // SAFETY: the caller's; then plain reservations.
    unsafe {
        let Some((bytes, _)) = parts(base) else { return };
        let end = base + bytes;
        for (kept, (from, to)) in AROUND.iter().zip([(base - base % PAGE, base), (end.next_multiple_of(GRANULE), end.next_multiple_of(PAGE))]) {
            if from < to {
                kept.store(VirtualAlloc(from as *const c_void, to - from, MEM_RESERVE, PAGE_NOACCESS) as usize, Release);
            }
        }
    }
}

/// Copies what can be read of `bytes` at `from`. (An image has pages nobody may touch.) Allocates nothing.
///
/// # Safety
/// An image is mapped at `from`, nobody writes to it now, and there is room for it at `to`.
unsafe fn copies(from: usize, to: usize, bytes: usize) {
    const NOT_READ: u32 = PAGE_NOACCESS | PAGE_GUARD;
    let mut at = from;
    while at < from + bytes {
        // SAFETY: a plain question, and then pages that it says can be read.
        unsafe {
            let mut what: MEMORY_BASIC_INFORMATION = std::mem::zeroed();
            if VirtualQuery(at as *const c_void, &mut what, size_of::<MEMORY_BASIC_INFORMATION>()) == 0 {
                return;
            }
            let end = (what.BaseAddress as usize + what.RegionSize).min(from + bytes);
            if what.State == MEM_COMMIT && what.Protect & NOT_READ == 0 {
                std::ptr::copy_nonoverlapping(at as *const u8, (to + at - from) as *mut u8, end - at);
            }
            at = end;
        }
    }
}

/// Somebody else (a mod with a thread of its own) may be about to write to some of the program: it has asked for it and got it, and was stopped before it
/// wrote. So each large page may be used for all that some of it can be used for now. `first`: where the first of `pages` begins. Allocates nothing.
///
/// # Safety
/// An image is mapped at `from`, and nobody changes it now.
unsafe fn keeps_what_was_asked_for(from: usize, bytes: usize, first: usize, page: usize, pages: &mut [Page]) {
    let mut at = from;
    while at < from + bytes {
        // SAFETY: a plain question.
        let mut what: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
        // SAFETY: as above.
        if unsafe { VirtualQuery(at as *const c_void, &mut what, size_of::<MEMORY_BASIC_INFORMATION>()) } == 0 {
            return;
        }
        let end = (what.BaseAddress as usize + what.RegionSize).min(from + bytes);
        if what.State == MEM_COMMIT {
            for p in &mut pages[(at - first) / page..=(end - 1 - first) / page] {
                p.is = becomes(p.is, what.Protect).unwrap_or(p.is);
            }
        }
        at = end;
    }
}

/// Puts one large page of the section at `at`.
///
/// # Safety
/// Nothing lies there. Allocates nothing.
unsafe fn shows(section: HANDLE, at: usize, from: u64, page: usize, protection: u32) -> bool {
    // SAFETY: the caller's.
    let view = unsafe { MapViewOfFile3(section, GetCurrentProcess(), at as *const c_void, from, page, MEM_LARGE_PAGES, protection, std::ptr::null_mut(), 0) };
    !view.Value.is_null()
}

/// The program where it lies now. (The section stays open.)
struct Moved {
    section: usize,
    offset: u64,
    /// Where the program begins, and its first large page.
    base: usize,
    first: usize,
    page: usize,
    count: usize,
    pages: Mutex<Vec<Page>>,
    /// What it is made of, as it was before.
    parts: Vec<Part>,
}

/// What a large page may be used for, and what was last asked for there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Page {
    is: u32,
    told: Option<u32>,
}

static MOVED: OnceLock<Moved> = OnceLock::new();

/// What a page that may be used as `is` has to become when `asked` is wanted for some of it. None: that is nothing a large page can be for a part of it.
/// It only ever gets more: what one changed there others still use, and it is not taken away and put back each time somebody writes.
fn becomes(is: u32, asked: u32) -> Option<u32> {
    let of = |protection: u32| match protection {
        PAGE_READONLY => Some((false, false)),
        PAGE_READWRITE | PAGE_WRITECOPY => Some((true, false)),
        PAGE_EXECUTE | PAGE_EXECUTE_READ => Some((false, true)),
        PAGE_EXECUTE_READWRITE | PAGE_EXECUTE_WRITECOPY => Some((true, true)),
        _ => None,
    };
    let ((written, run), (more_written, more_run)) = (of(is)?, of(asked)?);
    Some(match (written | more_written, run | more_run) {
        (false, false) => PAGE_READONLY,
        (true, false) => PAGE_READWRITE,
        (false, true) => PAGE_EXECUTE_READ,
        (true, true) => PAGE_EXECUTE_READWRITE,
    })
}

/// How many large pages became writable because somebody asked (told in the log later: here somebody may have the log's lock).
pub(super) static CHANGED: AtomicUsize = AtomicUsize::new(0);
/// The longest that took, in microseconds.
pub(super) static LONGEST: AtomicUsize = AtomicUsize::new(0);

/// Somebody wants to use so many bytes of the program for something else than before. None: they are not the moved program's, and Windows can be asked.
/// Else what they were for, or nothing if that cannot be.
pub(super) fn allowed(at: usize, bytes: usize, asked: u32) -> Option<Option<u32>> {
    let moved = MOVED.get()?;
    let end = moved.first + moved.count * moved.page;
    let to = at.checked_add(bytes.max(1))?;
    if at < moved.first || at >= end {
        return None;
    }
    if to > end {
        return Some(None);
    }
    // (Not for ever: whoever has it could have been stopped by the one who asks.)
    let from = Instant::now();
    let mut pages = loop {
        match moved.pages.try_lock() {
            Ok(pages) => break pages,
            Err(TryLockError::Poisoned(pages)) => break pages.into_inner(),
            Err(TryLockError::WouldBlock) if from.elapsed() > Duration::from_secs(2) => return Some(None),
            Err(TryLockError::WouldBlock) => std::thread::yield_now(),
        }
    };
    let (first, last) = ((at - moved.first) / moved.page, (to - 1 - moved.first) / moved.page);
    let before = pages[first].told.unwrap_or_else(|| moved.stretch(at).1);
    for n in first..=last {
        let Some(new) = becomes(pages[n].is, asked) else { return Some(None) };
        if new != pages[n].is {
            let began = Instant::now();
            // SAFETY: a page of the moved program.
            if !unsafe { moved.puts_back(n, pages[n].is, new) } {
                return Some(None);
            }
            pages[n].is = new;
            CHANGED.fetch_add(1, Relaxed);
            LONGEST.fetch_max(began.elapsed().as_micros() as usize, Relaxed);
        }
        pages[n].told = Some(asked);
    }
    Some(Some(before))
}

/// What Windows says about some memory, as it would if the program still lay there as a program: one allocation that begins at its first byte, mapped from
/// its file. Whoever looks for something in the program goes by that. `at`: what was asked about.
pub(super) fn described(at: usize, what: &mut MEMORY_BASIC_INFORMATION) {
    let Some(moved) = MOVED.get().filter(|moved| at >= moved.first && at < moved.first + moved.count * moved.page) else { return };
    if at < moved.base {
        // (What is left of the first large page in front of the program ends where that begins. Who goes from one stretch to the next would miss it.)
        what.RegionSize = moved.base - what.BaseAddress as usize;
        return;
    }
    let from = at & !0xFFF;
    // (Whoever changes something right now is not waited for.)
    let told = moved.pages.try_lock().ok().map(|pages| pages.iter().map(|page| page.told).collect::<Vec<_>>()).unwrap_or_else(|| vec![None; moved.count]);
    let (end, protection) = moved.stretch(from);
    let to = same(from - moved.first, end - moved.first, moved.page, &told);
    what.BaseAddress = from as *mut c_void;
    what.RegionSize = to - (from - moved.first);
    what.State = MEM_COMMIT;
    what.Protect = told[(from - moved.first) / moved.page].unwrap_or(protection);
    what.AllocationBase = moved.base as *mut c_void;
    what.AllocationProtect = PAGE_EXECUTE_WRITECOPY;
    what.Type = MEM_IMAGE;
}

/// Up to where from `from` on, at the most to `to`, the same was asked for in every large page.
fn same(from: usize, to: usize, page: usize, told: &[Option<u32>]) -> usize {
    let first = from / page;
    let next = (first + 1..told.len()).find(|&n| told[n] != told[first]);
    next.map_or(to, |n| to.min(n * page))
}

/// Which part of the image a byte lies in: where that ends, in whole pages of 4 KiB, and what it is for. (Before the first are the headers.)
fn stretch(parts: &[Part], at: usize, bytes: usize) -> (usize, u32) {
    let whole = |to: usize| to.next_multiple_of(4096);
    match parts.iter().find(|&&(from, to, _)| at >= from && at < whole(to)) {
        Some(&(_, to, what)) => (whole(to), what.protection()),
        None => (parts.iter().map(|part| part.0).filter(|&from| from > at).min().unwrap_or(bytes), PAGE_READONLY),
    }
}

impl Moved {
    /// The same by addresses.
    fn stretch(&self, at: usize) -> (usize, u32) {
        let (end, protection) = stretch(&self.parts, at.saturating_sub(self.base), self.first + self.count * self.page - self.base);
        (self.base + end, protection)
    }

    /// Takes one large page away and puts it back for another use, with nobody running meanwhile.
    ///
    /// # Safety
    /// It lies there now, for `is`.
    unsafe fn puts_back(&self, n: usize, is: u32, new: u32) -> bool {
        let (at, from, section) = (self.first + n * self.page, self.offset + (n * self.page) as u64, self.section as HANDLE);
        let still = Still::new();
        // (The game has dozens of threads. If none was found, nobody was stopped, and it is not safe.)
        if still.count == 0 {
            return false;
        }
        // SAFETY: the caller's; the memory stays the section's, so nothing of it is lost, and nothing here allocates or is in the program.
        unsafe {
            if UnmapViewOfFile2(GetCurrentProcess(), MEMORY_MAPPED_VIEW_ADDRESS { Value: at as *mut c_void }, 0) == 0 {
                return false;
            }
            let done = shows(section, at, from, self.page, new);
            if !done && !shows(section, at, from, self.page, is) {
                // Nothing works any more without it.
                std::process::abort();
            }
            done
        }
    }
}

/// How it went.
enum Went {
    Moved,
    /// The place could not be had again in large pages: it lies there in ordinary ones.
    Ordinary,
}

/// Moves the program at `base` into large pages of `section`, `offset` into it.
///
/// # Safety
/// The program is mapped there, everything that changes it is done, and nothing of it runs yet. The section can be mapped to run.
pub(super) unsafe fn moves(base: usize, section: HANDLE, offset: u64, room: usize, page: usize) -> Result<String, String> {
    // SAFETY: the caller's.
    let (bytes, parts) = unsafe { parts(base) }.ok_or("its headers make no sense")?;
    let lead = base % page;
    let (first_page, whole) = (base - lead, (lead + bytes).next_multiple_of(page));
    if whole > room {
        return Err(format!("it takes {} MiB, and there are {}", whole >> 20, room >> 20));
    }
    let uses = pages(&parts, lead, bytes, page).ok_or("its code and its data meet in a large page")?;
    let began = Instant::now();
    // SAFETY: a second view of the same memory, new addresses.
    let copy = unsafe { MapViewOfFile3(section, GetCurrentProcess(), std::ptr::null(), offset, whole, MEM_LARGE_PAGES, PAGE_READWRITE, std::ptr::null_mut(), 0) };
    if copy.Value.is_null() {
        return Err(format!("no large pages to copy it to: {}", std::io::Error::last_os_error()));
    }
    let of = |what: &Use| Page { is: what.protection(), told: None };
    let mut moved = Some(Moved { section: section as usize, offset, base, first: first_page, page, count: uses.len(), pages: Mutex::new(uses.iter().map(of).collect()), parts });
    let still = Still::new();
    // SAFETY: nobody else runs, and nothing in here is in the program: neither code nor data. Between taking it away and putting it back nothing is
    // allocated or written to the log.
    let went = unsafe {
        copies(base, copy.Value as usize + lead, bytes);
        let to_be = moved.as_mut().expect("just made").pages.get_mut().unwrap_or_else(|e| e.into_inner());
        keeps_what_was_asked_for(base, bytes, first_page, page, to_be);
        let me = GetCurrentProcess();
        let image = MEMORY_MAPPED_VIEW_ADDRESS { Value: base as *mut c_void };
        for kept in &AROUND {
            let kept = kept.swap(0, Acquire);
            if kept != 0 {
                VirtualFree(kept as *mut c_void, 0, MEM_RELEASE);
            }
        }
        if UnmapViewOfFile2(me, image, 0) == 0 {
            None
        } else {
            // (What a view of large pages may be used for is said when it is made, and not changed later.)
            let there = to_be.iter().enumerate().all(|(n, p)| shows(section, first_page + n * page, offset + (n * page) as u64, page, p.is));
            if !there {
                (0..uses.len()).for_each(|n| _ = UnmapViewOfFile2(me, MEMORY_MAPPED_VIEW_ADDRESS { Value: (first_page + n * page) as *mut c_void }, 0));
                // It has to be there, or nothing works any more.
                let plain = VirtualAlloc(base as *const c_void, bytes, MEM_RESERVE | MEM_COMMIT, PAGE_EXECUTE_READWRITE);
                if plain.is_null() {
                    std::process::abort();
                }
                std::ptr::copy_nonoverlapping(copy.Value.cast::<u8>().add(lead), plain.cast::<u8>(), bytes);
                Some(Went::Ordinary)
            } else {
                Some(Went::Moved)
            }
        }
    };
    if went.is_some() {
        // SAFETY: the program's own bytes.
        unsafe { FlushInstructionCache(GetCurrentProcess(), base as *const c_void, bytes) };
    }
    // (Before anybody goes on: who has written to a page puts it back as it was at once, and Windows cannot do that here.)
    if matches!(went, Some(Went::Moved))
        && let Some(moved) = moved.take()
    {
        let _ = MOVED.set(moved);
    }
    drop(still);
    // SAFETY: the view for the copy, which nobody uses any more.
    unsafe { UnmapViewOfFile2(GetCurrentProcess(), copy, 0) };
    let count = |of: Use| uses.iter().filter(|&&u| u == of).count();
    let how = format!(
        "{} MiB in {:.0} ms: {} large pages of code, {} of constants, {} of data",
        whole >> 20,
        began.elapsed().as_secs_f64() * 1000.0,
        count(Use::Code),
        count(Use::Constants),
        count(Use::Data)
    );
    match went {
        None => Err(format!("Windows does not take it away: {}", std::io::Error::last_os_error())),
        Some(Went::Moved) => Ok(how),
        Some(Went::Ordinary) => Err(format!("its place cannot be had in large pages, it lies there in ordinary ones; {how}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_is_never_written_and_data_never_run() {
        const PAGE: usize = 0x20_0000;
        // As the engine's program is.
        let parts = [(0x1000, 0x5F4_0000, Use::Code), (0x5F4_1000, 0x67D_0000, Use::Constants), (0x67E_2000, 0xABC_0000, Use::Data), (0xABC_F000, 0xAF3_0000, Use::Constants)];
        let all = pages(&parts, 0, 0xAF4_0000, PAGE).unwrap();
        assert_eq!((all.len(), all[0], all[47], all[48], all[51], all[87]), (88, Use::Code, Use::Code, Use::Constants, Use::Data, Use::Constants));
        assert_eq!(rows(&all), [(0, 48, Use::Code), (48, 3, Use::Constants), (51, 35, Use::Data), (86, 2, Use::Constants)]);
        assert_eq!(pages(&[(0, 10, Use::Code), (20, 30, Use::Data)], 0, 30, PAGE), None);
        // Wherever Windows puts it, in steps of 64 KiB, there is a way, and it takes one large page more at the most.
        for lead in (0..PAGE).step_by(64 << 10) {
            let all = pages(&parts, lead, 0xAF4_0000, PAGE).unwrap();
            assert!(all.len() == 88 || all.len() == 89, "{lead:#x}: {}", all.len());
            assert_eq!(rows(&all).iter().map(|r| r.2).collect::<Vec<_>>(), [Use::Code, Use::Constants, Use::Data, Use::Constants], "{lead:#x}");
        }
    }

    #[test]
    fn this_program_has_parts() {
        // SAFETY: the test's own program.
        let base = unsafe { windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(std::ptr::null()) } as usize;
        // SAFETY: as above.
        let (bytes, parts) = unsafe { parts(base) }.unwrap();
        assert!(bytes > 1 << 16 && parts.iter().filter(|p| p.2 == Use::Code).count() == 1 && parts.iter().any(|p| p.2 == Use::Data));
    }

    #[test]
    fn an_image_is_copied_but_for_what_nobody_may_read() {
        // SAFETY: memory of this test's.
        unsafe {
            let from = VirtualAlloc(std::ptr::null(), 3 << 12, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE) as usize;
            std::ptr::write_bytes(from as *mut u8, 7, 3 << 12);
            let mut before = 0;
            VirtualProtect((from + 4096) as *const c_void, 4096, PAGE_NOACCESS, &mut before);
            let mut to = vec![0u8; 3 << 12];
            copies(from, to.as_mut_ptr() as usize, (3 << 12) - 5);
            assert!(to[..4096].iter().all(|&b| b == 7) && to[4096..8192].iter().all(|&b| b == 0));
            assert!(to[8192..12283].iter().all(|&b| b == 7) && to[12283..].iter().all(|&b| b == 0));
        }
    }

    #[test]
    fn what_somebody_may_write_when_it_moves_can_be_written_after() {
        // SAFETY: memory of this test's, as an image with "large pages" of 16 KiB, which begins 4 KiB into the first.
        unsafe {
            const PAGE: usize = 4 << 12;
            let from = VirtualAlloc(std::ptr::null(), 11 << 12, MEM_RESERVE | MEM_COMMIT, PAGE_EXECUTE_READ) as usize;
            let mut before = 0;
            // One small page in the second large one is being written to by a mod; one in the third nobody may touch.
            VirtualProtect((from + (4 << 12)) as *const c_void, 4096, PAGE_EXECUTE_READWRITE, &mut before);
            VirtualProtect((from + (8 << 12)) as *const c_void, 4096, PAGE_NOACCESS, &mut before);
            let mut pages = [Page { is: PAGE_EXECUTE_READ, told: None }; 3];
            keeps_what_was_asked_for(from, 11 << 12, from - 4096, PAGE, &mut pages);
            assert_eq!(pages.map(|p| p.is), [PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE, PAGE_EXECUTE_READ]);
            VirtualFree(from as *mut c_void, 0, MEM_RELEASE);
        }
    }

    #[test]
    fn a_part_is_described_as_one() {
        let parts = [(0x1000, 0x5F4_0966, Use::Code), (0x5F4_1000, 0x67E_1C0C, Use::Constants), (0x67E_2000, 0xABC_E398, Use::Data)];
        assert_eq!(stretch(&parts, 0, 0xAC0_0000), (0x1000, PAGE_READONLY));
        assert_eq!(stretch(&parts, 0x5F4_0FFF, 0xAC0_0000), (0x5F4_1000, PAGE_EXECUTE_READ));
        assert_eq!(stretch(&parts, 0x679_8000, 0xAC0_0000), (0x67E_2000, PAGE_READONLY));
        assert_eq!(stretch(&parts, 0xABC_F000, 0xAC0_0000), (0xAC0_0000, PAGE_READONLY));
        // Somebody writes to the third large page.
        let told = [None, None, Some(PAGE_EXECUTE_READWRITE), None];
        assert_eq!([(5, 95), (5, 15), (25, 95), (30, 95)].map(|(from, to)| same(from, to, 10, &told)), [20, 15, 30, 95]);
    }

    #[test]
    fn a_page_only_ever_gets_more() {
        assert_eq!(becomes(PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE), Some(PAGE_EXECUTE_READWRITE));
        // (Whoever asks to write to code and forgets that it runs would stop everything else in that page.)
        assert_eq!(becomes(PAGE_EXECUTE_READ, PAGE_READWRITE), Some(PAGE_EXECUTE_READWRITE));
        assert_eq!(becomes(PAGE_EXECUTE_READWRITE, PAGE_EXECUTE_READ), Some(PAGE_EXECUTE_READWRITE));
        assert_eq!(becomes(PAGE_READWRITE, PAGE_READONLY), Some(PAGE_READWRITE));
        assert_eq!(becomes(PAGE_READONLY, PAGE_READONLY), Some(PAGE_READONLY));
        assert_eq!((becomes(PAGE_EXECUTE_READ, PAGE_NOACCESS), becomes(PAGE_READONLY, PAGE_READONLY | PAGE_GUARD)), (None, None));
    }

    #[test]
    fn others_stand_still_only_for_a_while() {
        use std::sync::atomic::{AtomicBool, AtomicU64};
        let (count, over) = (AtomicU64::new(0), AtomicBool::new(false));
        std::thread::scope(|s| {
            s.spawn(|| {
                while !over.load(Relaxed) {
                    count.fetch_add(1, Relaxed);
                }
            });
            while count.load(Relaxed) == 0 {}
            let still = Still::new();
            let from = count.load(SeqCst);
            for _ in 0..1_000_000 {
                std::hint::spin_loop();
            }
            let to = count.load(SeqCst);
            drop(still);
            while count.load(Relaxed) <= to {}
            over.store(true, Relaxed);
            // (A thread stops a moment after it was told to.)
            assert!(to - from < 1_000_000, "{}", to - from);
        });
    }
}
