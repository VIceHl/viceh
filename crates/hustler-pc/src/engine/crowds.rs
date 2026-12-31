//! How many people and cars there are: five functions of the engine's say how full its streets are to be, and each answers with its number times the
//! player's now.
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering::{Acquire, Relaxed, Release}};

use larp_game::hooks::Hooks;

/// So much more than the engine would have at the most.
const MOST: f32 = 1.5;
const AS_IT_IS: u32 = 1f32.to_bits();

/// Floats, by the engine's functions as [`times`] has them: what each answer is multiplied by, and what is added to it (nought, but for [`hold`]).
static TIMES: [AtomicU32; 5] = [const { AtomicU32::new(AS_IT_IS) }; 5];
static MORE: [AtomicU32; 5] = [const { AtomicU32::new(0) }; 5];
/// What each answered last, before that.
static LAST: [AtomicU32; 5] = [const { AtomicU32::new(0) }; 5];
/// Those whose answer is held, a bit each.
static HELD: AtomicU32 = AtomicU32::new(0);
const AT_ONCE: usize = 0;
const PEOPLE: usize = 1;
const BUSY: usize = 2;
const CARS: usize = 3;
const PARKED: usize = 4;

fn set(which: usize, share: f32) {
    if HELD.load(Acquire) & 1 << which == 0 {
        TIMES[which].store(share.to_bits(), Release);
    }
}

/// For measuring only: two flights differ by how full the streets are, and `VICEH_STREETS=<people>,<busy>,<at once>,<cars>,<parked>` has the engine's
/// functions answer the same in each (the order and the numbers are those of [`line`]; what is no number is left to the engine).
fn hold(asked: &str) {
    for (which, n) in [PEOPLE, BUSY, AT_ONCE, CARS, PARKED].into_iter().zip(asked.split(',')) {
        if let Some(n) = n.trim().parse::<f32>().ok().filter(|n| n.is_finite() && *n >= 0.0) {
            HELD.fetch_or(1 << which, Release);
            TIMES[which].store(0, Release);
            MORE[which].store(n.to_bits(), Release);
        }
    }
}

fn share(asked: Option<f32>) -> f32 {
    asked.filter(|s| s.is_finite()).map_or(1.0, |s| s.clamp(0.0, MOST))
}

/// People, as a share of what the engine would have.
pub fn set_people(asked: Option<f32>) {
    let share = share(asked);
    set(PEOPLE, share);
    set(BUSY, share);
    // (That never becomes more: the engine has room for just as many.)
    set(AT_ONCE, share.min(1.0));
}

/// Cars, on the road and parked.
pub fn set_cars(asked: Option<f32>) {
    set(CARS, share(asked));
    set(PARKED, share(asked));
}

/// `$ours`: the engine's function (what it is given goes through untouched), and its number times and plus what is there for `$which`.
macro_rules! times {
    ($($ours:ident, $engines:ident, $which:ident;)*) => {$(
        static $engines: AtomicUsize = AtomicUsize::new(0);
        #[unsafe(naked)]
        extern "C" fn $ours() {
            core::arch::naked_asm!(
                "pushfq",
                "sub rsp, 0x20",
                "call qword ptr [rip + {engines}]",
                "vmovss dword ptr [rip + {last} + {at}], xmm0",
                "vmulss xmm0, xmm0, dword ptr [rip + {times} + {at}]",
                "vaddss xmm0, xmm0, dword ptr [rip + {more} + {at}]",
                "add rsp, 0x20",
                "popfq",
                "ret",
                engines = sym $engines,
                times = sym TIMES,
                more = sym MORE,
                last = sym LAST,
                at = const 4 * $which,
            )
        }
    )*};
}
times! {
    people_at_once, PEOPLE_AT_ONCE, AT_ONCE;
    people, PEOPLE_THERE, PEOPLE;
    people_busy, PEOPLE_BUSY, BUSY;
    cars, CARS_THERE, CARS;
    cars_parked, CARS_PARKED, PARKED;
}

/// What the engine asked for last, for the log: whether a street is empty because it wanted it so.
pub(super) fn line() -> String {
    let [at_once, people, busy, cars, parked] = LAST.each_ref().map(|n| f32::from_bits(n.load(Relaxed)));
    format!("streets: the engine asks for {people:.3} of its people, {busy:.3} of those with something to do, {at_once:.3} at once; {cars:.3} of its cars, {parked:.3} parked")
}

/// # Safety
/// See [`super::install`].
pub(super) unsafe fn install(base: usize, hooks: &'static Hooks) -> Result<(), String> {
    if let Ok(asked) = std::env::var("VICEH_STREETS") {
        hold(&asked);
        tracing::info!("streets: held at {asked} (people, busy, at once, cars, parked)");
    }
    const WHAT: &str = "how full the streets are";
    let p = super::known(hooks.population.as_ref(), WHAT)?;
    for (f, ours, engines) in [
        (&p.ped_desired_scale, people_at_once as *const () as usize, &PEOPLE_AT_ONCE),
        (&p.ped_density, people as *const () as usize, &PEOPLE_THERE),
        (&p.ped_scenario_density, people_busy as *const () as usize, &PEOPLE_BUSY),
        (&p.vehicle_density, cars as *const () as usize, &CARS_THERE),
        (&p.vehicle_parked_density, cars_parked as *const () as usize, &CARS_PARKED),
    ] {
        // SAFETY: by contract.
        unsafe { super::before(base, f, ours, engines, WHAT) }?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_engines_numbers_are_multiplied() {
        extern "C" fn engines(a: f32, b: u32) -> f32 {
            a * b as f32
        }
        for slot in [&PEOPLE_AT_ONCE, &PEOPLE_THERE, &PEOPLE_BUSY, &CARS_THERE, &CARS_PARKED] {
            slot.store(engines as *const () as usize, Release);
        }
        let all = || {
            [people_at_once, people, people_busy, cars, cars_parked].map(|f: extern "C" fn()| {
                // SAFETY: each passes everything on to the function above.
                unsafe { std::mem::transmute::<extern "C" fn(), extern "C" fn(f32, u32) -> f32>(f)(0.5, 4) }
            })
        };
        assert_eq!(all(), [2.0; 5]);
        assert!(line().ends_with("2.000 at once; 2.000 of its cars, 2.000 parked"), "{}", line());
        set_people(Some(1.25));
        set_cars(Some(0.5));
        assert_eq!(all(), [2.0, 2.5, 2.5, 1.0, 1.0]);
        assert!(line().contains("asks for 2.000 of its people"), "the engine's number, not ours: {}", line());
        set_people(Some(9.0));
        set_cars(Some(f32::NAN));
        assert_eq!(all(), [2.0, 3.0, 3.0, 2.0, 2.0]);
        set_people(Some(-1.0));
        set_cars(None);
        assert_eq!(all(), [0.0, 0.0, 0.0, 2.0, 2.0]);
        set_people(None);
        assert_eq!(all(), [2.0; 5]);
        // (Held for good: the last one in here.)
        hold("0.25, -, x, 0.75");
        assert_eq!(all(), [2.0, 0.25, 2.0, 0.75, 2.0]);
        set_people(Some(0.5));
        set_cars(Some(0.5));
        assert_eq!(all(), [1.0, 0.25, 1.0, 0.75, 1.0]);
        assert!(line().contains("asks for 2.000 of its people"), "still the engine's: {}", line());
    }
}
