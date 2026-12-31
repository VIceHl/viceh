//! viceh-streams: what streams of the game's files unpacked to a moment ago.
//!
//! Driving fast, the engine lets go of parts of the world and wants them again seconds later: half of what is unpacked was unpacked before, a third of that
//! within three seconds. On the console a piece of hardware does that, here a processor that has other work. So what is wanted a second time stays here, and
//! is only copied the third time. (To keep all from the first time on would push out what comes again for the sake of what does not.)
//!
//! The memory is a ring of segments ([`SEGMENT`]). The oldest is written anew when there is no room left. Who copies out of one or into it holds it, and one
//! that is held is not written anew: then nothing is kept for once. How much memory it takes goes by what the PC has ([`room_for`]);
//! `VICEH_STREAMS=<MiB>` says otherwise, `0` for none.
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::*};
use std::sync::{Mutex, OnceLock, PoisonError};

use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc};
use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

use crate::engine::viceh_trial::{self, Trial};

const SEGMENT: usize = 32 << 20;
/// Shorter ones are unpacked in no time.
const LEAST: usize = 1 << 10;
const MOST: usize = SEGMENT / 2;
/// So many that came once are remembered.
const ONCE: usize = 1 << 18;

/// Which stream: its file (by its address: a file stays), where it begins, how long it is, and the room for what it unpacks to.
pub(super) type Key = (usize, u64, u32, u32);

#[derive(Clone, Copy)]
struct Place {
    segment: usize,
    at: usize,
    bytes: usize,
}

struct Segment {
    memory: usize,
    /// How many copy out of it or into it.
    held: AtomicU32,
}

#[derive(Default)]
struct Kept {
    places: HashMap<Key, Place>,
    once: HashSet<Key>,
    /// What is in each segment, and the one that is written now, up to where.
    keys: Vec<Vec<Key>>,
    now: usize,
    used: usize,
}

pub(super) struct Streams {
    segments: Vec<Segment>,
    kept: Mutex<Kept>,
    /// Copied out, with their bytes; copied in; not kept as the segment was held.
    counts: [AtomicU64; 4],
}

/// The segment is no longer held.
struct Held<'a>(&'a Segment);
impl Drop for Held<'_> {
    fn drop(&mut self) {
        self.0.held.fetch_sub(1, Release);
    }
}

/// How much a PC with so much memory can spare: the game itself takes some eleven.
fn room_for(memory: u64) -> usize {
    match memory >> 30 {
        0..12 => 0,
        12..20 => 512 << 20,
        20..28 => 1 << 30,
        _ => 2 << 30,
    }
}

impl Streams {
    /// For so many bytes (none: there is no memory for it, or none wanted).
    fn new(bytes: usize) -> Option<Streams> {
        let count = bytes / SEGMENT;
        if count < 3 {
            return None;
        }
        // SAFETY: fresh memory. (Windows gives a page of it when it is first written.)
        let memory = unsafe { VirtualAlloc(std::ptr::null(), count * SEGMENT, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE) } as usize;
        (memory != 0).then(|| Streams {
            segments: (0..count).map(|n| Segment { memory: memory + n * SEGMENT, held: AtomicU32::new(0) }).collect(),
            kept: Mutex::new(Kept { keys: vec![Vec::new(); count], ..Default::default() }),
            counts: Default::default(),
        })
    }

    fn kept(&self) -> std::sync::MutexGuard<'_, Kept> {
        self.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn hold(&self, segment: usize) -> Held<'_> {
        self.segments[segment].held.fetch_add(1, Acquire);
        Held(&self.segments[segment])
    }

    /// Fills `out` from its beginning on with what the stream unpacks to, if it is here, and says how far.
    pub(super) fn get(&self, key: &Key, out: &mut [u8]) -> Option<usize> {
        let (place, _held) = {
            let kept = self.kept();
            let place = *kept.places.get(key)?;
            (place, self.hold(place.segment))
        };
        let out = out.get_mut(..place.bytes)?;
        // SAFETY: written before it could be found, and nobody writes there while it is held.
        out.copy_from_slice(unsafe { std::slice::from_raw_parts((self.segments[place.segment].memory + place.at) as *const u8, place.bytes) });
        self.counts[0].fetch_add(1, Relaxed);
        self.counts[1].fetch_add(place.bytes as u64, Relaxed);
        Some(place.bytes)
    }

    /// The stream was unpacked to this: it stays, if it is not the first time.
    pub(super) fn keep(&self, key: Key, unpacked: &[u8]) {
        if !(LEAST..=MOST).contains(&unpacked.len()) {
            return;
        }
        let bytes = unpacked.len().next_multiple_of(64);
        let (place, _held) = {
            let kept = &mut *self.kept();
            if !viceh_trial::on(Trial::StreamsFirst) && !kept.once.remove(&key) {
                if kept.once.len() >= ONCE {
                    kept.once.clear();
                }
                kept.once.insert(key);
                return;
            }
            if kept.places.contains_key(&key) {
                return;
            }
            if kept.used + bytes > SEGMENT {
                let next = (kept.now + 1) % self.segments.len();
                // (Held only under the lock.)
                if self.segments[next].held.load(Acquire) != 0 {
                    self.counts[3].fetch_add(1, Relaxed);
                    return;
                }
                for old in std::mem::take(&mut kept.keys[next]) {
                    kept.places.remove(&old);
                }
                (kept.now, kept.used) = (next, 0);
            }
            let place = Place { segment: kept.now, at: kept.used, bytes: unpacked.len() };
            kept.used += bytes;
            (place, self.hold(place.segment))
        };
        // SAFETY: room only this call was given, in a segment that is held.
        unsafe { std::ptr::copy_nonoverlapping(unpacked.as_ptr(), (self.segments[place.segment].memory + place.at) as *mut u8, unpacked.len()) };
        let kept = &mut *self.kept();
        // (Another thread may have unpacked the same meanwhile.)
        if kept.places.insert(key, place).is_none() {
            kept.keys[place.segment].push(key);
        } else {
            kept.keys.iter_mut().enumerate().filter(|(n, _)| *n != place.segment).for_each(|(_, keys)| keys.retain(|k| *k != key));
            if !kept.keys[place.segment].contains(&key) {
                kept.keys[place.segment].push(key);
            }
        }
        self.counts[2].fetch_add(1, Relaxed);
    }

    fn line(&self) -> String {
        let [out, bytes, kept, held] = self.counts.each_ref().map(|n| n.load(Relaxed));
        format!("{out} streams copied instead of unpacked, {} MiB; {kept} kept in {} MiB, {held} not", bytes >> 20, self.segments.len() * SEGMENT >> 20)
    }
}

static STREAMS: OnceLock<Option<Streams>> = OnceLock::new();

/// (None: nothing is kept on this PC.)
pub(super) fn streams() -> Option<&'static Streams> {
    let make = || {
        // SAFETY: a structure of numbers, which says how long it is.
        let memory = unsafe {
            let mut all = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..std::mem::zeroed() };
            if GlobalMemoryStatusEx(&mut all) == 0 { 0 } else { all.ullTotalPhys }
        };
        let asked = std::env::var("VICEH_STREAMS").ok().and_then(|v| v.trim().parse::<usize>().ok());
        let bytes = asked.map_or_else(|| room_for(memory), |mib| mib << 20);
        tracing::info!("viceh-streams: {} MiB for what streams unpacked to", bytes >> 20);
        Streams::new(bytes)
    };
    STREAMS.get_or_init(make).as_ref()
}

/// For the log.
pub(super) fn line() -> String {
    STREAMS.get().and_then(Option::as_ref).map_or_else(|| "no streams are kept".into(), Streams::line)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(n: u64) -> Key {
        (1, n, 7, 9)
    }

    #[test]
    fn what_comes_twice_is_there_the_third_time_until_newer_ones_take_its_place() {
        let s = Streams::new(3 * SEGMENT).unwrap();
        let of = |n: u64| vec![n as u8 + 1; 8 << 20];
        let mut out = vec![0; 9 << 20];
        assert_eq!(s.get(&key(0), &mut out), None);
        s.keep(key(0), &of(0));
        assert_eq!(s.get(&key(0), &mut out), None, "once is no reason");
        s.keep(key(0), &of(0));
        assert_eq!(s.get(&key(0), &mut out), Some(8 << 20));
        assert!(out[..8 << 20] == of(0) && out[8 << 20..].iter().all(|b| *b == 0));
        assert_eq!(s.get(&key(0), &mut [0; 100]), None, "no room for it");
        for n in 1..12 {
            (0..2).for_each(|_| s.keep(key(n), &of(n)));
        }
        // Twelve fill all three segments.
        assert!((0..12).all(|n| s.get(&key(n), &mut out).is_some() && out[0] == n as u8 + 1));
        // The next one takes the place of the oldest four, unless somebody is copying one of them.
        let held = s.hold(0);
        (0..2).for_each(|_| s.keep(key(12), &of(12)));
        assert!(s.get(&key(12), &mut out).is_none() && s.get(&key(0), &mut out).is_some());
        drop(held);
        (0..2).for_each(|_| s.keep(key(12), &of(12)));
        assert_eq!((0..13).filter(|&n| s.get(&key(n), &mut out).is_some()).collect::<Vec<_>>(), [4, 5, 6, 7, 8, 9, 10, 11, 12]);
        s.keep(key(20), &[1; 10]);
        s.keep(key(20), &[1; 10]);
        assert_eq!(s.get(&key(20), &mut out), None, "too short to be worth it");
    }

    #[test]
    fn many_threads_get_what_belongs_to_the_key() {
        let s = Streams::new(3 * SEGMENT).unwrap();
        std::thread::scope(|scope| {
            for t in 0..6u64 {
                let s = &s;
                scope.spawn(move || {
                    let mut out = vec![0; 5 << 20];
                    for i in 0..600u64 {
                        let n = (i * 7 + t * 13) % 60;
                        let bytes = (1 << 20) + n as usize * 50_000;
                        match s.get(&key(n), &mut out) {
                            Some(got) => assert!(got == bytes && out[..got].iter().step_by(997).all(|b| *b == n as u8), "{n}"),
                            None => s.keep(key(n), &vec![n as u8; bytes]),
                        }
                    }
                });
            }
        });
        assert!(s.counts[0].load(Relaxed) > 0);
        let kept = s.kept();
        assert_eq!(kept.places.len(), kept.keys.iter().map(Vec::len).sum::<usize>());
    }

    #[test]
    fn a_small_pc_keeps_none() {
        assert_eq!([8u64, 16, 24, 32, 64].map(|g| room_for((g << 30) - (200 << 20)) >> 20), [0, 512, 1024, 2048, 2048]);
        assert!(Streams::new(0).is_none());
    }
}
