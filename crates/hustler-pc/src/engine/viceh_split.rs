//! viceh-split: two long recording jobs, each done by two threads.
//!
//! Two of a frame's recording jobs take longer than all others, and most frames wait for one of them alone: the lighting, and the far things of the
//! g-buffer.
//!
//! The far things are a list of what is to be drawn. A second job like the first stands right behind it, and each draws its part of that list. Where the
//! list is cut follows how long both took the frames before. (The engine has such jobs run side by side itself, each thread with its own view.)
//!
//! The engine's function for the lighting is cut in two at a place where no render target is held: a second job stands right behind the first in the frame's list, so the card gets their commands
//! in the same order as before. Both begin like the whole one. The first leaves at the cut, the second goes there at once, after it has set what the
//! first part leaves set in a context.
//!
//! The second one waits twice for the first: before the reflections (which read what the first part writes, and share a table of views whose first use
//! must be the first part's), and before the last passes, which need all of the first part. So neither needs the other's thread: the first never waits.
//!
//! Where to cut, what to set again and what to wait for is from REA's LarpCeption v2 (GPL-3.0-or-later) and those who went on with it, by way of the
//! port base (`subrender.rs`), which cuts it in up to four. More than two bring nothing here: other jobs end the frame then.
//!
//! It is on or off for a whole frame ([`super::viceh_trial`], `divide-light`, `divide-far`).
use std::cell::{Cell, UnsafeCell};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering::*};
use std::sync::{Condvar, Mutex, PoisonError};
use std::time::Instant;

use super::viceh_trial::{self, Trial};

/// A job's record as the engine has it: the event it waits for (nought: none), its function with two arguments, and its kind's number.
#[repr(C, align(64))]
struct Phase {
    waits_for: usize,
    function: usize,
    this: usize,
    argument: u32,
    kind: u32,
    rest: [u64; 4],
}

struct Second(UnsafeCell<Phase>);
// SAFETY: the render thread writes it, and only while neither part is queued or runs ([`Pair::at_work`]).
unsafe impl Sync for Second {}

/// A job that is done in two parts.
struct Pair {
    /// The kind's number, and the engine's function for it.
    kind: u32,
    function: usize,
    what: Trial,
    second: Second,
    /// The parts of this frame that are not done, a bit for each.
    at_work: AtomicUsize,
    /// The engine's record of the job that is cut this frame, until its first part begins.
    first: AtomicUsize,
}

impl Pair {
    const fn new(kind: u32, function: usize, what: Trial) -> Pair {
        let second = Second(UnsafeCell::new(Phase { waits_for: 0, function: 0, this: 0, argument: 0, kind, rest: [0; 4] }));
        Pair { kind, function, what, second, at_work: AtomicUsize::new(0), first: AtomicUsize::new(0) }
    }
    fn at(&self) -> usize {
        self.second.0.get() as usize
    }
}

const LIGHTING: usize = 0;
const FAR_THINGS: usize = 1;
pub(super) const PAIRS: usize = 2;
static ALL: [Pair; PAIRS] = [Pair::new(1, 0x15B_4AA0, Trial::DivideLight), Pair::new(0x45, 0xDC_0120, Trial::DivideFar)];

/// The lighting's function without its first jump.
const BODY: usize = 0x15B_4AB0;
/// Where the second part begins, and where every part ends.
const CUT: usize = 0x15B_5C3C;
const END: usize = 0x15B_6D84;

static BASE: AtomicUsize = AtomicUsize::new(0);
static READY: AtomicBool = AtomicBool::new(false);
static FREE: AtomicUsize = AtomicUsize::new(0);

/// How far the lighting's first part is.
const BEFORE_REFLECTIONS: usize = 1;
const DONE: usize = 2;
static FAR: AtomicUsize = AtomicUsize::new(0);
static MOVES: (Mutex<()>, Condvar) = (Mutex::new(()), Condvar::new());

/// So many thousandths of the far things are the first part's, and how long both parts took last (microseconds).
static SHARE: AtomicUsize = AtomicUsize::new(500);
static TOOK: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];

thread_local! {
    /// Which part of the lighting the calling thread records (nought: none), and of the far things; and how long it has waited for the other (microseconds).
    static PART: Cell<usize> = const { Cell::new(0) };
    static LIST_PART: Cell<usize> = const { Cell::new(0) };
    static STOOD: Cell<u32> = const { Cell::new(0) };
}

fn tell() {
    drop(MOVES.0.lock().unwrap_or_else(PoisonError::into_inner));
    MOVES.1.notify_all();
}

fn is_far(far: usize) {
    if FAR.fetch_max(far, AcqRel) < far {
        tell();
    }
}

/// A second part waits for its first.
fn wait_until(there: impl Fn() -> bool) {
    if there() {
        return;
    }
    let from = Instant::now();
    let mut held = MOVES.0.lock().unwrap_or_else(PoisonError::into_inner);
    while !there() {
        held = MOVES.1.wait(held).unwrap_or_else(PoisonError::into_inner);
    }
    drop(held);
    STOOD.set(STOOD.get().saturating_add(from.elapsed().as_micros() as u32));
}

/// The lighting's second part waits until the first is so far.
fn wait_for(far: usize) {
    if PART.get() == 2 {
        wait_until(|| FAR.load(Acquire) >= far);
    }
}

/// Which job's second part this record of the engine's is, if it is one.
pub(super) fn second_of(phase: usize) -> Option<usize> {
    ALL.iter().position(|pair| pair.at() == phase)
}

/// Whether a second part can be taken ahead of its turn: somebody records the first.
pub(super) fn first_has_begun(pair: usize) -> bool {
    ALL[pair].first.load(Acquire) == 0
}

/// How long the calling thread waited for the other part in the job it did last (microseconds).
pub(super) fn stood() -> u32 {
    STOOD.replace(0)
}

/// Records a job, by `f`.
pub(super) fn record<T>(phase: usize, f: impl FnOnce() -> T) -> T {
    let (n, part) = if let Some(n) = second_of(phase) {
        // (The engine has whoever takes the first wait until all is known of it.)
        wait_until(|| first_has_begun(n));
        (n, 2)
    } else if let Some(n) = ALL.iter().position(|p| phase != 0 && p.first.load(Relaxed) == phase && p.first.compare_exchange(phase, 0, AcqRel, Relaxed).is_ok()) {
        tell();
        (n, 1)
    } else {
        return f();
    };
    /// (However the job ends: nobody may be left waiting.)
    struct Ends(usize, usize, Instant);
    impl Drop for Ends {
        fn drop(&mut self) {
            let Ends(n, part, began) = *self;
            if n == LIGHTING {
                if part == 1 {
                    is_far(DONE);
                }
                PART.set(0);
            } else {
                LIST_PART.set(0);
                TOOK[part - 1].store(began.elapsed().as_micros() as u32, Relaxed);
            }
            if ALL[n].at_work.fetch_and(!part, AcqRel) == part && n == FAR_THINGS {
                SHARE.store(share(SHARE.load(Relaxed), TOOK.each_ref().map(|t| t.load(Relaxed))), Relaxed);
            }
        }
    }
    if n == LIGHTING { PART.set(part) } else { LIST_PART.set(part) }
    let _ends = Ends(n, part, Instant::now());
    f()
}

/// The first part's share for the next frame, after both took so long: a little less for whoever took longer.
fn share(now: usize, took: [u32; 2]) -> usize {
    let (most, least) = (took[0].max(took[1]), took[0].min(took[1]));
    if most - least <= most / 16 {
        now
    } else if took[0] > took[1] {
        (now - 10).max(200)
    } else {
        (now + 10).min(800)
    }
}

/// The render thread is about to give out the jobs of the list at `list`: puts the second parts behind the first ones.
///
/// # Safety
/// The engine's list of a frame's jobs, which only the calling thread touches now.
pub(super) unsafe fn divide(list: usize) {
    if !READY.load(Acquire) || list == 0 {
        return;
    }
    for pair in ALL.iter().filter(|pair| viceh_trial::on(pair.what)) {
        // SAFETY: by contract.
        unsafe { insert(pair, list, BASE.load(Relaxed)) };
    }
}

/// Whether it did.
///
/// # Safety
/// See [`divide`].
unsafe fn insert(pair: &Pair, list: usize, base: usize) -> bool {
    const LEN: usize = 128;
    // SAFETY (all of it): by contract; a ring of 128 records, where it is written next, where it was read last, and how many there are.
    unsafe {
        let slots = (list + 0x50) as *mut usize;
        let (write, read, count) = ((list + 0x450) as *mut u32, ((list + 0x454) as *const u32).read() as usize, (list + 0x458) as *mut u32);
        let n = count.read() as usize;
        if !(4..LEN - 7).contains(&n) || (read + n) % LEN != write.read() as usize % LEN {
            return false;
        }
        // (Only where the jobs go to several threads.)
        let how = ((list + 0x530) as *const usize).read();
        if how == 0 || ((how + 4) as *const u32).read() == 0x8000_0000 {
            return false;
        }
        let at = |k: usize| slots.add((read + 1 + k) % LEN);
        let is_it = |phase: usize| {
            phase != 0 && {
                let p = &*(phase as *const Phase);
                p.function == base + pair.function && p.kind == pair.kind
            }
        };
        let Some(first) = (0..n).find(|&k| is_it(at(k).read())) else { return false };
        // Both parts of the frame before are done, or this one stays whole.
        if pair.at_work.compare_exchange(0, 3, AcqRel, Acquire).is_err() {
            return false;
        }
        let whole = at(first).read();
        let p = &*(whole as *const Phase);
        let function = if pair.kind == ALL[LIGHTING].kind { second_part as *const () as usize } else { p.function };
        pair.second.0.get().write(Phase { waits_for: 0, function, this: p.this, argument: p.argument, kind: pair.kind, rest: [0; 4] });
        if pair.kind == ALL[LIGHTING].kind {
            *WEIGHTS.lock().unwrap_or_else(PoisonError::into_inner) = None;
            FAR.store(0, Release);
        } else {
            CUT_AT.store(SHARE.load(Relaxed), Relaxed);
        }
        pair.first.store(whole, Release);
        for k in (first + 1..n).rev() {
            at(k + 1).write(at(k).read());
        }
        at(first + 1).write(pair.at());
        write.write((write.read() + 1) % LEN as u32);
        count.write(n as u32 + 1);
        true
    }
}

extern "system" fn second_part(this: usize, argument: u32) -> u64 {
    // SAFETY: the engine's function, with its arguments; its bytes were compared.
    unsafe { std::mem::transmute::<usize, extern "system" fn(usize, u32) -> u64>(BASE.load(Relaxed) + BODY)(this, argument) }
}

/// In place of the function that puts a done job's record back for another use: the second part's is ours.
extern "system" fn free(manager: usize, phase: usize) -> u64 {
    if second_of(phase).is_some() {
        // SAFETY: what the engine's own does besides.
        unsafe { ((super::thread_block() + 0x10E8) as *mut usize).write(0) };
        return 0;
    }
    // SAFETY: the function this stands in for, with its arguments.
    unsafe { std::mem::transmute::<usize, extern "system" fn(usize, usize) -> u64>(FREE.load(Acquire))(manager, phase) }
}

/// Where the far things of this frame are cut (thousandths).
static CUT_AT: AtomicUsize = AtomicUsize::new(500);
static DRAWS: AtomicUsize = AtomicUsize::new(0);
/// What is to be drawn: how many, and the first of them.
const COUNT: usize = 0x24;
const THINGS: usize = 0x28;
const THING: usize = 32;

type Draw = extern "system" fn(*const u8, usize, usize, usize, usize, usize, usize, usize) -> u64;

/// Which of `n` things a part draws: the first of them, and how many.
fn part_of(n: usize, part: usize, cut: usize) -> (usize, usize) {
    let cut = n * cut / 1000;
    if part == 1 { (0, cut) } else { (cut, n - cut) }
}

/// In place of the function that draws the things of a list. (It reads their number and their place there, and nothing else.)
extern "system" fn draw_list(list: *const u8, a: usize, b: usize, c: usize, d: usize, e: usize, f: usize, g: usize) -> u64 {
    // SAFETY: the function this stands in for.
    let draw = unsafe { std::mem::transmute::<usize, Draw>(DRAWS.load(Acquire)) };
    let part = LIST_PART.get();
    if part == 0 {
        return draw(list, a, b, c, d, e, f, g);
    }
    // SAFETY: the engine's list, which stays as it is while this frame is recorded.
    let (n, things) = unsafe { (list.add(COUNT).cast::<i32>().read_unaligned(), list.add(THINGS).cast::<usize>().read_unaligned()) };
    let (from, count) = part_of(n.max(0) as usize, part, CUT_AT.load(Relaxed));
    let mut own = [0usize; 8];
    let at = own.as_mut_ptr().cast::<u8>();
    // SAFETY: both lie within it.
    unsafe {
        at.add(COUNT).cast::<i32>().write_unaligned(count as i32);
        at.add(THINGS).cast::<usize>().write_unaligned(things + from * THING);
    }
    // (What a thing draws lists of its own for is drawn whole.)
    LIST_PART.set(0);
    let answer = draw(at, a, b, c, d, e, f, g);
    LIST_PART.set(part);
    answer
}

// The lighting's view is one of the engine's objects, which it changes while it records (its matrices, its jitter). Each part has a copy.
const VIEW: usize = 0x730;
#[repr(align(64))]
struct View(UnsafeCell<[u8; VIEW]>);
// SAFETY: a part's thread has its own; [`Pair::at_work`] keeps the next frame's off.
unsafe impl Sync for View {}
static VIEWS: [View; 2] = [const { View(UnsafeCell::new([0; VIEW])) }; 2];

extern "C" fn view_of_part(engines: usize) -> usize {
    let part = PART.get();
    if part == 0 || engines == 0 {
        return 0;
    }
    let ours = VIEWS[part - 1].0.get();
    // SAFETY: the engine's object is so long, and nobody writes it while the parts have copies.
    unsafe { ours.write((engines as *const [u8; VIEW]).read()) };
    ours as usize
}

/// The calling thread's context of the engine's (nought: none).
///
/// # Safety
/// A recording thread of the engine's.
unsafe fn context() -> usize {
    // SAFETY: by contract.
    unsafe { ((super::thread_block() + 0x12A8) as *const usize).read() }
}

/// Binds a block of constants that never changes, as the engine does.
///
/// # Safety
/// `context` is the calling thread's, `number` the place of the block's number in the program, and `block` its own.
unsafe fn bind_block(base: usize, context: usize, number: usize, block: usize) {
    const FIRST_SLOT: usize = 0x5540;
    const MARKS: usize = 0x70C0;
    // SAFETY: by contract; the slot is one there is.
    unsafe {
        let id = u32::from(((base + number) as *const u16).read());
        let slot = (id >> 2) as usize;
        if id == 0 || slot >= (MARKS - FIRST_SLOT) / 8 {
            return;
        }
        let cell = (context + FIRST_SLOT + slot * 8) as *mut u64;
        if cell.read() != (base + block) as u64 {
            cell.write((base + block) as u64);
            let changed = (context + 0x20) as *mut u64;
            changed.write(changed.read() | 0x1000 << (id & 3));
            std::mem::transmute::<usize, Say>(base + SAY.0)(context, id, 0);
            ((context + MARKS + slot * 2) as *mut u16).write(0);
        }
    }
}

/// At the first mark of the function: the second part sets what the first leaves set, and goes to the cut.
extern "C" fn at_begin() -> usize {
    if PART.get() != 2 {
        return 0;
    }
    let base = BASE.load(Relaxed);
    // SAFETY: a recording thread, whose context the function has just made ready. None of these draws or writes anything threads share.
    unsafe {
        let thread = super::thread_block();
        ((thread + 0x973) as *mut u8).write(1);
        ((thread + 0x974) as *mut u32).write_unaligned(0);
        ((thread + 0x9A0) as *mut u32).write(0);
        ((thread + 0x9A4) as *mut [u8; 2]).write([1, 0]);
        let context = context();
        if context != 0 {
            std::mem::transmute::<usize, extern "system" fn(usize)>(base + 0x50D_0D10)(context);
            bind_block(base, context, 0x876_A790, 0x876_A750);
            bind_block(base, context, 0x876_F2E0, 0x876_F2A0);
        }
        for set in [0x50C_CB70, 0x1D_9C50, 0x1D_9CF0, 0x357_4440] {
            std::mem::transmute::<usize, extern "system" fn()>(base + set)();
        }
    }
    base + CUT
}

/// At the cut: the first part goes to the end.
extern "C" fn at_cut() -> usize {
    if PART.get() != 1 {
        return 0;
    }
    is_far(DONE);
    BASE.load(Relaxed) + END
}

type Mark = extern "system" fn(usize, u32) -> u64;

/// # Safety
/// The arguments of the engine's call this stands in for.
unsafe fn mark(context: usize, number: u32) -> u64 {
    // SAFETY: by contract.
    unsafe { std::mem::transmute::<usize, Mark>(MARK.load(Relaxed))(context, number) }
}

extern "system" fn past_the_first_reflections(context: usize, number: u32) -> u64 {
    if PART.get() == 1 {
        is_far(BEFORE_REFLECTIONS);
    }
    // SAFETY: the call's own.
    unsafe { mark(context, number) }
}

extern "system" fn before_the_last_passes(context: usize, number: u32) -> u64 {
    wait_for(DONE);
    // SAFETY: the call's own.
    unsafe { mark(context, number) }
}

extern "system" fn light_the_reflections() -> u64 {
    wait_for(BEFORE_REFLECTIONS);
    // SAFETY: the function the call was to.
    unsafe { std::mem::transmute::<usize, extern "system" fn() -> u64>(BASE.load(Relaxed) + 0x359_A320)() }
}

// With a mirror in sight the first part gives its context some weights which a pass of the second needs in its own.
const WEIGHTS_LEN: usize = 48;
static WEIGHTS: Mutex<Option<(u32, [u8; WEIGHTS_LEN])>> = Mutex::new(None);
type Give = extern "system" fn(usize, u32, *const u8, usize) -> usize;
type Say = extern "system" fn(usize, u32, usize);
const GIVE: (usize, &[u8]) = (0x4E3_D460, &[0x48, 0x81, 0xC1, 0x80, 0x27, 0x01, 0x00, 0xE9, 0x54, 0xA4, 0x1F, 0xFB]);
const SAY: (usize, &[u8]) = (0x4DA_8E20, &[0x0F, 0xB7, 0xD2, 0x41, 0xB1, 0x01, 0xC1, 0xEA, 0x02, 0xE9, 0xE2, 0xDC, 0x25, 0xFB]);

extern "system" fn give_weights(context: usize, number: u32, from: *const u8, len: usize) -> usize {
    if PART.get() == 1 && len == WEIGHTS_LEN && !from.is_null() && number != 0 && number >> 2 < (0x70C0 - 0x5540) / 8 {
        // SAFETY: so many bytes on the caller's stack.
        *WEIGHTS.lock().unwrap_or_else(PoisonError::into_inner) = Some((number, unsafe { from.cast::<[u8; WEIGHTS_LEN]>().read_unaligned() }));
    }
    // SAFETY: the function the call was to, with its arguments.
    unsafe { std::mem::transmute::<usize, Give>(BASE.load(Relaxed) + GIVE.0)(context, number, from, len) }
}

extern "system" fn resolve_the_mirror(a: usize, b: usize, c: usize, d: usize) -> u64 {
    let base = BASE.load(Relaxed);
    if PART.get() == 2 {
        wait_for(BEFORE_REFLECTIONS);
        let weights = WEIGHTS.lock().unwrap_or_else(PoisonError::into_inner).take();
        // SAFETY: a recording thread, and the engine's functions as it calls them for these.
        unsafe {
            let context = context();
            if let Some((number, bytes)) = weights.filter(|_| context != 0) {
                let there = std::mem::transmute::<usize, Give>(base + GIVE.0)(context, number, bytes.as_ptr(), WEIGHTS_LEN);
                std::mem::transmute::<usize, Say>(base + SAY.0)(context, number, there);
                ((context + 0x70C0 + (number >> 2) as usize * 2) as *mut u16).write(0);
            }
        }
    }
    // SAFETY: the function the call was to, with its arguments.
    unsafe { std::mem::transmute::<usize, extern "system" fn(usize, usize, usize, usize) -> u64>(base + 0x329_8510)(a, b, c, d) }
}

static MARK: AtomicUsize = AtomicUsize::new(0);
static SET_VIEW: AtomicUsize = AtomicUsize::new(0);
static AFTER_BEGIN: AtomicUsize = AtomicUsize::new(0);
static AFTER_CUT: AtomicUsize = AtomicUsize::new(0);

unsafe extern "C" {
    fn viceh_split_view();
    fn viceh_split_begin();
    fn viceh_split_cut();
}

// The first stands in for a call: the engine keeps the view's address on its stack too (0x98 there, 8 more behind the return address).
// The two others are jumped to from where a call was. They ask where to go on: there, or, for nought, they do the call and go back behind it.
std::arch::global_asm!(
    "
    .globl viceh_split_view
viceh_split_view:
    push rcx
    sub rsp, 0x20
    call {view}
    add rsp, 0x20
    pop rcx
    test rax, rax
    jz 1f
    mov rcx, rax
    mov [rsp + 0xa0], rax
1:
    jmp qword ptr [rip + {set_view}]

    .macro viceh_split_at name, ask, back
    .globl \\name
\\name:
    push rcx
    push rdx
    push r8
    push r9
    sub rsp, 0x60
    movups [rsp + 0x20], xmm0
    movups [rsp + 0x30], xmm1
    movups [rsp + 0x40], xmm2
    movups [rsp + 0x50], xmm3
    call \\ask
    movups xmm0, [rsp + 0x20]
    movups xmm1, [rsp + 0x30]
    movups xmm2, [rsp + 0x40]
    movups xmm3, [rsp + 0x50]
    add rsp, 0x60
    pop r9
    pop r8
    pop rdx
    pop rcx
    test rax, rax
    jnz 1f
    call qword ptr [rip + {mark}]
    jmp qword ptr [rip + \\back]
1:
    .endm

    viceh_split_at viceh_split_begin, {begin}, {after_begin}
    mov rdi, rbx
    jmp rax

    viceh_split_at viceh_split_cut, {cut}, {after_cut}
    jmp rax
    ",
    view = sym view_of_part,
    set_view = sym SET_VIEW,
    mark = sym MARK,
    begin = sym at_begin,
    after_begin = sym AFTER_BEGIN,
    cut = sym at_cut,
    after_cut = sym AFTER_CUT,
);

/// A call of the engine's in this function, by its place and bytes.
type Site = (usize, [u8; 5]);
const VIEW_SITE: Site = (0x15B_4B3A, [0xE8, 0xA1, 0xF3, 0xA4, 0x03]);
const BEGIN_SITE: Site = (0x15B_4B71, [0xE8, 0xDA, 0x4E, 0xDB, 0xFE]);
const PAST_SITE: Site = (0x15B_58AE, [0xE8, 0x9D, 0x41, 0xDB, 0xFE]);
const CUT_SITE: Site = (0x15B_5C66, [0xE8, 0xE5, 0x3D, 0xDB, 0xFE]);
const MIRROR_SITE: Site = (0x15B_6207, [0xE8, 0x04, 0x23, 0xCE, 0x01]);
const REFLECTIONS_SITE: Site = (0x15B_62EB, [0xE8, 0x30, 0x40, 0xFE, 0x01]);
const LAST_SITE: Site = (0x15B_644A, [0xE8, 0x01, 0x36, 0xDB, 0xFE]);
const WEIGHTS_SITE: Site = (0x25E_852E, [0xE8, 0x2D, 0x4F, 0x85, 0x02]);
const SITES: [Site; 8] = [VIEW_SITE, BEGIN_SITE, PAST_SITE, CUT_SITE, MIRROR_SITE, REFLECTIONS_SITE, LAST_SITE, WEIGHTS_SITE];

const FREE_AT: usize = 0x4EA_5B20;
const FREE_ENTRY: [u8; 7] = [0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x20];
/// Other code this relies on.
const DRAWS_AT: usize = 0x13_9BB0;
const DRAWS_ENTRY: [u8; 8] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54];
const RELIED_ON: [(usize, &[u8]); 14] = [
    GIVE,
    SAY,
    (FREE_AT, &FREE_ENTRY),
    (DRAWS_AT, &DRAWS_ENTRY),
    // `movsxd rdi, [r15 + 24h]`, twice `mov rax, [r15 + 28h]`, and `add r14, 20h`.
    (0x13_9CB8, &[0x49, 0x63, 0x7F, 0x24]),
    (0x13_9D18, &[0x49, 0x8B, 0x47, 0x28]),
    (0x13_9EEC, &[0x49, 0x83, 0xC6, 0x20]),
    (0xDC_0120, &[0xE9, 0x0B, 0x00, 0x00, 0x00]),
    (0x4EA_5B43, &[0x48, 0xC7, 0x80, 0xE8, 0x10, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00]),
    (BODY, &[0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54]),
    (0x15B_4B2B, &[0x48, 0x8D, 0x8B, 0x80, 0x07, 0x00, 0x00, 0x48, 0x89, 0x8C, 0x24, 0x98, 0x00, 0x00, 0x00]),
    (CUT, &[0x8B, 0x05, 0xEA, 0x2E, 0x85, 0x05]),
    (END, &[0xE8, 0xF7, 0x65, 0xA7, 0x00, 0xE8, 0xD2, 0xD3, 0xA4, 0x03]),
    (0x25E_8533, &[0x48, 0x89, 0xF9, 0x89, 0xF2, 0x49, 0x89, 0xC0, 0xE8, 0xE0, 0x08, 0x7C, 0x02, 0x66, 0xC7, 0x84, 0x5F, 0xC0, 0x70, 0x00, 0x00, 0x00, 0x00]),
];

/// # Safety
/// See [`super::install`].
pub(super) unsafe fn install(base: usize) -> Result<(), String> {
    const WHAT: &str = "long jobs in two parts";
    let sites = SITES.iter().map(|(rva, bytes)| (*rva, &bytes[..]));
    for (rva, bytes) in sites.chain(RELIED_ON) {
        // SAFETY: the program is mapped there.
        if unsafe { std::slice::from_raw_parts((base + rva) as *const u8, bytes.len()) } != bytes {
            return Err(format!("the engine: {WHAT}: other code at +{rva:#x}"));
        }
    }
    BASE.store(base, Relaxed);
    MARK.store(base + 0x36_9A50, Relaxed);
    SET_VIEW.store(base + 0x500_3EE0, Relaxed);
    AFTER_BEGIN.store(base + BEGIN_SITE.0 + 5, Relaxed);
    AFTER_CUT.store(base + CUT_SITE.0 + 5, Relaxed);
    let failed = |rva: usize| move |e| format!("the engine: {WHAT} at +{rva:#x}: {e}");
    // SAFETY (all of it): by contract, and the bytes were compared; ours take what the engine's do.
    unsafe {
        larp_loader::detour(base + DRAWS_AT, &DRAWS_ENTRY, &[], draw_list as *const () as usize, &DRAWS).map_err(failed(DRAWS_AT))?;
        larp_loader::detour(base + FREE_AT, &FREE_ENTRY, &[], free as *const () as usize, &FREE).map_err(failed(FREE_AT))?;
        for ((rva, bytes), ours) in [
            (VIEW_SITE, viceh_split_view as *const () as usize),
            (PAST_SITE, past_the_first_reflections as *const () as usize),
            (MIRROR_SITE, resolve_the_mirror as *const () as usize),
            (REFLECTIONS_SITE, light_the_reflections as *const () as usize),
            (LAST_SITE, before_the_last_passes as *const () as usize),
            (WEIGHTS_SITE, give_weights as *const () as usize),
        ] {
            larp_loader::call_site(base + rva, &bytes, ours).map_err(failed(rva))?;
        }
        for ((rva, bytes), ours) in [(BEGIN_SITE, viceh_split_begin as *const () as usize), (CUT_SITE, viceh_split_cut as *const () as usize)] {
            larp_loader::replace(base + rva, &bytes, ours).map_err(failed(rva))?;
        }
    }
    READY.store(true, Release);
    tracing::info!("viceh-split: the lighting and the far things can be recorded in two parts");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// The parts' state is one for the process.
    static ALONE: Mutex<()> = Mutex::new(());

    #[repr(C, align(8))]
    struct List([u64; 0x540 / 8]);

    impl List {
        fn new(read: usize, jobs: &[usize], how: &[u32; 2]) -> Box<List> {
            let mut l = Box::new(List([0; 0x540 / 8]));
            for (k, &job) in jobs.iter().enumerate() {
                l.0[0x50 / 8 + (read + 1 + k) % 128] = job as u64;
            }
            l.0[0x450 / 8] = (read as u64) << 32 | ((read + jobs.len()) % 128) as u64;
            l.0[0x458 / 8] = jobs.len() as u64;
            l.0[0x530 / 8] = std::ptr::from_ref(how) as u64;
            l
        }
        fn jobs(&self) -> Vec<usize> {
            let read = (self.0[0x450 / 8] >> 32) as usize;
            (0..self.0[0x458 / 8] as usize).map(|k| self.0[0x50 / 8 + (read + 1 + k) % 128] as usize).collect()
        }
        fn at(&self) -> usize {
            self.0.as_ptr() as usize
        }
    }

    fn phase(function: usize, kind: u32) -> Box<Phase> {
        Box::new(Phase { waits_for: 0, function, this: 0x7700, argument: 3, kind, rest: [0; 4] })
    }

    #[test]
    fn the_second_part_stands_right_behind_the_first_and_a_frame_under_way_is_left_alone() {
        let _alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);
        const BASE: usize = 0x10_0000_0000;
        for (n, pair) in ALL.iter().enumerate() {
            let one = || phase(BASE + pair.function, pair.kind);
            let jobs = [phase(BASE, 40), one(), phase(BASE + 8, 41), one(), phase(BASE + 16, 42)];
            let at = jobs.each_ref().map(|j| std::ptr::from_ref(&**j) as usize);
            let parts = || (PART.get(), LIST_PART.get());
            let is = |part| if n == LIGHTING { (part, 0) } else { (0, part) };
            // (The ring's end lies in the middle of them, and then at the place of the second part.)
            for read in [0, 124, 125, 126] {
                let l = List::new(read, &at, &[0, 0]);
                assert!(unsafe { insert(pair, l.at(), BASE) });
                assert_eq!(l.jobs(), [at[0], at[1], pair.at(), at[2], at[3], at[4]]);
                assert_eq!(l.0[0x450 / 8] as u32 as usize, (read + 6) % 128);
                assert!(!first_has_begun(n) && second_of(pair.at()) == Some(n) && second_of(at[1]).is_none());
                let next = List::new(read, &at, &[0, 0]);
                assert!(!unsafe { insert(pair, next.at(), BASE) }, "nobody has recorded it yet");
                record(at[1], || assert_eq!(parts(), is(1)));
                assert!(first_has_begun(n));
                record(at[3], || assert_eq!(parts(), (0, 0), "another job of that kind is whole"));
                assert!(!unsafe { insert(pair, next.at(), BASE) }, "the second part is not done");
                assert_eq!(next.jobs(), at);
                record(pair.at(), || assert_eq!(parts(), is(2)));
                assert_eq!(parts(), (0, 0));
            }
            assert!(!unsafe { insert(pair, List::new(0, &at, &[0, 0x8000_0000]).at(), BASE) }, "one thread for all");
            assert!(!unsafe { insert(pair, List::new(0, &[at[0], at[2], at[4], at[0]], &[0, 0]).at(), BASE) }, "none of that kind");
            assert_eq!(pair.at_work.load(Relaxed), 0);
        }
    }

    #[test]
    fn the_second_part_waits_for_the_first_however_that_ends() {
        let _alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);
        for fails in [false, true] {
            FAR.store(0, Release);
            ALL[LIGHTING].first.store(0x40, Release);
            std::thread::scope(|s| {
                s.spawn(|| {
                    record(ALL[LIGHTING].at(), || {
                        assert!(first_has_begun(LIGHTING));
                        wait_for(BEFORE_REFLECTIONS);
                        assert!(FAR.load(Acquire) >= BEFORE_REFLECTIONS);
                        wait_for(DONE);
                        assert_eq!(FAR.load(Acquire), DONE);
                    });
                    assert!(stood() >= 15_000 && stood() == 0);
                });
                let first = s.spawn(move || {
                    let _ = std::panic::catch_unwind(|| record(0x40, || {
                        std::thread::sleep(Duration::from_millis(20));
                        assert!(!fails, "on purpose");
                        is_far(BEFORE_REFLECTIONS);
                        std::thread::sleep(Duration::from_millis(5));
                    }));
                    assert_eq!(PART.get(), 0);
                });
                first.join().unwrap();
            });
        }
    }

    #[test]
    fn both_parts_together_draw_every_thing_once_and_in_order() {
        static DRAWN: Mutex<Vec<(usize, usize)>> = Mutex::new(Vec::new());
        extern "system" fn engines(list: *const u8, a: usize, _: usize, _: usize, _: usize, _: usize, _: usize, g: usize) -> u64 {
            assert_eq!((a, g, LIST_PART.get()), (3, 9, 0));
            let (n, at) = unsafe { (list.add(COUNT).cast::<i32>().read_unaligned(), list.add(THINGS).cast::<usize>().read_unaligned()) };
            DRAWN.lock().unwrap().extend((0..n as usize).map(|k| (at + k * THING, 0)));
            7
        }
        let _alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);
        DRAWS.store(engines as *const () as usize, Release);
        for (n, cut) in [(0, 500), (1, 500), (7, 200), (1000, 333), (1000, 800)] {
            CUT_AT.store(cut, Relaxed);
            let mut list = [0usize; 12];
            let at = list.as_mut_ptr().cast::<u8>();
            unsafe {
                at.add(COUNT).cast::<i32>().write_unaligned(n);
                at.add(THINGS).cast::<usize>().write_unaligned(0x1000);
            }
            for parts in [&[0][..], &[1, 2]] {
                for &part in parts {
                    LIST_PART.set(part);
                    assert_eq!(draw_list(at, 3, 0, 0, 0, 0, 0, 9), 7);
                    assert_eq!(LIST_PART.replace(0), part);
                }
                let drawn = std::mem::take(&mut *DRAWN.lock().unwrap());
                assert_eq!(drawn, (0..n as usize).map(|k| (0x1000 + k * THING, 0)).collect::<Vec<_>>());
            }
        }
        CUT_AT.store(500, Relaxed);
    }

    #[test]
    fn the_cut_moves_until_both_take_as_long() {
        // The first things take three times as long as the others.
        let mut now = 500;
        for _ in 0..200 {
            let first = if now < 300 { 3 * now } else { 600 + now } as u32;
            now = share(now, [first, 1600 - first]);
        }
        assert!((240..=290).contains(&now), "{now}");
        assert_eq!([share(500, [1000, 1010]), share(200, [9, 1]), share(800, [1, 9])], [500, 200, 800]);
    }
}
