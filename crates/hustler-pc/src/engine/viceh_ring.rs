//! viceh-ring: what went on around a stall, kept in memory at next to no cost and written down only if there was one.
//!
//! Stalls come once in some flights. What `VICEH_GRAPH` writes would tell them, but it costs a frame too much to be on in each: every line takes a lock
//! and asks Windows for the thread's cycles. Here a thread writes into places of its own, without a lock and by the processor's clock, and only what took
//! [`LONG`] or more. What has not ended yet has a place, too. `VICEH_RING=<file>` switches it on. A thread that looks up every [`LOOKS`] writes
//! `<file>.<n>` when a picture took over [`PICTURE`], when the game's update has not begun for [`STANDS`], and once more when it goes on after that: the
//! last [`BEFORE`] and all since. A third thing nobody else sees: pictures come and updates begin, but the camera, which went along, stands
//! ([`camera`]). And a fourth: a picture that took far longer than those around it, though not long by itself ([`Uneven`]). The third is written when it has stood for [`STILL`], after a second, and when it goes on. The lines are those of `VICEH_GRAPH`, in microseconds of this run, without how long a thread ran. Those that begin with
//! `open` had not ended.
use std::arch::x86_64::_rdtsc;
use std::cell::Cell;
use std::fmt::Write;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering::*, fence};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use windows_sys::Win32::System::Threading::{GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL};

/// A line is written for what took so long (microseconds).
const LONG: u64 = 50;
const LOOKS: Duration = Duration::from_millis(10);
const PICTURE: u64 = 100_000;
const LONG_PICTURE: &str = "a picture took";
const UNEVEN_PICTURE: &str = "an uneven picture took";
/// It is uneven if it took half as long again as the middle one of so many before it, and so much longer (microseconds). One in so long a time is written:
/// the writing itself must not make the next.
const NEAR: usize = 15;
const LONGER: u64 = 6_000;
const REST: Duration = Duration::from_secs(2);
const STANDS: u64 = 200_000;
const BEFORE: u64 = 150_000;
const STILL: u64 = 150_000;
/// So fast it went before (metres a second), and so many pictures were drawn from the same place since: else it stands because somebody wants it to, or
/// because no picture came.
const WENT: f32 = 10.0;
const DRAWN: u32 = 3;
/// So many files at the most for long pictures, and so many for all else: a flight full of the first must not leave out the others.
const MOST: u32 = 40;
/// So many lines a thread keeps, and so many things that have not ended, one within the other.
const PLACES: usize = 4096;
const DEEP: usize = 8;

/// What a line is about.
#[derive(Clone, Copy, PartialEq, Debug)]
#[repr(u8)]
pub(crate) enum What {
    Task,
    LargeTask,
    Records,
    RenderThread,
    Update,
    Shown,
    Reads,
    Stream,
    Textures,
    Card,
    Screen,
    /// One of the game's systems, which an update goes through ([`super::viceh_tick`]).
    System,
    /// From here on the kinds of [`crate::render::slow`], which are told when they are over.
    Spent,
}
const NAMES: [&str; What::Spent as usize] =
    ["task", "large task", "records", "render thread", "update", "shown", "waits for reads", "waits for a stream", "waits for a texture", "waits for the card", "hands the picture over", "system"];

impl What {
    pub(super) fn name(self) -> &'static str {
        NAMES.get(self as usize).copied().unwrap_or("spent")
    }
}

/// Of one thread at a time: only it writes. `packed` is what, the thread and the place, in 8, 24 and 32 bits.
struct Places {
    /// Lines begun, and lines that are whole.
    written: AtomicUsize,
    whole: AtomicUsize,
    lines: [[AtomicU64; 3]; PLACES],
    /// What and when it began (nought: free).
    open: [[AtomicU64; 2]; DEEP],
}

struct Ring {
    file: String,
    /// The clock when it began, and how much of it is a microsecond.
    from: u64,
    since: Instant,
    long: u64,
    all: Mutex<Vec<&'static Places>>,
    /// Those whose thread has ended.
    free: Mutex<Vec<&'static Places>>,
    /// When the update last began and the last picture was shown (the clock; nought: never).
    updated: AtomicU64,
    shown: AtomicU64,
    /// The longest a picture took since the watcher last looked.
    longest: AtomicU64,
    /// The same for an uneven one, and what the last ones took.
    uneven: AtomicU64,
    near: Mutex<Uneven>,
}

/// What the last pictures took, in microseconds.
#[derive(Default)]
struct Uneven(std::collections::VecDeque<u64>);

impl Uneven {
    /// One took so long: whether it is uneven.
    fn is(&mut self, took: u64) -> bool {
        let mut all: Vec<u64> = self.0.iter().copied().collect();
        all.sort_unstable();
        let is = all.len() == NEAR && took > all[NEAR / 2] * 3 / 2 && took > all[NEAR / 2] + LONGER;
        self.0.push_back(took);
        if self.0.len() > NEAR {
            self.0.pop_front();
        }
        is
    }
}

static RING: OnceLock<Ring> = OnceLock::new();

/// Where the pictures are drawn from: the place (floats), when it last changed (microseconds of [`Camera::since`]), whether it went fast then, and how many
/// pictures there were from the same place since.
struct Camera {
    since: OnceLock<Instant>,
    at: [AtomicU32; 3],
    changed: AtomicU64,
    went: AtomicBool,
    same: AtomicU32,
}

static CAMERA: Camera = Camera::new();

impl Camera {
    const fn new() -> Camera {
        Camera { since: OnceLock::new(), at: [const { AtomicU32::new(0) }; 3], changed: AtomicU64::new(0), went: AtomicBool::new(false), same: AtomicU32::new(0) }
    }

    /// The next picture is drawn from `to`, at `now`. (One thread says so.)
    fn drawn(&self, to: [f32; 3], now: u64) {
        let from = self.at.each_ref().map(|n| f32::from_bits(n.load(Relaxed)));
        if from == to {
            self.same.fetch_add(1, Relaxed);
            return;
        }
        let far = (0..3).map(|i| (to[i] - from[i]).powi(2)).sum::<f32>().sqrt();
        let time = now.saturating_sub(self.changed.load(Relaxed)).max(1) as f32 / 1e6;
        self.at.iter().zip(to).for_each(|(n, f)| n.store(f.to_bits(), Relaxed));
        self.went.store(far / time >= WENT, Relaxed);
        self.same.store(0, Relaxed);
        self.changed.store(now, Release);
    }

    fn now(&self) -> u64 {
        self.since.get_or_init(Instant::now).elapsed().as_micros() as u64
    }

    fn place(&self) -> String {
        let [x, y, z] = self.at.each_ref().map(|n| f32::from_bits(n.load(Relaxed)));
        format!("{x:.1} {y:.1} {z:.1}")
    }
}

/// The next picture is drawn from there.
pub(crate) fn camera(to: [f32; 3]) {
    CAMERA.drawn(to, CAMERA.now());
}

/// For the log: whoever has the camera's path finds the time by it.
pub(super) fn line() -> String {
    format!("camera: at {}", CAMERA.place())
}

/// What has been told of a camera that stands: since when, and whether a second time.
#[derive(Default)]
struct Still(Option<(u64, bool)>);

impl Still {
    /// So far back (microseconds) there is something to write, and why.
    fn look(&mut self, camera: &Camera, now: u64) -> Option<(u64, String)> {
        let changed = camera.changed.load(Acquire);
        let lasts = now.saturating_sub(changed);
        match self.0 {
            Some((since, _)) if since != changed => {
                self.0 = None;
                let stood = changed.saturating_sub(since);
                Some((now.saturating_sub(since), format!("the camera goes on after {} ms", stood / 1000)))
            }
            Some((since, false)) if lasts >= 1_000_000 => {
                self.0 = Some((since, true));
                Some((lasts, format!("the camera stands for {} ms", lasts / 1000)))
            }
            None if changed != 0 && lasts >= STILL && camera.went.load(Relaxed) && camera.same.load(Relaxed) >= DRAWN => {
                self.0 = Some((changed, false));
                Some((lasts, format!("the camera stands for {} ms at {}", lasts / 1000, camera.place())))
            }
            _ => None,
        }
    }
}

/// A thread's places, for the next one when it ends.
struct Mine(&'static Places, u64);
impl Drop for Mine {
    fn drop(&mut self) {
        if let Some(ring) = RING.get() {
            ring.free.lock().unwrap_or_else(PoisonError::into_inner).push(self.0);
        }
    }
}
thread_local! {
    static MINE: OnceLock<Mine> = const { OnceLock::new() };
    static DEPTH: Cell<usize> = const { Cell::new(0) };
}

fn ticks() -> u64 {
    // SAFETY: every processor of this kind has it.
    unsafe { _rdtsc() }
}

impl Places {
    fn new() -> &'static Places {
        // SAFETY: noughts are what all of it begins as. (Made in place: it is too large for a stack.)
        Box::leak(unsafe { Box::<Places>::new_zeroed().assume_init() })
    }

    fn write(&self, packed: u64, began: u64, ended: u64) {
        let n = self.written.load(Relaxed);
        let [p, b, e] = &self.lines[n % PLACES];
        // (Who reads meanwhile knows by the count that this place is no longer the old line's.)
        self.written.store(n + 1, Relaxed);
        fence(Release);
        p.store(packed, Relaxed);
        b.store(began, Relaxed);
        e.store(ended, Relaxed);
        self.whole.store(n + 1, Release);
    }

    /// The lines that ended at `from` or later, and what is open.
    fn read(&self, from: u64) -> (Vec<[u64; 3]>, Vec<[u64; 2]>) {
        let last = self.whole.load(Acquire);
        let first = last.saturating_sub(PLACES);
        let mut lines: Vec<_> = (first..last).map(|n| self.lines[n % PLACES].each_ref().map(|w| w.load(Acquire))).collect();
        fence(Acquire);
        // (Those written over while they were read. The one being written is not whole and was not read.)
        let over = self.written.load(Relaxed).saturating_sub(PLACES).saturating_sub(first).min(lines.len());
        lines.drain(..over);
        lines.retain(|l| l[2] >= from && l[1] != 0 && l[1] <= l[2]);
        let open = self.open.each_ref().map(|o| o.each_ref().map(|w| w.load(Acquire)));
        (lines, open.into_iter().filter(|o| o[1] != 0).collect())
    }
}

fn mine<T>(ring: &Ring, f: impl FnOnce(&'static Places, u64) -> T) -> Option<T> {
    MINE.try_with(|mine| {
        let Mine(places, thread) = mine.get_or_init(|| {
            let places = ring.free.lock().unwrap_or_else(PoisonError::into_inner).pop().unwrap_or_else(|| {
                let places = Places::new();
                ring.all.lock().unwrap_or_else(PoisonError::into_inner).push(places);
                places
            });
            // SAFETY: always there.
            Mine(places, u64::from(unsafe { GetCurrentThreadId() } & 0xFF_FFFF) << 32)
        });
        f(places, *thread)
    })
    .ok()
}

fn pack(what: u8, thread: u64, at: usize) -> u64 {
    u64::from(what) << 56 | thread | at as u64 & 0xFFFF_FFFF
}

/// Something that goes on until this is dropped, by the thread that began it.
pub(crate) struct Goes {
    places: &'static Places,
    packed: u64,
    began: u64,
    depth: usize,
    long: u64,
}

impl Drop for Goes {
    fn drop(&mut self) {
        if let Some([_, began]) = self.places.open.get(self.depth) {
            began.store(0, Release);
        }
        DEPTH.set(self.depth);
        let ended = ticks();
        if ended.saturating_sub(self.began) >= self.long {
            self.places.write(self.packed, self.began, ended);
        }
    }
}

/// `what` begins, if this is on.
#[inline]
pub(crate) fn goes(what: What, at: usize) -> Option<Goes> {
    RING.get().and_then(|ring| ring.goes(what, at))
}

impl Ring {
    fn goes(&self, what: What, at: usize) -> Option<Goes> {
        mine(self, |places, thread| {
            let (began, depth) = (ticks(), DEPTH.get());
            let packed = pack(what as u8, thread, at);
            if what == What::Update {
                self.updated.store(began, Relaxed);
            }
            if let Some([p, b]) = places.open.get(depth) {
                p.store(packed, Relaxed);
                b.store(began, Release);
            }
            DEPTH.set(depth + 1);
            Goes { places, packed, began, depth, long: self.long }
        })
    }
}

/// `kind` of [`crate::render::slow`] just took so long.
#[inline]
pub(crate) fn spent(kind: usize, time: Duration) {
    if time.as_micros() as u64 >= LONG
        && let Some(ring) = RING.get()
    {
        let ended = ticks();
        let began = ended.saturating_sub(time.as_micros() as u64 * ring.long / LONG);
        mine(ring, |places, thread| places.write(pack(What::Spent as u8 + kind as u8, thread, 0), began, ended));
    }
}

/// A picture of the world's was shown.
pub(crate) fn shown() {
    let Some(ring) = RING.get() else { return };
    let now = ticks();
    let before = ring.shown.swap(now, Relaxed);
    if before != 0 {
        let took = now.saturating_sub(before);
        ring.longest.fetch_max(took, Relaxed);
        if ring.near.lock().unwrap_or_else(PoisonError::into_inner).is(ring.micros(took)) {
            ring.uneven.fetch_max(took, Relaxed);
        }
        mine(ring, |places, thread| places.write(pack(What::Shown as u8, thread, 0), before, now));
    }
}

pub(super) fn on() -> bool {
    RING.get().is_some()
}

/// What there is to write now, if anything: since when, in microseconds back from now, and why.
#[derive(Default)]
struct Watch {
    /// The update that has been told to stand.
    stood: u64,
}

impl Watch {
    /// `longest`: a picture took so long; `updated`: the clock when the update last began; `lasts`: how long ago (microseconds).
    fn look(&mut self, longest: u64, updated: u64, lasts: u64) -> Option<(u64, String)> {
        if updated != 0 && lasts >= STANDS && self.stood != updated {
            self.stood = updated;
            return Some((lasts, format!("no update for {} ms", lasts / 1000)));
        }
        if longest >= PICTURE {
            return Some((longest, format!("{LONG_PICTURE} {} ms", longest / 1000)));
        }
        None
    }

    /// The same when the update goes on: how long it stood is known by who watches.
    fn goes_on(&mut self, updated: u64) -> bool {
        self.stood != 0 && self.stood != updated && std::mem::take(&mut self.stood) != 0
    }
}

impl Ring {
    fn new(file: String) -> Ring {
        let (since, from) = (Instant::now(), ticks());
        while since.elapsed() < Duration::from_millis(5) {
            std::hint::spin_loop();
        }
        let long = (ticks() - from) * LONG / since.elapsed().as_micros() as u64;
        Ring { file, from, since, long, all: Mutex::default(), free: Mutex::default(), updated: AtomicU64::new(0), shown: AtomicU64::new(0), longest: AtomicU64::new(0), uneven: AtomicU64::new(0), near: Mutex::default() }
    }

    fn micros(&self, ticks: u64) -> u64 {
        ticks * LONG / self.long
    }

    /// All that ended in the last `back` microseconds and what goes on, as text.
    fn text(&self, back: u64) -> String {
        let now = ticks();
        let from = now.saturating_sub(back * self.long / LONG);
        // (By the time that has gone by, not by the first five milliseconds alone.)
        let rate = self.since.elapsed().as_micros() as f64 / (now - self.from).max(1) as f64;
        let at = |t: u64| (t.saturating_sub(self.from) as f64 * rate) as u64;
        let mut text = String::from("what,frame,at,thread,began,ended,ran\n");
        let mut line = |open: &str, packed: u64, began: u64, ended: u64| {
            let (what, thread, place) = ((packed >> 56) as usize, packed >> 32 & 0xFF_FFFF, packed & 0xFFFF_FFFF);
            let name = NAMES.get(what).copied().unwrap_or_else(|| crate::render::slow::name(what - NAMES.len()));
            let _ = writeln!(text, "{open}{name},0,{place:x},{thread},{},{},0", at(began), at(ended));
        };
        for places in self.all.lock().unwrap_or_else(PoisonError::into_inner).iter() {
            let (lines, open) = places.read(from);
            lines.into_iter().for_each(|[packed, began, ended]| line("", packed, began, ended));
            open.into_iter().for_each(|[packed, began]| line("open ", packed, began, now));
        }
        text
    }

    fn watch(&self) {
        // SAFETY: this thread. (It has to run just when nobody else gets to.)
        unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL) };
        let (mut watch, mut stood_from, mut still) = (Watch::default(), 0, Still::default());
        let mut written = [0u32; 3];
        let mut rested = Instant::now();
        while written.iter().any(|&n| n < MOST) {
            std::thread::sleep(LOOKS);
            // (Before the clock: else what begins in between lies ahead of it. And nothing counts before the world's first picture.)
            let (updated, longest) = (self.updated.load(Relaxed), self.micros(self.longest.swap(0, Relaxed)));
            if self.shown.load(Relaxed) == 0 {
                continue;
            }
            let now = ticks();
            let told = if watch.goes_on(updated) {
                let back = self.micros(now.saturating_sub(stood_from));
                Some((back, format!("the update goes on after {} ms", self.micros(updated.saturating_sub(stood_from)) / 1000)))
            } else {
                watch.look(longest, updated, self.micros(now.saturating_sub(updated)))
            };
            if watch.stood != 0 {
                stood_from = watch.stood;
            }
            let uneven = self.micros(self.uneven.swap(0, Relaxed));
            let told = told.or_else(|| still.look(&CAMERA, CAMERA.now())).or_else(|| {
                (uneven != 0 && rested.elapsed() >= REST).then(|| (uneven, format!("{UNEVEN_PICTURE} {} ms", uneven / 1000)))
            });
            let Some((back, why)) = told else { continue };
            rested = Instant::now();
            let n = written.iter().sum::<u32>();
            let of = &mut written[if why.starts_with(LONG_PICTURE) { 1 } else if why.starts_with(UNEVEN_PICTURE) { 2 } else { 0 }];
            if *of >= MOST {
                continue;
            }
            *of += 1;
            let file = format!("{}.{n}", self.file);
            let text = self.text(back + BEFORE);
            match std::fs::write(&file, text) {
                Ok(()) => tracing::warn!("viceh-ring: {why}: {file}"),
                Err(e) => tracing::warn!("viceh-ring: {why}: {file}: {e}"),
            }
        }
    }
}

/// Before the engine's threads begin.
pub(super) fn install() {
    let Ok(file) = std::env::var("VICEH_RING") else { return };
    if RING.set(Ring::new(file)).is_ok() {
        let _ = std::thread::Builder::new().name("viceh-ring".into()).spawn(|| RING.get().map(Ring::watch));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_uneven_among_even_ones_and_not_where_all_are_slow() {
        let mut near = Uneven::default();
        assert!(!near.is(90_000), "nobody knows yet what is usual");
        assert!((0..20).all(|n| !near.is(17_000 + n * 100)));
        assert_eq!([24_000, 34_000, 18_000].map(|t| near.is(t)), [false, true, false]);
        // It gets slower for good: told until the middle one is a slow one.
        let told = (0..40).filter(|_| near.is(40_000)).count();
        assert!((5..=8).contains(&told), "{told}");
        // Half as long again of very little is nothing anyone sees.
        let mut near = Uneven::default();
        assert!((0..20).all(|_| !near.is(5_000)) && !near.is(10_000));
    }

    #[test]
    fn a_line_is_kept_until_its_place_is_needed_and_none_is_mixed_up() {
        let places = Places::new();
        for n in 1..=PLACES as u64 + 10 {
            places.write(n, n, n + 1);
        }
        let (lines, open) = places.read(0);
        assert_eq!((lines.len(), lines[0], open.len()), (PLACES, [11, 11, 12], 0));
        assert_eq!(places.read(PLACES as u64 + 10).0.len(), 2, "only what ended since then");
        // One thread writes, the other reads: each line is all of one, or not there.
        std::thread::scope(|s| {
            let writes = s.spawn(|| (1..400_000u64).for_each(|n| places.write(n, n, n)));
            while !writes.is_finished() {
                assert!(places.read(0).0.iter().all(|l| l[0] == l[1] && (l[1] == l[2] || l[1] + 1 == l[2])));
            }
        });
    }

    #[test]
    fn what_is_long_or_goes_on_is_written_and_what_is_short_is_not() {
        let ring = Ring::new(String::new());
        {
            let _outer = ring.goes(What::Update, 0x1234);
            drop(ring.goes(What::Records, 7));
            {
                let _inner = ring.goes(What::Card, 9);
                std::thread::sleep(Duration::from_millis(2));
            }
            let text = ring.text(1_000_000);
            let lines: Vec<_> = text.lines().skip(1).collect();
            assert_eq!(lines.len(), 2, "{text}");
            assert!(lines[0].starts_with("waits for the card,0,9,") && lines[1].starts_with("open update,0,1234,"), "{text}");
            let times: Vec<u64> = lines[0].split(',').skip(4).map(|n| n.parse().unwrap()).collect();
            assert!((1_500..200_000).contains(&(times[1] - times[0])), "{text}");
        }
        assert!(!ring.text(1_000_000).contains("open "));
        assert_ne!(ring.updated.load(Relaxed), 0);
    }

    #[test]
    fn a_camera_that_went_and_stands_is_told_and_one_nobody_moves_is_not() {
        let (c, mut s) = (Camera::new(), Still::default());
        let ms = |n: u64| n * 1000;
        // Walks a metre a second, then stands.
        (1..10).for_each(|n| c.drawn([n as f32 / 10.0, 0.0, 0.0], ms(100 * n)));
        (0..20).for_each(|n| c.drawn([0.9, 0.0, 0.0], ms(1000 + n)));
        assert!(s.look(&c, ms(2000)).is_none());
        // Drives 40 metres a second, and no picture comes: that is for others to tell.
        (0..50).for_each(|n| c.drawn([n as f32 * 0.8, 5.0, 0.0], ms(3000 + 20 * n)));
        let last = 3000 + 20 * 49;
        assert!(s.look(&c, ms(last + 400)).is_none());
        // Pictures come, from the same place.
        (0..3).for_each(|_| c.drawn([39.2, 5.0, 0.0], ms(last + 100)));
        assert!(s.look(&c, ms(last + 149)).is_none());
        assert_eq!(s.look(&c, ms(last + 160)), Some((ms(160), "the camera stands for 160 ms at 39.2 5.0 0.0".to_owned())));
        assert!(s.look(&c, ms(last + 900)).is_none());
        assert!(s.look(&c, ms(last + 1000)).is_some() && s.look(&c, ms(last + 1500)).is_none());
        c.drawn([80.0, 5.0, 0.0], ms(last + 1600));
        assert_eq!(s.look(&c, ms(last + 1610)), Some((ms(1610), "the camera goes on after 1600 ms".to_owned())));
        assert!(s.look(&c, ms(last + 1620)).is_none());
    }

    #[test]
    fn a_stand_is_told_once_and_when_it_is_over() {
        let mut w = Watch::default();
        assert!(w.look(PICTURE - 1, 5, STANDS - 1).is_none() && !w.goes_on(5));
        assert!(w.look(0, 0, u64::MAX).is_none(), "no update has begun yet");
        assert_eq!(w.look(PICTURE, 5, 1).unwrap().0, PICTURE);
        assert!(w.look(0, 5, STANDS).is_some() && w.look(0, 5, 2 * STANDS).is_none() && !w.goes_on(5));
        assert!(w.goes_on(6) && !w.goes_on(6) && !w.goes_on(7));
        assert!(w.look(0, 7, STANDS).is_some());
    }
}
