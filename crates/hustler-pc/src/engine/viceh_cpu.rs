//! viceh-cpu: how much of the processor the game plans with, by one word.
//!
//! `VICEH_CPU=auto` (or nothing) goes by the processors the game may use, `balanced` plans with two processors fewer and `light` with two thirds of
//! them, so that Windows and other programs have room. It decides numbers of threads when the game starts and shuts nobody out of a processor. `VICEH_WORKERS` and `VICEH_RECORDERS` say a number themselves and go before it.
//!
//! `auto` leaves the engine its 13 workers. With twelve processors 11 (7 and 4 instead of 8 and 5) had fewer slow frames in two flights of three and
//! made 0.8 frames a second less, over ten flights; 12 and 10 were no better either. So fewer are for those who want room, with one worker fewer than
//! processors planned with. Other processors were not measured.
use std::sync::OnceLock;

use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessAffinityMask};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum How {
    Auto,
    Balanced,
    Light,
}

/// (Nought: a word that says nothing.)
fn how(text: &str) -> Option<How> {
    match text.trim().to_ascii_lowercase().as_str() {
        "" | "auto" => Some(How::Auto),
        "balanced" => Some(How::Balanced),
        "light" => Some(How::Light),
        _ => None,
    }
}

fn plan(how: How, processors: usize) -> usize {
    match how {
        How::Auto => processors,
        How::Balanced => processors.saturating_sub(2).max(4).min(processors),
        How::Light => (processors * 2 / 3).max(4).min(processors),
    }
}

/// How many the first two pools get of the engine's workers.
fn pools(how: How, planned: usize) -> [u32; 2] {
    /// The console's.
    const ALL: [u32; 2] = [8, 5];
    let of_all = ALL[0] + ALL[1];
    let workers = (planned as u32).saturating_sub(1).max(5);
    if how == How::Auto || workers >= of_all {
        return ALL;
    }
    let first = (workers * ALL[0] + of_all / 2) / of_all;
    [first, workers - first]
}

/// The processors this process may use.
fn processors() -> usize {
    let (mut ours, mut all) = (0usize, 0usize);
    // SAFETY: asks about this process, into two numbers of ours.
    let known = unsafe { GetProcessAffinityMask(GetCurrentProcess(), &mut ours, &mut all) } != 0;
    // (Nought in a process that is in several groups of processors.)
    if known && ours != 0 { ours.count_ones() as usize } else { std::thread::available_parallelism().map_or(8, |n| n.get()) }
}

fn chosen() -> (How, usize) {
    static CHOSEN: OnceLock<(How, usize)> = OnceLock::new();
    *CHOSEN.get_or_init(|| {
        let text = std::env::var("VICEH_CPU").unwrap_or_default();
        let how = how(&text).unwrap_or_else(|| {
            tracing::warn!("viceh-cpu: VICEH_CPU={text} says nothing: auto, balanced or light; auto it is");
            How::Auto
        });
        let there = processors();
        let planned = plan(how, there);
        tracing::info!("viceh-cpu: {how:?}: the game plans with {planned} of {there} processors, and {:?} workers unless VICEH_WORKERS says otherwise", pools(how, planned));
        (how, planned)
    })
}

/// With how many processors the game plans.
pub(super) fn planned() -> usize {
    chosen().1
}

/// The workers of the first two pools.
pub(super) fn workers() -> [u32; 2] {
    let (how, planned) = chosen();
    pools(how, planned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_says_how_many() {
        assert_eq!(["", " AUTO ", "balanced", "Light", "much"].map(how), [Some(How::Auto), Some(How::Auto), Some(How::Balanced), Some(How::Light), None]);
        assert_eq!([How::Auto, How::Balanced, How::Light].map(|h| plan(h, 12)), [12, 10, 8]);
        assert_eq!([2, 4, 6, 8, 32].map(|n| plan(How::Light, n)), [2, 4, 4, 5, 21]);
        assert_eq!([2, 4, 5, 6].map(|n| plan(How::Balanced, n)), [2, 4, 4, 4]);
    }

    #[test]
    fn who_wants_room_gets_one_worker_fewer_than_processors() {
        assert_eq!([4, 12, 32].map(|n| pools(How::Auto, n)), [[8, 5]; 3], "the engine's own");
        assert_eq!([pools(How::Balanced, 10), pools(How::Light, 8)], [[6, 3], [4, 3]]);
        for n in 1..64 {
            let [a, b] = pools(How::Balanced, n);
            assert!(a >= 3 && b >= 2 && a <= 8 && b <= 5 && (a + b) as usize == (n.max(6) - 1).min(13), "{n}: {a} and {b}");
        }
    }
}
