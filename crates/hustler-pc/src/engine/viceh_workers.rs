//! viceh-workers: how many workers the engine's pools have.
//!
//! The engine makes as many as the console has processors for them. A PC with fewer has more workers than places for them beside the threads that record,
//! so they push each other off their processors in the middle of a job. A pool is made with whatever number it is given, and all of its arithmetic goes by
//! that. Only two functions name workers by numbers of the console's: those that are not there are passed over.
//!
//! How many there are by themselves says [`super::viceh_cpu`]. `VICEH_WORKERS=<number>[,<number>]` says how many the first pools get, `0` for as many as
//! the engine wants, `auto` for what it is without. No pool gets more than the engine wants.
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering::*};

use larp_game::hooks::Function;

/// `(pool, its number, what it is to be)`: makes a pool and begins its workers.
const MAKES: Function = Function { rva: 0x1AD_0D60, entry: &[0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54], rip_relative: &[] };
/// `(pool's number, worker's number, what)`: gives a worker a rank, and a place.
const NAMES: [Function; 2] = [
    Function { rva: 0x57D_7800, entry: &[0x89, 0xC8, 0x48, 0x8D, 0x0D, 0xF7, 0x84, 0x9E, 0x01], rip_relative: &[5] },
    Function { rva: 0x57F_5F10, entry: &[0x89, 0xC8, 0x48, 0x8D, 0x0D, 0xE7, 0x9D, 0x9C, 0x01], rip_relative: &[5] },
];
const POOLS: usize = 4;

static MAKE: AtomicUsize = AtomicUsize::new(0);
static NAME: [AtomicUsize; 2] = [const { AtomicUsize::new(0) }; 2];
/// How many each pool has.
static COUNTS: [AtomicU32; POOLS] = [const { AtomicU32::new(u32::MAX) }; POOLS];

/// What a pool is made by. The engine has it on its stack.
#[repr(C)]
#[derive(Clone, Copy)]
struct Wants {
    last_queue: u32,
    workers: u32,
    _rest: [u64; 2],
}

/// Nothing, or `auto`: what goes by the processors there are.
fn wishes_or(text: &str, own: impl FnOnce() -> [u32; 2]) -> Vec<u32> {
    if matches!(text.trim().to_ascii_lowercase().as_str(), "" | "auto") { own().to_vec() } else { wishes(text) }
}

fn wishes(text: &str) -> Vec<u32> {
    text.split(',').map(|w| w.trim().parse().unwrap_or(0)).collect()
}

/// How many a pool gets of those the engine wants. (One at the least, and one that has a single one is for something else.)
fn given(wants: u32, wish: Option<&u32>) -> u32 {
    match wish {
        Some(&wish) if wish > 0 && wants > 1 => wants.min(wish.max(2)),
        _ => wants,
    }
}

extern "system" fn makes(pool: usize, number: u32, wants: *const Wants) {
    // SAFETY: what the engine calls it with, which lives through the call.
    let mut own = unsafe { *wants };
    let workers = given(own.workers, wishes_or(&std::env::var("VICEH_WORKERS").unwrap_or_default(), super::viceh_cpu::workers).get(number as usize));
    tracing::info!("viceh-workers: pool {number} has {workers} workers (the engine wants {}) and {} queues", own.workers, own.last_queue + 1);
    own.workers = workers;
    if let Some(count) = COUNTS.get(number as usize) {
        count.store(workers, Release);
    }
    // SAFETY: the function this stands in for.
    unsafe { std::mem::transmute::<usize, extern "system" fn(usize, u32, *const Wants)>(MAKE.load(Acquire))(pool, number, &own) }
}

extern "system" fn names<const N: usize>(pool: u32, worker: u32, what: u32) -> u64 {
    if COUNTS.get(pool as usize).is_some_and(|count| worker >= count.load(Acquire)) {
        return 0;
    }
    // SAFETY: the function this stands in for, with its arguments.
    unsafe { std::mem::transmute::<usize, extern "system" fn(u32, u32, u32) -> u64>(NAME[N].load(Acquire))(pool, worker, what) }
}

/// # Safety
/// See [`super::install`].
pub(super) unsafe fn install(base: usize) -> Result<(), String> {
    const WHAT: &str = "viceh-workers";
    // SAFETY: by contract.
    unsafe {
        super::before(base, &MAKES, makes as *const () as usize, &MAKE, WHAT)?;
        super::before(base, &NAMES[0], names::<0> as *const () as usize, &NAME[0], WHAT)?;
        super::before(base, &NAMES[1], names::<1> as *const () as usize, &NAME[1], WHAT)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pool_gets_no_more_than_the_engine_wants() {
        let all = wishes("5, 0,x");
        assert_eq!(all, [5, 0, 0]);
        assert_eq!([given(7, all.first()), given(4, all.first()), given(7, all.get(1)), given(7, all.get(9))], [5, 4, 7, 7]);
        assert_eq!((given(1, Some(&5)), given(7, Some(&1))), (1, 2));
        assert_eq!(["", " Auto", "6,4", "0"].map(|text| wishes_or(text, || [7, 4])), [vec![7, 4], vec![7, 4], vec![6, 4], vec![0]]);
    }
}
