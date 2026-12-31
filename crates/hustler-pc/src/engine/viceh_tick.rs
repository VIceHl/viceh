//! viceh-tick: the game's next update begins once the recording threads are through with the frame before, or [`MOST`] later.
//!
//! The engine updates frame N+1 while frame N is recorded. On the console each has processors of its own. Here both want all of them, and in long
//! frames the recording, which the picture waits for, stands behind work nobody waits for yet. A trial (`tick-late`); without it, `VICEH_GRAPH`
//! and `VICEH_RING`, which get the update as a line of its own, nothing of the engine is changed.
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering::*};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use larp_game::hooks::{Function, Hooks};
use windows_sys::Win32::System::Diagnostics::Debug::RtlCaptureStackBackTrace;
use windows_sys::Win32::System::Threading::{WaitOnAddress, WakeByAddressAll};

use super::viceh_trial::{self, Trial};
use crate::render::viceh_seen;

/// So long the update waits at the most.
const MOST: Duration = Duration::from_millis(3);

/// Recording threads with a job in hand.
static AT_WORK: AtomicU32 = AtomicU32::new(0);
static TICK: AtomicUsize = AtomicUsize::new(0);
/// Somebody may wait for them: only then are they counted.
static TRIED: AtomicBool = AtomicBool::new(false);

/// `f` records a job of the ring's.
pub(super) fn records<T>(f: impl FnOnce() -> T) -> T {
    if !TRIED.load(Relaxed) {
        return f();
    }
    AT_WORK.fetch_add(1, AcqRel);
    let answer = f();
    if AT_WORK.fetch_sub(1, AcqRel) == 1 {
        // SAFETY: the address of a static.
        unsafe { WakeByAddressAll(AT_WORK.as_ptr().cast()) };
    }
    answer
}

fn wait() {
    let began = Instant::now();
    loop {
        let (now, gone) = (AT_WORK.load(Acquire), began.elapsed());
        if now == 0 || gone >= MOST {
            return;
        }
        // SAFETY: live values of four bytes; it only reads them. (Woken when the last is done; else it looks again after a millisecond.)
        unsafe { WaitOnAddress(AT_WORK.as_ptr().cast(), (&raw const now).cast(), 4, 1) };
    }
}

/// What of the game's is looked at while the ring is on, by its place in the image and its size. For a few hundred milliseconds now and then the updates of a
/// drive leave the simulation out and the camera stands. The update runs its last part only while the first two are nought.
/// (The game keeps a list of who wants it paused, [`Pauses`]; its timer sets these two by it.)
const LOOKED_AT: [(&str, usize, usize); 5] =
    [("paused", 0xABB_E2E0, 1), ("paused too", 0xABB_E2E1, 1), ("the state of the game", 0x98F_828C, 4), ("the state of a change", 0x78C_CAC0, 4), ("a change goes on", 0x9DF_77CC, 1)];
/// Where the image lies; nought: nothing is looked at.
static BASE: AtomicUsize = AtomicUsize::new(0);

/// What they were at the last look, how often each has changed, and the updates so far.
struct Seen {
    values: Option<[u32; 5]>,
    changes: [u32; 5],
    updates: u64,
}
static SEEN: Mutex<Seen> = Mutex::new(Seen { values: None, changes: [0; 5], updates: 0 });

/// So many changes of each are told: it may be a counter.
const TOLD: u32 = 100;

impl Seen {
    /// Which of them changed since the last look, from what to what.
    fn look(&mut self, now: [u32; 5]) -> Vec<(usize, u32, u32)> {
        let Some(before) = self.values.replace(now) else { return Vec::new() };
        let mut changed = Vec::new();
        for i in (0..now.len()).filter(|&i| before[i] != now[i]) {
            self.changes[i] += 1;
            if self.changes[i] <= TOLD {
                changed.push((i, before[i], now[i]));
            }
        }
        changed
    }
}

/// Those who want the game paused, as its timer counts them: places of one size, with a bit for each that is taken. The first byte says of what kind.
struct Pauses {
    places: usize,
    number: usize,
    size: usize,
    taken: usize,
}

impl Pauses {
    /// # Safety
    /// The image of this build lies at `base`.
    unsafe fn at(base: usize) -> Pauses {
        // SAFETY: by contract.
        let word = |rva: usize| unsafe { ((base + rva) as *const usize).read_volatile() };
        Pauses { places: word(0x744_62B0), number: word(0x744_62B8), size: word(0x744_62C8), taken: word(0x744_62E0) }
    }

    /// Those there are, by place, with their bytes. (One that is just written may be half of each.)
    fn all(&self) -> Vec<(usize, String)> {
        if self.places == 0 || self.taken == 0 || self.number > 4096 || self.size > 256 {
            return Vec::new();
        }
        // SAFETY: the game's own places, as many and as large as it says itself.
        let taken = |i: usize| unsafe { ((self.taken + i / 32 * 4) as *const u32).read_volatile() } >> (i % 32) & 1 != 0;
        let bytes = |i: usize| (0..self.size).map(|b| format!("{:02x}", unsafe { ((self.places + i * self.size + b) as *const u8).read_volatile() })).collect::<String>();
        (0..self.number).filter(|&i| taken(i)).map(|i| (i, bytes(i))).collect()
    }
}

/// Asks the timer for a pause of a kind and gives back its place in the list; and the function that takes one back.
static ASKS: AtomicUsize = AtomicUsize::new(0);
static ENDS: AtomicUsize = AtomicUsize::new(0);
const ASK: Function = Function { rva: 0x222_69B0, entry: &[0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x30], rip_relative: &[] };
const END: Function = Function { rva: 0x59A_31D0, entry: &[0x56, 0x57, 0x48, 0x83, 0xEC, 0x28], rip_relative: &[] };
/// Who called, the nearest first, by place in the image.
fn callers() -> String {
    let mut frames = [std::ptr::null_mut(); 7];
    // SAFETY: as many as there is room for. (Without this function and the one of ours that asks.)
    let n = unsafe { RtlCaptureStackBackTrace(1, frames.len() as u32, frames.as_mut_ptr(), std::ptr::null_mut()) };
    let base = BASE.load(Relaxed);
    frames[..usize::from(n)].iter().map(|f| format!("{:x}", (*f as usize).wrapping_sub(base))).collect::<Vec<_>>().join(" < ")
}

/// So many of them are told, and at which update.
pub(super) fn told() -> Option<u64> {
    static TOLD_SO_FAR: AtomicU32 = AtomicU32::new(0);
    (TOLD_SO_FAR.fetch_add(1, Relaxed) < 20 * TOLD).then(|| SEEN.lock().unwrap_or_else(PoisonError::into_inner).updates)
}

extern "system" fn ask(kind: u8) -> usize {
    // SAFETY: the function this stands in for, with its argument.
    let place = unsafe { std::mem::transmute::<usize, extern "system" fn(u8) -> usize>(ASKS.load(Acquire))(kind) };
    if let Some(update) = told() {
        tracing::info!("viceh-tick: a pause of kind {kind} is wanted ({place:#x}) in update {update}, by {}", callers());
    }
    place
}

extern "system" fn end(held: *mut usize) {
    // SAFETY: the caller's own place for what it holds.
    let place = unsafe { held.read() };
    // SAFETY: the function this stands in for, with its argument.
    unsafe { std::mem::transmute::<usize, extern "system" fn(*mut usize)>(ENDS.load(Acquire))(held) };
    if place != 0
        && let Some(update) = told()
    {
        tracing::info!("viceh-tick: a pause ({place:#x}) is given back in update {update}, by {}", callers());
    }
}

/// Looks at them, `when` an update begins or has run.
fn look(when: &str) {
    let base = BASE.load(Relaxed);
    if base == 0 {
        return;
    }
    // SAFETY: globals of the game's in the image of this build, there as long as it is.
    let now = LOOKED_AT.map(|(_, at, size)| unsafe { if size == 1 { u32::from(((base + at) as *const u8).read_volatile()) } else { ((base + at) as *const u32).read_volatile() } });
    let mut seen = SEEN.lock().unwrap_or_else(PoisonError::into_inner);
    seen.updates += u64::from(when == "before");
    let update = seen.updates;
    // SAFETY: as above.
    let pauses = unsafe { Pauses::at(base) }.all();
    static LAST: Mutex<(Vec<(usize, String)>, u32)> = Mutex::new((Vec::new(), 0));
    let mut last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
    if last.0 != pauses {
        last.1 += 1;
        if last.1 <= 4 * TOLD {
            tracing::info!("viceh-tick: who wants the game paused {when} update {update}: {pauses:?}");
        }
        last.0 = pauses;
    }
    for (i, from, to) in seen.look(now) {
        let (name, at, _) = LOOKED_AT[i];
        tracing::info!("viceh-tick: {name} ({at:#x}) goes from {from} to {to} {when} update {update}, {}", super::viceh_ring::line());
    }
}

/// The game's lists of systems, which an update goes through: `list` has the parts of an update, by number; a part has systems and groups of them.
static SYSTEMS: AtomicUsize = AtomicUsize::new(0);
const WALK: Function = Function { rva: 0x542_67A0, entry: &[0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x28], rip_relative: &[] };
/// How a node is run, by its table: a system has one function, a group is gone through.
const SYSTEM: usize = 0x5EA_6BF0;
const GROUP: usize = 0x5EA_6C00;

/// Goes through part `part` as the game does, with a line in the ring for each system.
///
/// # Safety
/// `list` is the game's, and `system` and `group` are its two ways to run a node.
unsafe fn walk(list: usize, part: u32, system: usize, group: usize) {
    // SAFETY: by contract: nodes of the game's, as its own function reads them.
    unsafe {
        let word = |at: usize| (at as *const usize).read();
        let how = |node: usize| word(word(node) + 8);
        let run = |node: usize| {
            let f = word(node + 0x18);
            let _line = super::viceh_ring::goes(super::viceh_ring::What::System, f.wrapping_sub(crate::system::base()));
            std::mem::transmute::<usize, extern "system" fn(usize)>(f)(node);
        };
        let other = |node: usize| std::mem::transmute::<usize, extern "system" fn(usize)>(how(node))(node);
        let mut at = word(list + 0x140);
        while at != 0 && (at as *const u32).read() != part {
            at = word(at + 0x10);
        }
        let mut node = if at == 0 { 0 } else { word(at + 8) };
        while node != 0 {
            if how(node) == system {
                run(node);
            } else if how(node) == group {
                let mut inner = word(node + 0x18);
                while inner != 0 {
                    if how(inner) == system { run(inner) } else { other(inner) }
                    inner = word(inner + 0x10);
                }
            } else {
                other(node);
            }
            node = word(node + 0x10);
        }
    }
}

extern "system" fn systems(list: usize, part: u32) {
    let base = BASE.load(Relaxed);
    // SAFETY: the function this stands in for, with its arguments.
    unsafe { walk(list, part, base + SYSTEM, base + GROUP) }
}

extern "system" fn tick(state: usize) -> u64 {
    if viceh_trial::on(Trial::TickLate) {
        wait();
    }
    look("before");
    let began = viceh_seen::now();
    // SAFETY: the function this stands in for, with its argument.
    let answer = super::viceh_graph::done(super::viceh_ring::What::Update, 0, || unsafe { std::mem::transmute::<usize, extern "system" fn(usize) -> u64>(TICK.load(Acquire))(state) });
    viceh_seen::updated(began);
    look("after");
    answer
}

/// # Safety
/// See [`super::install`].
pub(super) unsafe fn install(base: usize, hooks: &'static Hooks) -> Result<(), String> {
    if super::viceh_world::wanted() {
        // SAFETY: by contract; the bytes are compared.
        unsafe { super::viceh_world::install(base)? };
    }
    let tried = std::env::var("VICEH_TRIAL").is_ok_and(|names| names.contains("tick-late"));
    TRIED.store(tried, Relaxed);
    if !tried && std::env::var_os("VICEH_GRAPH").is_none() && !super::viceh_ring::on() && !viceh_seen::on() {
        return Ok(());
    }
    if super::viceh_ring::on() {
        BASE.store(base, Relaxed);
        // SAFETY: by contract; the bytes are compared.
        unsafe {
            super::before(base, &WALK, systems as *const () as usize, &SYSTEMS, "the game's lists of systems")?;
            super::before(base, &ASK, ask as *const () as usize, &ASKS, "who wants the game paused")?;
            super::before(base, &END, end as *const () as usize, &ENDS, "who wants it paused no more")?;
        }
    }
    const WHAT: &str = "the game's update";
    let place = super::known(hooks.ingame_tick.as_ref(), WHAT)?;
    // SAFETY: by contract.
    unsafe { super::before(base, place, tick as *const () as usize, &TICK, WHAT) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_is_told_and_a_counter_not_for_ever() {
        let mut seen = Seen { values: None, changes: [0; 5], updates: 0 };
        assert!(seen.look([0; 5]).is_empty() && seen.look([0; 5]).is_empty());
        assert_eq!(seen.look([0, 1, 0, 0, 0]), [(1, 0, 1)]);
        let counted: usize = (0..200).map(|n| seen.look([n, 1, 0, 0, 0]).len()).sum();
        assert_eq!(counted, TOLD as usize);
        assert_eq!(seen.look([199, 0, 0, 0, 0]), [(1, 1, 0)], "the others are told all the same");
    }

    #[test]
    fn who_wants_a_pause_is_told_with_all_its_bytes() {
        let (places, taken) = ([[1u8, 0xab], [2, 2], [2, 0xcd]], [0b101u32]);
        let pauses = Pauses { places: places.as_ptr() as usize, number: 3, size: 2, taken: taken.as_ptr() as usize };
        assert_eq!(pauses.all(), [(0, "01ab".to_string()), (2, "02cd".to_string())]);
        assert!(Pauses { places: 0, ..pauses }.all().is_empty(), "there is none before the game has made it");
    }

    #[test]
    fn the_systems_of_a_part_run_in_the_order_of_the_games() {
        static RAN: Mutex<Vec<usize>> = Mutex::new(Vec::new());
        extern "system" fn system(node: usize) {
            // SAFETY: a node of this test's.
            RAN.lock().unwrap().push(unsafe { ((node + 0x20) as *const usize).read() });
        }
        extern "system" fn other(node: usize) {
            system(node);
        }
        let tables = [[0usize, 111], [0, 222], [0, other as *const () as usize]];
        let table = |i: usize| tables[i].as_ptr() as usize;
        // (Table, nothing, next, function or first of the group, its name here.)
        let node = |t: usize, next: usize, of: usize, name: usize| Box::into_raw(Box::new([table(t), 0, next, of, name])) as usize;
        let f = system as *const () as usize;
        let group = node(1, node(2, 0, 0, 5), node(0, node(2, node(0, 0, f, 4), 0, 3), f, 2), 0);
        let first = node(0, group, f, 1);
        let part = |number: usize, first: usize, next: usize| Box::into_raw(Box::new([number, first, next])) as usize;
        let mut list = [0usize; 0x29];
        list[0x28] = part(1, node(0, 0, f, 9), part(2, first, 0));
        let at = list.as_ptr() as usize;
        // SAFETY: nodes made as the game's are.
        unsafe {
            walk(at, 2, 111, 222);
            assert_eq!(std::mem::take(&mut *RAN.lock().unwrap()), [1, 2, 3, 4, 5]);
            walk(at, 7, 111, 222);
            walk(at, 1, 111, 222);
        }
        assert_eq!(*RAN.lock().unwrap(), [9]);
    }

    #[test]
    fn it_waits_for_the_last_one_and_not_for_ever() {
        TRIED.store(true, Relaxed);
        wait();
        std::thread::scope(|s| {
            s.spawn(|| records(|| std::thread::sleep(Duration::from_millis(40))));
            while AT_WORK.load(Acquire) == 0 {
                std::thread::yield_now();
            }
            let began = Instant::now();
            wait();
            assert!(began.elapsed() >= MOST && AT_WORK.load(Acquire) == 1);
        });
        assert_eq!(AT_WORK.load(Acquire), 0);
        TRIED.store(false, Relaxed);
    }
}
