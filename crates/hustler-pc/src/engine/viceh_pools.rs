//! viceh-pools: how full the engine's pools of the world's things are, and room for more of the kind that ran out.
//!
//! The engine keeps things of one kind in a pool of a fixed size, and stops the process when it wants one more. The size was made for a console's
//! disk. Here the world can come in faster than what was left behind goes, and after a move across the map the pool of the plainest things, with 55,000
//! places of 192 bytes, was full. So it is made with twice as many: 10 MB. A place in a pool is a number of 17 bits, and the engine asks for the size in
//! one place only, where it makes the pool.
//!
//! `VICEH_POOLS=0` leaves the size as it is. The log says how many places are taken, and the most there ever were.
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering::*};

/// Makes a pool: where, for how many, how large each is.
const MAKES_AT: usize = 0x16C_BE00;
const MAKES_ENTRY: [u8; 8] = [0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x55, 0x53];
static MAKES: AtomicUsize = AtomicUsize::new(0);
/// Where the engine has the pools, and what the log calls them.
const POOLS: [(usize, &str); 3] = [(0x98F_14D0, "plain"), (0x98F_14D8, "moving"), (0x98F_14E0, "lit")];
/// The one that ran out: its size for a console, and of each.
const RAN_OUT: (u32, u32) = (55_000, 0xC0);
/// More than this no pool can have: the last numbers have a meaning of their own.
const MOST: u32 = 0x1_FFFE;

static BASE: AtomicUsize = AtomicUsize::new(0);
static HIGHEST: [AtomicU32; POOLS.len()] = [const { AtomicU32::new(0) }; POOLS.len()];

fn wider() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("VICEH_POOLS").as_deref().map(str::trim) != Ok("0"))
}

/// For how many a pool is made that the engine wants for `count` of `size` bytes.
fn room(count: u32, size: u32, wider: bool) -> u32 {
    if wider && (count, size) == RAN_OUT { (2 * count).min(MOST) } else { count }
}

extern "system" fn makes(pool: usize, count: u32, size: u32) -> usize {
    // SAFETY: the engine's own function, called as the engine does.
    let engines: extern "system" fn(usize, u32, u32) -> usize = unsafe { std::mem::transmute(MAKES.load(Acquire)) };
    let room = room(count, size, wider());
    if room != count {
        tracing::info!("viceh-pools: a pool for {count} things of {size} bytes is made for {room}");
    }
    engines(pool, room, size)
}

/// How many places of each pool are taken, and how many there are.
fn taken() -> [Option<(u32, u32)>; POOLS.len()] {
    let base = BASE.load(Acquire);
    POOLS.map(|(at, _)| {
        if base == 0 {
            return None;
        }
        // SAFETY: a variable of the engine's: nought, or a pool it made, which stays while the game runs.
        unsafe {
            let pool = ((base + at) as *const usize).read_volatile();
            (pool != 0).then(|| (((pool + 0x10) as *const u32).read_volatile(), ((pool + 0xC) as *const u32).read_volatile()))
        }
    })
}

/// Another frame of the world is shown.
pub(crate) fn frame() {
    for (taken, highest) in taken().into_iter().zip(&HIGHEST) {
        highest.fetch_max(taken.map_or(0, |t| t.0), Relaxed);
    }
}

pub(crate) fn line() -> String {
    let each = taken().into_iter().zip(&HIGHEST).zip(POOLS).filter_map(|((taken, highest), (_, name))| {
        let (now, of) = taken?;
        Some(format!("{name} {now} of {of}, {} at the most", highest.load(Relaxed)))
    });
    format!("viceh-pools: {}", each.collect::<Vec<_>>().join("; "))
}

/// # Safety
/// See [`super::install`].
pub(super) unsafe fn install(base: usize) -> Result<(), String> {
    // SAFETY: by contract; `detour` compares the bytes, and ours takes what the engine's does.
    unsafe { larp_loader::detour(base + MAKES_AT, &MAKES_ENTRY, &[], makes as *const () as usize, &MAKES) }
        .map_err(|e| format!("the engine: its pools at +{MAKES_AT:#x}: {e}"))?;
    BASE.store(base, Release);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_pool_that_ran_out_has_more_room() {
        assert_eq!([room(55_000, 0xC0, true), room(55_000, 0xC0, false), room(55_000, 0xE0, true), room(1_000, 0xC0, true)], [110_000, 55_000, 55_000, 1_000]);
        assert!(room(55_000, 0xC0, true) <= MOST);
    }
}
