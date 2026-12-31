//! viceh-rest: a short rest that leaves the core to its neighbour.
//!
//! Two threads share a core, and one that looks for work again and again takes some of it from the other even if it pauses in between. AMD's processors
//! have an instruction by which a program without any right lets its half of the core rest until a line of memory is written or a time is over
//! (`MONITORX`, `MWAITX`). Here it is the time: some tenths of a microsecond, too short for the system's scheduler to be of use.
//!
//! For the ten microseconds a worker looks now it made no difference, so it is off. `VICEH_LOOK_REST=1` turns it on. Several values with commas between them take turns, as in [`super::jobs`].
use std::arch::asm;
use std::arch::x86_64::{__cpuid, _mm_pause};
use std::sync::OnceLock;

use super::viceh_trial::{self, Trial};

/// Whether the processor has them.
pub(super) fn has() -> bool {
    static HAS: OnceLock<bool> = OnceLock::new();
    *HAS.get_or_init(|| __cpuid(0x8000_0000).eax >= 0x8000_0001 && __cpuid(0x8000_0001).ecx >> 29 & 1 != 0)
}

/// Whether a worker rests so in this turn.
pub(super) fn wanted(turn: usize) -> bool {
    static WISHES: OnceLock<Vec<bool>> = OnceLock::new();
    let wishes = WISHES.get_or_init(|| {
        let wishes = wishes(&std::env::var("VICEH_LOOK_REST").unwrap_or_default());
        tracing::info!("viceh-rest: {}", if !has() { "this processor cannot rest for less than the system's scheduler can: it pauses" } else { "workers that look for work rest in between" });
        wishes
    });
    has() && (viceh_trial::on(Trial::LookRest) || wishes.get(turn % wishes.len().max(1)).copied().unwrap_or(false))
}

fn wishes(text: &str) -> Vec<bool> {
    text.split(',').map(str::trim).filter(|w| !w.is_empty()).map(|w| w != "0").collect()
}

/// A line nobody writes: only the time ends a rest.
#[repr(align(64))]
struct Quiet([u8; 64]);

/// Rests for about `ticks` of the processor's clock.
///
/// # Safety
/// [`wanted`] said that it can.
#[inline]
pub(super) unsafe fn rest(ticks: u32) {
    let quiet = Quiet([0; 64]);
    // SAFETY: the caller's.
    unsafe { rest_at((&raw const quiet).cast(), ticks, || false) }
    std::hint::black_box(&quiet.0);
}

/// Rests until the line at `line` is written, or for about `ticks`. Not at all if `ready` says so once the line is watched: a write before that would not
/// be seen.
///
/// # Safety
/// [`has`] said that it can, and `line` may be read.
#[inline]
pub(super) unsafe fn rest_at(line: *const u8, ticks: u32, ready: impl FnOnce() -> bool) {
    const UNTIL_A_TIME: u32 = 1 << 1;
    // SAFETY: the caller's. They read the line's address and write nothing. (LLVM keeps rbx for itself: it is put back.)
    unsafe {
        asm!(".byte 0x0f, 0x01, 0xfa", in("rax") line, in("ecx") 0, in("edx") 0, options(nostack, preserves_flags));
        if ready() {
            return;
        }
        asm!(
            "xchg {time:r}, rbx",
            ".byte 0x0f, 0x01, 0xfb",
            "xchg {time:r}, rbx",
            time = inout(reg) u64::from(ticks) => _,
            in("eax") 0,
            in("ecx") UNTIL_A_TIME,
            options(nostack, preserves_flags)
        );
    }
}

/// Between two looks: about a tenth of a microsecond.
#[inline]
pub(super) fn pause() {
    const PAUSES: u32 = 8;
    for _ in 0..PAUSES {
        _mm_pause();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rest_ends_by_itself() {
        if !has() {
            return;
        }
        // SAFETY: every processor of this kind has a clock.
        let now = || unsafe { std::arch::x86_64::_rdtsc() };
        let mut took: Vec<_> = (0..2000)
            .map(|_| {
                let from = now();
                // SAFETY: it can.
                unsafe { rest(2000) };
                now() - from
            })
            .collect();
        took.sort_unstable();
        println!("a rest of 2000 ticks took {} (half of them), {} (99 of 100)", took[1000], took[1980]);
        assert!(took[1000] < 60_000, "{}", took[1000]);
    }

    #[test]
    fn turns_are_read_as_written() {
        assert_eq!((wishes(""), wishes("0"), wishes("0, 1,0")), (vec![], vec![false], vec![false, true, false]));
    }
}
