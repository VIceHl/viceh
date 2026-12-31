//! The threads that decode.
//!
//! The engine's mixer must never wait for a decoder, so the decoding happens on two or three threads of our own, at the priority of the mixer's
//! own thread: what they do is due within a few of its steps (5 ms each). They take orders from one list, the most urgent kind first: a block of
//! reverb is asked for in the very next step, a voice has some steps' worth of samples in hand, a stream tens of milliseconds.
//!
//! An order only says where to look. What there is to do is found there, under that place's own lock: an order too many does no harm, and no
//! voice ever waits for another one's decoding. The threads run as long as the program does.
//!
//! At the mixer's priority they push off whatever else runs, a third of a processor's time in all. With [`behind`] only the first one stands there. It
//! has the reverb, and whatever nobody has begun for [`OLD`]; the others have the rest, just above the engine's workers. What is done within a step of
//! the mixer is there when it looks again, as before: the log counts the packets that were not.
use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_HIGHEST, THREAD_PRIORITY_TIME_CRITICAL};

use crate::{Sound, lock};

static BEHIND: AtomicBool = AtomicBool::new(false);
/// The first thread takes a voice or a packet that waited so long (less than half a step), and looks for them as often.
const OLD: Duration = Duration::from_millis(2);
/// With more blocks than these waiting the others help with them.
const FEW: usize = 4;

/// Whether all but one of the threads stand behind the mixer's priority. Before they begin.
pub fn behind(on: bool) {
    BEHIND.store(on, Relaxed);
}

/// Where a thread is to look: the reverb stream, the voice, the Opus stream of that number.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Job {
    Block(usize),
    Voice(usize),
    Packet(usize),
}

/// How soon somebody must look there.
#[derive(Clone, Copy, PartialEq)]
pub enum Haste {
    /// There is time until a thread comes by, or until there are enough orders to be worth waking one: that takes the engine's thread longer
    /// than all the rest of an order.
    Later,
    /// One thread must be awake.
    Soon,
    /// It is due in the mixer's next step: another thread, if one has nothing to do, for the one that is awake may be held up.
    Now,
}

#[derive(Default)]
struct Orders {
    blocks: VecDeque<usize>,
    voices: VecDeque<(usize, Instant)>,
    packets: VecDeque<(usize, Instant)>,
    /// How many threads are at work, and how many have nothing to do. (With [`behind`] without the first.)
    awake: usize,
    resting: usize,
}

/// As many voices as may wait for each thread that is awake before another is woken.
const MANY: usize = 12;

impl Orders {
    fn next(&mut self) -> Option<Job> {
        self.blocks.pop_front().map(Job::Block).or_else(|| self.rest())
    }

    fn rest(&mut self) -> Option<Job> {
        self.voices.pop_front().map(|(at, _)| Job::Voice(at)).or_else(|| self.packets.pop_front().map(|(at, _)| Job::Packet(at)))
    }

    /// The first thread's next, with [`behind`].
    fn first(&mut self, now: Instant) -> Option<Job> {
        if let Some(at) = self.blocks.pop_front() {
            return Some(Job::Block(at));
        }
        let old = |line: &VecDeque<(usize, Instant)>| line.front().is_some_and(|(_, since)| now.saturating_duration_since(*since) >= OLD);
        if old(&self.voices) {
            return self.voices.pop_front().map(|(at, _)| Job::Voice(at));
        }
        if old(&self.packets) { self.packets.pop_front().map(|(at, _)| Job::Packet(at)) } else { None }
    }

    /// The others'.
    fn others(&mut self) -> Option<Job> {
        if self.blocks.len() > FEW { self.next() } else { self.rest() }
    }
}

pub struct Crew {
    orders: Mutex<Orders>,
    more: Condvar,
    /// The first thread waits here, with [`behind`].
    first: Condvar,
    begun: AtomicBool,
}

impl Crew {
    pub fn new() -> Crew {
        // Every place has one order in the list at most, so the lists never grow.
        let room = || VecDeque::with_capacity(crate::xma::VOICES);
        let orders = Orders { blocks: VecDeque::with_capacity(crate::xma::VOICES), voices: room(), packets: room(), awake: 0, resting: 0 };
        Crew { orders: Mutex::new(orders), more: Condvar::new(), first: Condvar::new(), begun: AtomicBool::new(false) }
    }

    /// Leaves an order.
    pub fn send(&self, job: Job, haste: Haste) {
        let mut orders = lock(&self.orders);
        match job {
            Job::Block(at) => orders.blocks.push_back(at),
            Job::Voice(at) => orders.voices.push_back((at, Instant::now())),
            Job::Packet(at) => orders.packets.push_back((at, Instant::now())),
        }
        self.wake(orders, haste);
    }

    /// An order that was left before can wait no longer.
    pub fn hurry(&self) {
        self.wake(lock(&self.orders), Haste::Soon);
    }

    fn wake(&self, orders: MutexGuard<Orders>, haste: Haste) {
        if haste == Haste::Now && BEHIND.load(Relaxed) && orders.blocks.len() <= FEW {
            drop(orders);
            return self.first.notify_one();
        }
        let waiting = orders.blocks.len() + orders.voices.len() + orders.packets.len();
        let due = haste == Haste::Now || haste == Haste::Soon && orders.awake == 0;
        let wake = orders.resting > 0 && (due || waiting > MANY * orders.awake.max(1));
        drop(orders);
        if wake {
            self.more.notify_one();
        }
    }

    /// The first thread's, with [`behind`].
    fn wait_first(&self) -> Job {
        let mut orders = lock(&self.orders);
        loop {
            if let Some(job) = orders.first(Instant::now()) {
                return job;
            }
            orders = self.first.wait_timeout(orders, OLD).unwrap_or_else(PoisonError::into_inner).0;
        }
    }

    fn wait(&self, behind: bool) -> Job {
        let mut orders = lock(&self.orders);
        loop {
            if let Some(job) = if behind { orders.others() } else { orders.next() } {
                return job;
            }
            (orders.awake, orders.resting) = (orders.awake - 1, orders.resting + 1);
            orders = self.more.wait(orders).unwrap_or_else(PoisonError::into_inner);
            (orders.awake, orders.resting) = (orders.awake + 1, orders.resting - 1);
        }
    }

    /// The next order, if there is one: for the tests, which do the threads' work themselves.
    #[cfg(test)]
    pub fn take(&self) -> Option<Job> {
        lock(&self.orders).next()
    }
}

impl Sound {
    /// Begins the threads, the first time it is called.
    pub fn begin(&'static self) {
        if self.crew.begun.swap(true, Relaxed) {
            return;
        }
        let processors = std::thread::available_parallelism().map_or(4, |n| n.get());
        let count = if processors >= 8 { 3 } else { 2 };
        for n in 1..=count {
            if let Err(e) = std::thread::Builder::new().name(format!("hustler sound {n}")).spawn(move || self.run(n == 1)) {
                tracing::error!("sound: thread {n} of {count} did not begin: {e}");
            }
        }
        tracing::info!("sound: {count} threads decode, {} at the mixer's priority", if BEHIND.load(Relaxed) { "one" } else { "all" });
    }

    fn run(&self, first: bool) {
        let behind = BEHIND.load(Relaxed);
        let priority = if behind && !first { THREAD_PRIORITY_HIGHEST } else { THREAD_PRIORITY_TIME_CRITICAL };
        // SAFETY: the thread's own handle and a priority there is.
        if let Err(e) = unsafe { SetThreadPriority(GetCurrentThread(), priority) } {
            tracing::warn!("sound: a decoding thread keeps the usual priority: {e}");
        }
        if behind && first {
            loop {
                self.work(self.crew.wait_first());
            }
        }
        lock(&self.crew.orders).awake += 1;
        loop {
            self.work(self.crew.wait(behind));
        }
    }

    /// Does what there is to do where `job` says.
    pub fn work(&self, job: Job) {
        let done = catch_unwind(AssertUnwindSafe(|| match job {
            Job::Block(at) => self.compute_block(at),
            Job::Voice(at) => self.decode_voice(at),
            Job::Packet(at) => self.decode_packet(at),
        }));
        if done.is_err() {
            once!(error, "sound: {job:?} was given up after an error of ours");
            // The engine waits for an answer to these two; a voice is looked at again with its next update.
            match job {
                Job::Block(at) => self.give_up_block(at),
                Job::Packet(at) => self.give_up_packet(at),
                Job::Voice(_) => {}
            }
        }
    }
}

/// For the tests with real threads: whether `done` comes true within some seconds.
#[cfg(test)]
pub fn soon(mut done: impl FnMut() -> bool) -> bool {
    let begun = std::time::Instant::now();
    while !done() {
        if begun.elapsed().as_secs() >= 10 {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn with_one_thread_before_the_others_it_has_the_reverb_and_what_is_old() {
        let crew = Crew::new();
        for job in [Job::Packet(1), Job::Voice(7), Job::Block(3)] {
            crew.send(job, Haste::Soon);
        }
        let mut orders = lock(&crew.orders);
        let now = Instant::now();
        assert_eq!(orders.others(), Some(Job::Voice(7)), "few blocks are the first one's");
        assert_eq!(orders.first(now), Some(Job::Block(3)));
        let given = orders.packets[0].1;
        assert_eq!(orders.first(given + OLD / 2), None, "somebody else may come yet");
        assert_eq!(orders.first(given + OLD), Some(Job::Packet(1)));
        orders.voices.push_back((9, given));
        assert_eq!((orders.first(given), orders.first(given + OLD)), (None, Some(Job::Voice(9))));
        orders.blocks.extend(0..=FEW);
        assert_eq!((orders.others(), orders.others()), (Some(Job::Block(0)), None), "with many the others help");
    }

    #[test]
    fn the_most_urgent_kind_comes_first_and_each_kind_in_its_order() {
        let crew = Crew::new();
        for job in [Job::Packet(1), Job::Voice(7), Job::Block(3), Job::Voice(2), Job::Block(1), Job::Packet(0)] {
            crew.send(job, Haste::Soon);
        }
        let order: Vec<Job> = std::iter::from_fn(|| crew.take()).collect();
        assert_eq!(order, [Job::Block(3), Job::Block(1), Job::Voice(7), Job::Voice(2), Job::Packet(1), Job::Packet(0)]);
    }
}
