//! viceh-lpages: what the processor uses most in pages of 2 MiB, as the engine asks for them on the console.
//!
//! A processor looks every address up in tables of pages, and keeps the last of what it found: some two thousand pages. Of 4 KiB each that is 8 MiB, far
//! less than a frame touches and less than the processor's cache holds, so what lies in the cache may still have to wait for the tables. With pages of
//! 2 MiB the same number covers all of it.
//!
//! Windows gives such pages only to who has the right "Lock pages in memory", and never takes them away again while they are in use. This process does not
//! have that right and is not to get it. A small program that has it (`apps/pages`) hands over one section of such pages; here it is mapped and dealt out.
//! Nothing asks for that by itself: `VICEH_LARGE_PAGES=on` does, or a list of what is to have them ([`Wanted`]). What does not fit gets ordinary pages, and
//! so does everything if that program is not there. The log says how much was which.
//!
//! This takes no more of the PC's memory than ordinary pages do, as long as only that gets them which is in memory anyway: the program, those of the
//! engine's heaps that it uses and, if they are named, our own allocator's first stretch and the front of the pool of what is streamed, where the
//! processor's chunks go ([`super::streamed`]). What only the card looks at gets none. Windows can no longer put such memory into its file on the disk, that is all.
//!
//! **Not as an administrator.** Mods and libraries out of folders that any program may write to run in this process. Elevated, whatever is put there would
//! have the whole PC. So an elevated process gets no large pages: nobody has a reason to start the game that way.
use std::ffi::c_void;
use std::fs::OpenOptions;
use std::io::{Read, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{CloseHandle, HANDLE, HLOCAL, LocalFree};
use windows::Win32::Security::Authorization::{GetSecurityInfo, SE_KERNEL_OBJECT};
use windows::Win32::Security::{
    GetTokenInformation, IsWellKnownSid, OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation,
    WinBuiltinAdministratorsSid, WinLocalSystemSid,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{
    GetLargePageMinimum, MEM_FREE, MEM_LARGE_PAGES, MEM_RELEASE, MEM_RESERVE, MEMORY_BASIC_INFORMATION, MapViewOfFile3, PAGE_NOACCESS, PAGE_READWRITE,
    VirtualAlloc, VirtualFree, VirtualQuery,
};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

/// The other program's pipe, and what is said there (`apps/pages/src/main.rs`).
const PIPE: &str = r"\\.\pipe\viceh-lpages";
const ASKS: [u8; 4] = *b"VPG1";
/// The same, for memory that may also be run ([`super::viceh_image`]).
const ASKS_TO_RUN: [u8; 4] = *b"VPX1";
/// So long the start waits for it at the most.
const COMES: Duration = Duration::from_secs(3);

/// Bytes that were to be in such pages and are in ordinary ones.
static LEFT: AtomicU64 = AtomicU64::new(0);

/// What is to have large pages, in MiB. The program takes what it needs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Wanted {
    program: bool,
    heaps: u32,
    ours: u32,
    streamed: u32,
}

impl Wanted {
    /// What `on` stands for: what a frame gains by. The other two are there to be tried; they made no difference that could be measured.
    const USUAL: Wanted = Wanted { program: true, heaps: 1768, ours: 0, streamed: 0 };
    /// As much of those as is in use while playing.
    const OURS: u32 = 640;
    const STREAMED: u32 = 1024;

    /// `on`; or some of `program`, `heaps`, `ours` and `streamed` with commas between, the last three with other sizes than the usual if a number stands
    /// behind them (`streamed512`). Anything else is nothing.
    fn read(text: &str) -> Option<Wanted> {
        let text = text.trim();
        if text.eq_ignore_ascii_case("on") {
            return Some(Wanted::USUAL);
        }
        let mut all = Wanted::default();
        for part in text.split(',').map(str::trim) {
            let name = part.trim_end_matches(|c: char| c.is_ascii_digit());
            let size = |usual: u32| if name.len() == part.len() { Some(usual) } else { part[name.len()..].parse::<u32>().ok().filter(|&mib| mib <= 4096) };
            match name {
                "program" if name.len() == part.len() => all.program = true,
                "heaps" => all.heaps = size(Wanted::USUAL.heaps)?,
                "ours" => all.ours = size(Wanted::OURS)?,
                "streamed" => all.streamed = size(Wanted::STREAMED)?,
                _ => return None,
            }
        }
        Some(all)
    }

    /// As much of it as `room` MiB hold, the program (`program` MiB) among them: what helps the least for its size goes first.
    fn within(mut self, room: u32, program: u32) -> Wanted {
        self.program &= program <= room;
        let mut left = room - if self.program { program } else { 0 };
        for part in [&mut self.heaps, &mut self.ours, &mut self.streamed] {
            // (Of the heaps it is one or the other: a part of one is no use. They look at what is left themselves.)
            *part = (*part).min(left);
            left -= *part;
        }
        self
    }

    fn mib(&self) -> u32 {
        self.heaps + self.ours + self.streamed
    }
}

fn wanted() -> Option<Wanted> {
    static WANTED: OnceLock<Option<Wanted>> = OnceLock::new();
    *WANTED.get_or_init(|| {
        let text = std::env::var("VICEH_LARGE_PAGES").ok().filter(|text| !matches!(text.trim(), "" | "0" | "off"))?;
        let wanted = Wanted::read(&text);
        if wanted.is_none() {
            tracing::warn!("viceh-lpages: ordinary pages only: VICEH_LARGE_PAGES={text:?} says nothing that is known here");
        }
        wanted
    })
}

/// Whether the program is to move ([`super::viceh_image`]).
pub(super) fn for_the_program() -> bool {
    wanted().is_some_and(|wanted| wanted.program)
}

/// The memory that was handed over.
struct Block {
    section: usize,
    bytes: usize,
    page: usize,
    /// Dealt out up to here. (The program's part comes first.)
    next: AtomicUsize,
    wanted: Wanted,
    /// So much of it is for the program.
    program: usize,
    /// So much of it is still there for the engine's heaps.
    heaps: AtomicUsize,
}

/// The helper gives no more than this at once, and leaves so much of the PC's memory free (`apps/pages/src/main.rs`), here with a little to spare.
const MOST: u64 = 4 << 30;
const FREE: u64 = (6 << 30) + (256 << 20);

fn block() -> Option<&'static Block> {
    static BLOCK: OnceLock<Option<Block>> = OnceLock::new();
    BLOCK
        .get_or_init(|| {
            let asked = wanted()?;
            if elevated() {
                tracing::warn!("viceh-lpages: ordinary pages only. The game runs as an administrator, and so does every mod in it: start it without that");
                return None;
            }
            match handed(asked) {
                Ok(block) => {
                    tracing::info!("viceh-lpages: {} MiB in pages of {} KiB were handed over, of {asked:?} for {:?}", block.bytes >> 20, block.page >> 10, block.wanted);
                    Some(block)
                }
                Err(why) => {
                    tracing::warn!("viceh-lpages: ordinary pages only: {why}");
                    None
                }
            }
        })
        .as_ref()
}

/// So much of the PC's memory is free.
pub(super) fn free() -> u64 {
    let mut memory = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    // SAFETY: a plain question, with room for the answer.
    if unsafe { GlobalMemoryStatusEx(&mut memory) } != 0 { memory.ullAvailPhys } else { 0 }
}

/// Asks the other program for what is wanted, or for as much of it as there may be.
fn handed(wanted: Wanted) -> Result<Block, String> {
    // It may only know who asks, and not act as him.
    const KNOWN: u32 = 0x0010_0000 | 0x0001_0000;
    // To read and write, and no more: whoever may add to a pipe could offer another one of its name.
    const TALKS: u32 = 0x0012_019B;
    // SAFETY: a plain question.
    let page = unsafe { GetLargePageMinimum() };
    if page == 0 {
        return Err("this processor has no others".into());
    }
    // SAFETY: this process' own program.
    let program = unsafe { super::viceh_image::size(GetModuleHandleW(None).map_or(0, |at| at.0 as usize), page) };
    let wanted = wanted.within((free().saturating_sub(FREE).min(MOST) >> 20) as u32, (program >> 20) as u32);
    let program = if wanted.program { program } else { 0 };
    let bytes = (((wanted.mib() as usize) << 20) + program).next_multiple_of(page);
    if bytes == 0 {
        return Err("too little memory is free".into());
    }
    let from = Instant::now();
    let mut pipe = loop {
        match OpenOptions::new().access_mode(TALKS).security_qos_flags(KNOWN).open(PIPE) {
            Ok(pipe) => break pipe,
            Err(_) if from.elapsed() < COMES => std::thread::sleep(Duration::from_millis(50)),
            Err(e) => return Err(format!("nobody hands out large ones: {e}")),
        }
    };
    if !of_windows(HANDLE(pipe.as_raw_handle())) {
        return Err("who offers large ones is neither the system nor an administrator".into());
    }
    let mut answer = [0; 8];
    let mut asks = if wanted.program { ASKS_TO_RUN } else { ASKS }.to_vec();
    asks.extend(((bytes >> 20) as u32).to_le_bytes());
    pipe.write_all(&asks).and_then(|()| pipe.read_exact(&mut answer)).map_err(|e| format!("who hands out large ones: {e}"))?;
    let section = HANDLE(u64::from_le_bytes(answer) as usize as *mut c_void);
    if section.is_invalid() {
        return Err("there are not so many to be had".into());
    }
    // (The handle stays open: what is dealt out is mapped then.)
    let heaps = AtomicUsize::new((wanted.heaps as usize) << 20);
    Ok(Block { section: section.0 as usize, bytes, page, next: AtomicUsize::new(program), wanted, program, heaps })
}

/// The pipe was made by the system or an administrator. (Anybody can make one of that name while nobody else has.)
fn of_windows(pipe: HANDLE) -> bool {
    let (mut owner, mut descriptor) = (PSID::default(), PSECURITY_DESCRIPTOR::default());
    // SAFETY: an open handle; the owner lies in the descriptor, which goes back here.
    unsafe {
        if GetSecurityInfo(pipe, SE_KERNEL_OBJECT, OWNER_SECURITY_INFORMATION, Some(&mut owner), None, None, None, Some(&mut descriptor)).is_err() {
            return false;
        }
        let is = [WinLocalSystemSid, WinBuiltinAdministratorsSid].into_iter().any(|kind| IsWellKnownSid(owner, kind).as_bool());
        LocalFree(Some(HLOCAL(descriptor.0)));
        is
    }
}

/// This process runs elevated. (If Windows does not say, it counts as that.)
fn elevated() -> bool {
    let mut token = HANDLE::default();
    let (mut is, mut bytes) = (TOKEN_ELEVATION::default(), 0);
    // SAFETY: this process' own token, closed here, and room for the answer.
    unsafe {
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return true;
        }
        let told = GetTokenInformation(token, TokenElevation, Some((&raw mut is).cast()), size_of::<TOKEN_ELEVATION>() as u32, &mut bytes);
        let _ = CloseHandle(token);
        told.is_err() || is.TokenIsElevated != 0
    }
}

/// So much `bytes` take in whole pages, if that wastes little.
fn whole(bytes: usize, page: usize) -> Option<usize> {
    let all = bytes.checked_next_multiple_of(page)?;
    (all - bytes <= all / 8).then_some(all)
}

impl Block {
    /// The next so many bytes of the section, whole pages of it: where they begin.
    fn take(&self, bytes: usize) -> Option<usize> {
        self.next.fetch_update(Relaxed, Relaxed, |from| from.checked_add(bytes).filter(|&to| to <= self.bytes)).ok()
    }

    /// Maps so many bytes from `from` on at `at`, where nothing is.
    fn map(&self, from: usize, bytes: usize, at: usize) -> bool {
        // SAFETY: a new view of a section of ours, at addresses that nobody has or not at all.
        let view = unsafe {
            MapViewOfFile3(HANDLE(self.section as *mut c_void), None, Some(at as *const c_void), from as u64, bytes, MEM_LARGE_PAGES, PAGE_READWRITE.0, None)
        };
        !view.Value.is_null()
    }

    /// Maps so many bytes at an address the engine can name that begins on `align`.
    /// (It names them in 40 bits, and Windows takes no such wish for a view of large pages. So a place is found first and named then. Somebody else may
    /// be quicker to take it: then another one.)
    fn place(&self, bytes: usize, align: usize) -> Option<usize> {
        let from = self.take(bytes)?;
        for _ in 0..16 {
            let at = super::memory::range(bytes, align.max(self.page), false)?;
            // SAFETY: addresses of ours with nothing behind them, given back whole.
            let _ = unsafe { VirtualFree(at as *mut c_void, 0, MEM_RELEASE) };
            if self.map(from, bytes, at) {
                return Some(at);
            }
        }
        tracing::warn!("viceh-lpages: {} MiB cannot be mapped: {}", bytes >> 20, windows::core::Error::from_thread());
        None
    }
}

/// Memory for one of the engine's heaps, beginning on `align` or on a page: its address. None: ordinary pages have to do.
/// `usable`: whether so much there is good for all it is wanted for.
pub(super) fn new(bytes: usize, align: usize, usable: impl FnOnce(usize, usize) -> bool) -> Option<usize> {
    let block = block().filter(|block| block.wanted.heaps > 0)?;
    let all = whole(bytes, block.page)?;
    let had = block.heaps.fetch_update(Relaxed, Relaxed, |left| left.checked_sub(all));
    let at = had.ok().and_then(|_| block.place(all, align)).filter(|&at| usable(at, all));
    if at.is_none() {
        LEFT.fetch_add(bytes as u64, Relaxed);
    }
    tracing::info!("viceh-lpages: a heap of {} MiB lies in {} pages", bytes >> 20, if at.is_some() { "large" } else { "ordinary" });
    at
}

/// Puts memory for good behind the first bytes of the pool of what is streamed, a range from `at` on that has none yet: behind how many.
///
/// # Safety
/// The range is a reservation of ours, and nobody uses it before this is done.
pub(super) unsafe fn for_the_pool(at: usize) -> usize {
    let Some(block) = block().filter(|block| block.wanted.streamed > 0) else { return 0 };
    let front = ((block.wanted.streamed as usize) << 20) / block.page * block.page;
    // SAFETY: plain questions; then the caller's range, given back and taken again at once.
    unsafe {
        let told = |at: usize| {
            let mut what = MEMORY_BASIC_INFORMATION::default();
            (VirtualQuery(Some(at as *const c_void), &mut what, size_of::<MEMORY_BASIC_INFORMATION>()) != 0).then_some(what)
        };
        // All of the reservation, with nothing in it: only as a whole can it be given back.
        let Some(whole) = told(at).filter(|what| what.State == MEM_RESERVE && what.AllocationBase as usize == at && what.RegionSize > front) else { return 0 };
        let end = at + whole.RegionSize;
        if !at.is_multiple_of(block.page) || told(end).is_some_and(|what| what.State != MEM_FREE && what.AllocationBase as usize == at) {
            return 0;
        }
        let Some(from) = block.take(front) else { return 0 };
        let reserve = |at: usize| !VirtualAlloc(Some(at as *const c_void), end - at, MEM_RESERVE, PAGE_NOACCESS).is_null();
        if VirtualFree(at as *mut c_void, 0, MEM_RELEASE).is_err() {
            return 0;
        }
        // (The part behind first. If somebody was quicker, there is no pool any more, and the engine cannot begin without one.)
        let there = reserve(at + front) && block.map(from, front, at);
        if !there {
            let _ = VirtualFree((at + front) as *mut c_void, 0, MEM_RELEASE);
            assert!(reserve(at), "the addresses of what is streamed are gone");
            tracing::warn!("viceh-lpages: what is streamed lies in ordinary pages");
            return 0;
        }
    }
    tracing::info!("viceh-lpages: the first {} MiB of the pool of what is streamed lie in large pages", front >> 20);
    front
}

/// A stretch for our own allocator: where it is and its size.
pub(crate) fn for_ours() -> Option<(usize, usize)> {
    let block = block().filter(|block| block.wanted.ours > 0)?;
    let bytes = ((block.wanted.ours as usize) << 20) / block.page * block.page;
    let at = block.place(bytes, 0)?;
    tracing::info!("viceh-lpages: our own memory begins with {} MiB in large pages", bytes >> 20);
    Some((at, bytes))
}

/// Moves the program at `base` into large pages too, if that is asked for.
///
/// # Safety
/// As [`super::viceh_image::moves`].
pub(crate) unsafe fn takes_the_program(base: usize) {
    let Some(block) = block().filter(|block| block.program > 0) else { return };
    // SAFETY: the caller's; the section is ours, and its beginning is kept for this.
    match unsafe { super::viceh_image::moves(base, block.section as *mut c_void, 0, block.program, block.page) } {
        Ok(how) => {
            tracing::info!("viceh-image: the program lies in large pages: {how}");
            if let Err(why) = super::viceh_late::install() {
                tracing::warn!("viceh-image: mods that change the program while it runs cannot do that: {why}");
            }
        }
        Err(why) => tracing::warn!("viceh-image: the program stays where it was: {why}"),
    }
}

/// Whether the player wants them: only then does anything say how many there are.
pub(crate) fn asked() -> bool {
    wanted().is_some()
}

/// Bytes in large pages that are in use, and all that were handed over (none, if it came to nothing). Windows counts them neither to what the game has in
/// use nor to what it has asked for, and they are gone for everybody else all the same.
pub(crate) fn held() -> [u64; 2] {
    if !asked() {
        return [0; 2];
    }
    block().map_or([0; 2], |block| [block.next.load(Relaxed), block.bytes].map(|bytes| bytes as u64))
}

/// For the log, if they were asked for.
pub(crate) fn line() -> Option<String> {
    let block = block()?;
    let mib = |bytes: usize| bytes >> 20;
    Some(format!("viceh-lpages: {} of {} MiB in large pages are dealt out, {} MiB of heaps that were to be are in ordinary ones; others changed {} pages of the program, in {:.1} ms at the most", mib(block.next.load(Relaxed)), mib(block.bytes), LEFT.load(Relaxed) >> 20, super::viceh_image::CHANGED.load(Relaxed), super::viceh_image::LONGEST.load(Relaxed) as f64 / 1000.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_heaps_are_not_rounded_up() {
        const PAGE: usize = 2 << 20;
        assert_eq!(whole(64 << 10, PAGE), None);
        assert_eq!(whole(PAGE, PAGE), Some(PAGE));
        assert_eq!(whole(PAGE + 1, PAGE), None);
        assert_eq!(whole((31 << 20) + 5, PAGE), Some(32 << 20));
        assert_eq!(whole(usize::MAX, PAGE), None);
    }

    #[test]
    fn a_block_is_dealt_out_once() {
        const PAGE: usize = 2 << 20;
        let block = Block { section: 0, bytes: 8 * PAGE, page: PAGE, next: AtomicUsize::new(PAGE), wanted: Wanted::default(), program: PAGE, heaps: AtomicUsize::new(0) };
        assert_eq!((block.take(PAGE), block.take(2 * PAGE), block.take(5 * PAGE)), (Some(PAGE), Some(2 * PAGE), None));
        assert_eq!(block.take(4 * PAGE), Some(4 * PAGE), "a smaller one still fits");
        assert_eq!((block.take(PAGE), block.take(usize::MAX)), (None, None));
    }

    #[test]
    fn what_is_wanted_is_read_as_written() {
        assert_eq!(Wanted::read(" On "), Some(Wanted::USUAL));
        assert_eq!(Wanted::read("program, heaps"), Some(Wanted { program: true, heaps: Wanted::USUAL.heaps, ..Wanted::default() }));
        assert_eq!(Wanted::read("streamed512,ours64"), Some(Wanted { streamed: 512, ours: 64, ..Wanted::default() }));
        assert!(["2560", "program1", "heap", "heaps-1", "ours99999", "heaps,,ours", "yes"].iter().all(|text| Wanted::read(text).is_none()));
    }

    #[test]
    fn with_little_room_the_most_useful_stays() {
        let all = Wanted { program: true, heaps: 1700, ours: 600, streamed: 1000 };
        assert_eq!(all.within(4000, 180), all);
        assert_eq!(all.within(3000, 180), Wanted { streamed: 520, ..all });
        assert_eq!(all.within(1880, 180), Wanted { ours: 0, streamed: 0, ..all });
        assert_eq!(all.within(100, 180), Wanted { program: false, heaps: 100, ours: 0, streamed: 0 });
        assert_eq!(all.within(0, 180), Wanted::default());
        let most = Wanted { ours: Wanted::OURS, streamed: Wanted::STREAMED, ..Wanted::USUAL };
        assert!(most.mib() + 200 <= (MOST >> 20) as u32, "the helper gives no more");
    }

    #[test]
    fn nobody_gets_them_unasked() {
        if std::env::var_os("VICEH_LARGE_PAGES").is_none() {
            assert_eq!(new(8 << 20, 0, |_, _| panic!("there is nothing to look at")), None);
            assert!(line().is_none() && for_ours().is_none() && !for_the_program());
        }
    }
}
