//! The card's time of our lists, by what they do (`LARP_PC_RENDER_TIMES`: 1 by programs of dispatches and by targets of draws, 2 by programs of
//! draws too; without it there is no clock, and nothing of it is done). `LARP_PC_RENDER_TIMES_NAMED=<n>`: so many kinds are named.
//!
//! A list takes a timestamp of the card's wherever the kind of its work changes, and one at its end. When the card is through with it
//! ([`super::submit`] knows), the time between two of them is added to what the work was. Nothing waits for a timestamp. Work of two kinds that
//! overlaps on the card counts for the later one, and a queue's time holds whatever the other queue's work took from it.
//!
//! Between a list's end and the next one's beginning a queue does nothing we could name. The report says how much of that is the processor's, which had
//! not handed the next list over yet, and how much came after that: the way through Windows and the driver, or a wait on the card.
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, OnceLock};

use windows::Win32::Graphics::Direct3D12::*;

use super::recorder::Open;
use crate::d3d::err;

/// Timestamps of a list at most: what comes behind the last but one counts for the kind before.
const MARKS: usize = 64;
/// Lists that have some, by their number.
const LISTS: usize = 2048;
/// A stretch of one kind, or with no work of ours at all though it was handed over, is told of at once from so many milliseconds on: a frame has 20.
const STOOD: f64 = 20.0;
/// Kinds a report names, on the graphics queue and on the compute queue.
const NAMED: [usize; 2] = [36, 14];

/// The end of a list: what goes back to its layout between lists.
pub(crate) const HOME: u64 = 1;
pub(crate) const COPIES: u64 = 2;
pub(crate) const CLEARS: u64 = 3;
pub(crate) const ASIDE: u64 = 4;
pub(crate) const STRUCTURES: u64 = 5;

pub(crate) struct Clock {
    heap: ID3D12QueryHeap,
    answers: ID3D12Resource,
    /// The answers, for the processor.
    seen: usize,
    /// Ticks of a millisecond.
    rate: f64,
    /// Ticks of the processor's clock in a millisecond.
    its_rate: f64,
    /// When each list was handed over, by its number, in the processor's ticks.
    given: Box<[AtomicU64]>,
    sums: Mutex<Sums>,
    names: Mutex<HashMap<u64, String>>,
}

/// Since the last report.
#[derive(Default)]
struct Sums {
    frames: u64,
    queues: [Queue; 2],
    /// Ticks and stretches of a kind, by queue.
    kinds: HashMap<(usize, u64), (u64, u64)>,
    /// One moment on both clocks: the card's and the processor's.
    both: Option<(u64, u64)>,
    /// Lists beyond [`LISTS`].
    without: u64,
}

#[derive(Default, Clone, Copy)]
struct Queue {
    first: u64,
    last: u64,
    busy: u64,
    lists: u64,
    /// Of the time between lists: what passed before the next one was handed over, what passed after that, and how often it was there already.
    late: u64,
    waited: u64,
    ready: u64,
}

/// The time between the end of the work before and a list's beginning, divided where the list was handed over: what passed before, what after.
fn between(last: u64, given: u64, from: u64) -> (u64, u64) {
    let given = given.clamp(last, from.max(last));
    (given - last, from.max(last) - given)
}

// (Declared here: another feature of the `windows` crate gives every function with a type of it another name, and a profile of the build before is lost.)
#[link(name = "kernel32")]
unsafe extern "system" {
    fn QueryPerformanceCounter(ticks: *mut i64) -> i32;
    fn QueryPerformanceFrequency(ticks: *mut i64) -> i32;
}

/// The processor's ticks now.
fn now() -> u64 {
    let mut ticks = 0;
    // SAFETY: a place of our own. (It cannot fail on a Windows that runs this.)
    unsafe { QueryPerformanceCounter(&mut ticks) };
    ticks as u64
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Clock {
    pub(crate) fn new(device: &ID3D12Device) -> Result<Clock, String> {
        let count = (MARKS * LISTS) as u32;
        let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_READBACK, ..Default::default() };
        let desc = super::space::buffer_desc(u64::from(count) * 8, D3D12_RESOURCE_FLAG_NONE);
        // SAFETY: plain creations; the descriptions live for the calls. The buffer stays mapped as long as it lives.
        unsafe {
            let queue: ID3D12CommandQueue = device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default()).map_err(err("a queue to ask"))?;
            let rate = queue.GetTimestampFrequency().map_err(err("the card's clock"))? as f64 / 1000.0;
            let mut marks: Option<ID3D12QueryHeap> = None;
            let of = D3D12_QUERY_HEAP_DESC { Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP, Count: count, NodeMask: 0 };
            device.CreateQueryHeap(&of, &mut marks).map_err(err("timestamps"))?;
            let mut answers: Option<ID3D12Resource> = None;
            device
                .CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COPY_DEST, None, &mut answers)
                .map_err(err("room for timestamps"))?;
            let (heap, answers) = (marks.ok_or("no timestamps")?, answers.ok_or("no room for timestamps")?);
            let mut seen = std::ptr::null_mut();
            answers.Map(0, None, Some(&mut seen)).map_err(err("timestamps for the processor"))?;
            let mut its = 0;
            QueryPerformanceFrequency(&mut its);
            let given = (0..LISTS).map(|_| AtomicU64::new(0)).collect();
            Ok(Clock { heap, answers, seen: seen as usize, rate, its_rate: its as f64 / 1000.0, given, sums: Mutex::default(), names: Mutex::default() })
        }
    }

    /// What is recorded from here on is work of this kind; `name` says what that is, the first time.
    pub(crate) fn mark(&self, open: &mut Open, kind: u64, name: impl FnOnce() -> String) {
        if open.number >= LISTS || open.marks.len() >= MARKS - 1 || open.marks.last() == Some(&kind) {
            return;
        }
        // SAFETY: a list that is open; a place of its own in the heap.
        unsafe { open.list.EndQuery(&self.heap, D3D12_QUERY_TYPE_TIMESTAMP, (open.number * MARKS + open.marks.len()) as u32) };
        open.marks.push(kind);
        lock(&self.names).entry(kind).or_insert_with(name);
    }

    /// The list is closed next.
    pub(crate) fn close(&self, open: &mut Open) {
        if open.marks.is_empty() {
            return;
        }
        let first = (open.number * MARKS) as u32;
        let count = open.marks.len() as u32;
        // SAFETY: as above; the answers have a place for each.
        unsafe {
            open.list.EndQuery(&self.heap, D3D12_QUERY_TYPE_TIMESTAMP, first + count);
            open.list.ResolveQueryData(&self.heap, D3D12_QUERY_TYPE_TIMESTAMP, first, count + 1, &self.answers, u64::from(first) * 8);
        }
    }

    /// These lists have just been handed over to the queue.
    pub(crate) fn gave(&self, queue: &ID3D12CommandQueue, numbers: impl Iterator<Item = usize>) {
        let at = now();
        numbers.filter_map(|n| self.given.get(n)).for_each(|given| given.store(at, Relaxed));
        // (Once a report: the two clocks drift apart.)
        let mut s = lock(&self.sums);
        if s.both.is_none() {
            let (mut card, mut its) = (0, 0);
            // SAFETY: places of our own.
            if unsafe { queue.GetClockCalibration(&mut card, &mut its) }.is_ok() {
                s.both = Some((card, its));
            }
        }
    }

    /// A moment of the processor's clock on the card's.
    fn on_the_card(&self, (card, its): (u64, u64), at: u64) -> u64 {
        let ticks = (at as i64 - its as i64) as f64 / self.its_rate * self.rate;
        card.saturating_add_signed(ticks as i64)
    }

    /// The card is through with list `number`, which ran on `queue` behind those that were told of before.
    pub(crate) fn landed(&self, queue: usize, number: usize, marks: &[u64]) {
        let mut s = lock(&self.sums);
        if number >= LISTS || marks.is_empty() {
            s.without += 1;
            return;
        }
        // SAFETY: the answers of this list, which the card has written: its list is through, and is not used again before this call is.
        let at = unsafe { std::slice::from_raw_parts((self.seen as *const u64).add(number * MARKS), marks.len() + 1) };
        for (i, &kind) in marks.iter().enumerate() {
            let k = s.kinds.entry((queue, kind)).or_default();
            let took = at[i + 1].saturating_sub(at[i]);
            k.0 += took;
            k.1 += 1;
            if self.stood(took) {
                self.say(queue, took, at[i], &format!("with {}", lock(&self.names).get(&kind).map_or("?", |n| n.as_str())));
            }
        }
        let both = s.both;
        let q = &mut s.queues[queue];
        let (from, to) = (at[0], at[marks.len()]);
        if q.lists == 0 {
            (q.first, q.last) = (from, from);
        } else if let Some(both) = both {
            let (late, waited) = between(q.last, self.on_the_card(both, self.given[number].load(Relaxed)), from);
            (q.late, q.waited, q.ready) = (q.late + late, q.waited + waited, q.ready + u64::from(late == 0));
            if self.stood(waited) {
                self.say(queue, waited, from - waited, "with nothing of ours, though the next list was handed over");
            }
        }
        q.lists += 1;
        q.busy += to.saturating_sub(from.max(q.last));
        q.last = q.last.max(to);
    }

    fn stood(&self, ticks: u64) -> bool {
        ticks as f64 >= STOOD * self.rate
    }

    fn say(&self, queue: usize, ticks: u64, at: u64, what: &str) {
        tracing::info!("PC renderer: the card's {} queue spent {:.1} ms {what} (at {:.1} ms of its clock)", ["graphics", "compute"][queue], ticks as f64 / self.rate, at as f64 / self.rate);
    }

    pub(crate) fn frame(&self) {
        lock(&self.sums).frames += 1;
    }

    /// The time since the last report, per frame.
    pub(crate) fn line(&self) -> String {
        let s = std::mem::take(&mut *lock(&self.sums));
        let names = lock(&self.names);
        let frames = s.frames.max(1) as f64;
        let ms = |ticks: u64| ticks as f64 / self.rate / frames;
        let mut text = format!("the card's time per frame over {} frames ({} lists had no clock):", s.frames, s.without);
        for (n, q) in s.queues.iter().enumerate() {
            let mut kinds: Vec<(u64, u64, u64)> = s.kinds.iter().filter(|((of, _), _)| *of == n).map(|((_, k), (t, c))| (*t, *c, *k)).collect();
            kinds.sort_by_key(|k| std::cmp::Reverse(k.0));
            let shown = kinds.len().min(named(n));
            text.push_str(&format!(
                " the {} queue worked {:.2} ms of {:.2} in {:.0} lists (between them {:.2} ms until the next was handed over and {:.2} ms after that; {:.0} were there \
                 already), {:.2} ms of it in {} kinds more than these:",
                ["graphics", "compute"][n],
                ms(q.busy),
                ms(q.last - q.first),
                q.lists as f64 / frames,
                ms(q.late),
                ms(q.waited),
                q.ready as f64 / frames,
                ms(kinds[shown..].iter().map(|k| k.0).sum()),
                kinds.len() - shown,
            ));
            for (ticks, count, kind) in &kinds[..shown] {
                let name = names.get(kind).map_or("?", |n| n.as_str());
                text.push_str(&format!(" | {:.3} ms ({:.1}x) {name}", ms(*ticks), *count as f64 / frames));
            }
            text.push(';');
        }
        text
    }
}

// SAFETY: D3D12 objects are free-threaded; a list's place among the answers is its own.
unsafe impl Send for Clock {}
// SAFETY: as above.
unsafe impl Sync for Clock {}

static CLOCK: OnceLock<Option<Clock>> = OnceLock::new();

/// 0: no clock is wanted.
pub(crate) fn wanted() -> u32 {
    static WANTED: OnceLock<u32> = OnceLock::new();
    *WANTED.get_or_init(|| std::env::var("LARP_PC_RENDER_TIMES").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(0))
}

/// Kinds a report names of a queue.
fn named(queue: usize) -> usize {
    static ALL: OnceLock<Option<usize>> = OnceLock::new();
    ALL.get_or_init(|| std::env::var("LARP_PC_RENDER_TIMES_NAMED").ok()?.trim().parse().ok()).unwrap_or(NAMED[queue])
}

/// Starts the clock, if one is wanted.
pub(crate) fn start(device: &ID3D12Device) {
    CLOCK.get_or_init(|| {
        if wanted() == 0 {
            return None;
        }
        Clock::new(device).inspect_err(|why| tracing::warn!(why, "PC renderer: no clock of the card's")).ok()
    });
}

/// The clock, if it runs.
#[inline]
pub(crate) fn running() -> Option<&'static Clock> {
    CLOCK.get()?.as_ref()
}

#[cfg(test)]
mod tests {
    use super::super::testgpu::Gpu;
    use super::*;
    use windows::core::Interface;

    #[test]
    fn the_time_between_two_lists_is_divided_where_the_next_was_handed_over() {
        assert_eq!(between(100, 40, 130), (0, 30), "it was there already: the card or the driver took the time");
        assert_eq!(between(100, 120, 130), (20, 10));
        assert_eq!(between(100, 500, 130), (30, 0), "the clocks do not agree to the tick");
        assert_eq!(between(100, 40, 90), (0, 0), "they overlap");
    }

    /// Lists with work of two kinds: each has its time, the queue's is no more than from the first list's beginning to the last one's end, and a report
    /// begins anew.
    #[test]
    fn a_list_says_how_long_the_card_took_for_each_kind_of_work() {
        let Some(gpu) = Gpu::get() else { return };
        let clock = Clock::new(&gpu.device).expect("a clock");
        let bytes = 32 << 20;
        let made = |n: u8| super::super::testgpu::committed(&gpu.device, D3D12_HEAP_TYPE_DEFAULT, bytes, [D3D12_RESOURCE_FLAG_NONE; 2][usize::from(n)]);
        let (from, to) = (made(0), made(1));
        for number in [3usize, 7] {
            let mut marks = Vec::new();
            gpu.run(|list| {
                let mut open = Open { list: list.cast().unwrap(), number, name: 0, marks: Vec::new(), crumbs: Vec::new() };
                clock.mark(&mut open, 11, || "a large copy".into());
                // SAFETY: buffers of this size; nobody else uses them.
                unsafe { open.list.CopyBufferRegion(&to, 0, &from, 0, bytes) };
                clock.mark(&mut open, 11, || unreachable!("it is the same kind"));
                clock.mark(&mut open, 12, || "a small one".into());
                // SAFETY: as above.
                unsafe { open.list.CopyBufferRegion(&to, 0, &from, 0, 256) };
                clock.close(&mut open);
                marks = open.marks;
            });
            assert_eq!(marks, [11, 12]);
            clock.landed(0, number, &marks);
            clock.gave(&gpu.queue, [number].into_iter());
        }
        clock.landed(1, LISTS, &[11]);
        (0..2).for_each(|_| clock.frame());
        {
            let s = lock(&clock.sums);
            let (large, small, q) = (s.kinds[&(0, 11)], s.kinds[&(0, 12)], s.queues[0]);
            assert_eq!((large.1, small.1, q.lists, s.without), (2, 2, 2, 1));
            assert!(large.0 > small.0, "{large:?} {small:?}");
            assert!(q.busy >= large.0 && q.busy <= q.last - q.first, "{} of {}", q.busy, q.last - q.first);
        }
        let line = clock.line();
        assert!(line.contains("over 2 frames") && line.contains("a large copy") && line.contains("a small one"), "{line}");
        assert!(clock.line().contains("over 0 frames") && lock(&clock.sums).kinds.is_empty());
        let said = gpu.complaints();
        assert!(said.is_empty(), "{}", said.join(" | "));
    }
}
