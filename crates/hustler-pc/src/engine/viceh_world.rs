//! viceh-world: which parts of the world around the camera come late, how late, and a trial that asks for those first.
//!
//! Every update the game makes a list of the parts it wants, by the range each kind of them has, and asks for those that are not in memory, near ones and far
//! ones alike. Then it looks at a small box around the camera: while a wanted part that touches it is not in memory, the simulation stands and with it the
//! camera. With the ring on it is told when each such part was first wanted and when it was there.
//!
//! Once an update the engine chooses what to load next ([`choose`]): each file whose own needs are met comes with a score, from a function per class of asker,
//! the classes take turns, and the best of each go first. What a file needs has the file's score if that is greater.
//!
//! The game gives each part of the world the greatest score there is, near or far. The trial `near-first` asks the game's own question once more, for a larger
//! box that reaches ahead along the camera's way. The few parts that lack there keep that score and all other parts of the world get half of it, which is
//! still more than anything else has. It loads no more than without, only in another order.
//!
//! The range is the same however fast one goes: 150 m are three seconds at 50 m/s, and some parts take a little longer. The trial `ground-ahead` asks once
//! more, from a place ahead on the way, so far that what is wanted reaches as far as one goes in `VICEH_GROUND_AHEAD_S` seconds (five), at least the game's
//! own range and at most twice that. The box that pauses the game stays where it is.
//!
//! 512 files may be on their way at once, and 1,024 in two modes of the engine's own. The trial `more-places` allows 1,024 always: the choosing is shown 512
//! fewer than there are, as soon as there are so many.
use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering::*};
use std::sync::{Mutex, PoisonError, RwLock};
use std::time::Instant;

use larp_game::hooks::Function;

use super::viceh_trial::{self, Trial};

/// Looks at the box. Its object has the pause it holds, half the box's size, the wanted parts and a word of state for each part there is.
static NEAR: AtomicUsize = AtomicUsize::new(0);
const NEAR_IS_THERE: Function = Function { rva: 0x23D_5150, entry: &[0x56, 0x57, 0x53, 0x48, 0x81, 0xEC, 0xA0, 0x01, 0x00, 0x00], rip_relative: &[] };
/// Is called for each part that touches the box and is not in the world. It puts the part's number among the files into a list.
static LACKS: AtomicUsize = AtomicUsize::new(0);
const ONE_LACKS: Function = Function { rva: 0x23D_5270, entry: &[0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x28], rip_relative: &[] };

const STORE: usize = 0x8;
const STATES: usize = 0x18;
const WANTED: usize = 0x8C;
const HALF: usize = 0x114;
/// Ranges by kind, and what each is multiplied by.
const RANGES: usize = 0x11C;
const FACTORS: usize = 0x138;
const HELD: usize = 0x160;
/// Of the store's table: the part's place in memory, or nought.
const IN_MEMORY: usize = 0x68;
/// Both bits: the game demands it by itself, wherever the camera is.
const DEMANDED: u16 = 0x180;
const NUMBER: u32 = 0x3F_FFFF;
const FILE: u32 = 0xFFF_FFFF;
/// Where a store has its first number among the files.
const FIRST_FILE: usize = 8;

/// The game's object, as its own functions read it.
#[derive(Clone, Copy)]
struct World(usize);

impl World {
    /// # Safety
    /// The object is the game's, on the thread that looks at it, and `T` lies at `at`.
    unsafe fn get<T: Copy>(self, at: usize) -> T {
        // SAFETY: by contract.
        unsafe { ((self.0 + at) as *const T).read_unaligned() }
    }

    unsafe fn state(self, part: u32) -> u16 {
        // SAFETY: by contract; each part there is has a word.
        unsafe { ((self.get::<usize>(STATES) + (part & NUMBER) as usize * 2) as *const u16).read() }
    }

    unsafe fn there(self, part: u32) -> bool {
        // SAFETY: by contract; as the game itself asks.
        unsafe {
            let store = self.get::<usize>(STORE);
            let f = ((store as *const usize).read() + IN_MEMORY) as *const usize;
            std::mem::transmute::<usize, extern "system" fn(usize, u32) -> usize>(f.read())(store, part) != 0
        }
    }

    /// The part's number among the files.
    unsafe fn file(self, part: u32) -> u32 {
        // SAFETY: by contract: the store's first number among the files.
        unsafe { ((self.get::<usize>(STORE) + FIRST_FILE) as *const u32).read().wrapping_add(part & NUMBER) & FILE }
    }

    unsafe fn wanted(self) -> Vec<u32> {
        // SAFETY: by contract.
        unsafe {
            let n = self.get::<u32>(WANTED) as usize;
            if n == 0 { Vec::new() } else { std::slice::from_raw_parts(self.get::<*const u32>(WANTED + 4), n).to_vec() }
        }
    }

    /// How far from the camera a part of this state is wanted, in metres.
    unsafe fn range(self, state: u16) -> f32 {
        let kind = usize::from(state >> 9);
        // SAFETY: by contract; there are seven kinds.
        if kind < 7 { unsafe { self.get::<f32>(RANGES + 4 * kind) * self.get::<f32>(FACTORS + 4 * kind) } } else { 0.0 }
    }
}

/// A part that is wanted: since when, how long until it was there, and whether the game stood for it.
#[derive(Clone, Copy)]
struct Part {
    since: Instant,
    look: u64,
    there: Option<f32>,
    /// It was in memory when it was first seen here.
    before: bool,
    /// Its number among the files, its state then and how long it had been wanted.
    late: Option<(u32, u16, f32)>,
}

#[derive(Default)]
struct Parts {
    of: usize,
    looks: u64,
    parts: HashMap<u32, Part>,
    /// How long each took that came since the last line, in milliseconds.
    took: Vec<f32>,
    /// Of those: how long each waited for what it needs, to be chosen, and to be loaded.
    parted: Vec<[f32; 3]>,
    /// So many were wanted no more before they came.
    left: u32,
    /// The game stands since then; how often it stood, how long in all and at the longest, and how late the latest part came (milliseconds).
    stands: Option<Instant>,
    stood: (u32, f32, f32),
    latest: f32,
    told: Option<Instant>,
}

impl Parts {
    /// One look at those that are `wanted` now. Gives back those that have come.
    fn look(&mut self, now: Instant, wanted: &[u32], there: impl Fn(u32) -> bool) -> Vec<(u32, Part)> {
        self.looks += 1;
        let (look, first) = (self.looks, self.looks == 1);
        let mut came = Vec::new();
        for &number in wanted {
            let part = self.parts.entry(number).or_insert_with(|| Part { since: now, look, there: None, before: first || there(number), late: None });
            part.look = look;
            if part.before || part.there.is_some() {
                continue;
            }
            let ms = now.duration_since(part.since).as_secs_f32() * 1000.0;
            if there(number) {
                part.there = Some(ms);
                self.took.push(ms);
                came.push((number, *part));
            }
        }
        let left = &mut self.left;
        self.parts.retain(|_, part| {
            *left += u32::from(part.look != look && !part.before && part.there.is_none());
            part.look == look
        });
        came
    }

    /// Half of those that came took so long, nine of ten, and the slowest.
    fn times(&mut self) -> (usize, [f32; 3]) {
        let mut took = std::mem::take(&mut self.took);
        took.sort_by(f32::total_cmp);
        let at = |tenths: usize| took.get((took.len() * tenths / 10).min(took.len().saturating_sub(1))).copied().unwrap_or(0.0);
        (took.len(), [at(5), at(9), at(10)])
    }
}

/// Makes the list of the parts that are wanted, for each place the game wants the world around.
static LISTS_WANTED: AtomicUsize = AtomicUsize::new(0);
const LIST_WANTED: Function = Function {
    rva: 0x23D_4A50,
    entry: &[0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xEC, 0x88, 0x00, 0x00, 0x00],
    rip_relative: &[],
};
/// Puts the parts wanted around one place into a list.
const AROUND: usize = 0x23D_4E60;
/// The game's memory: so much of it on such a boundary, and back.
const TAKE: usize = 0x4D9_C140;
const GIVE_BACK: usize = 0x4D9_C130;
/// The object's: the list in the making, for each place where its parts begin and end in that, the number of places and the places.
const MAKING: usize = 0xA8;
const SPANS: usize = 0xB8;
const PLACES: usize = 0xF8;
const HOW_MANY: usize = 0x100;
/// The half of the world whose parts pause the game when they lack, by its asker.
const GROUND: u16 = 6;

/// The game's list: room, how many there are, and where.
#[repr(C)]
struct List<T> {
    room: u32,
    n: u32,
    at: *mut T,
}

impl<T: Copy> List<T> {
    /// # Safety
    /// The game's own list, which nobody else uses now, or an empty one.
    unsafe fn items(&self) -> &[T] {
        // SAFETY: by contract.
        if self.n == 0 { &[] } else { unsafe { std::slice::from_raw_parts(self.at, self.n as usize) } }
    }

    /// # Safety
    /// See [`List::items`]; `take` and `give_back` are for the memory it lies in.
    unsafe fn append(&mut self, more: &[T], take: extern "system" fn(usize, usize) -> *mut T, give_back: extern "system" fn(*mut T)) {
        let n = self.n as usize + more.len();
        if n > self.room as usize {
            let room = n + n / 2;
            let at = take(align_of::<T>(), room * size_of::<T>());
            if at.is_null() {
                return;
            }
            // SAFETY: by contract; the new place has room for more than there are.
            unsafe { at.copy_from_nonoverlapping(self.items().as_ptr(), self.n as usize) };
            if !self.at.is_null() {
                give_back(self.at);
            }
            (self.at, self.room) = (at, room as u32);
        }
        // SAFETY: there is room now.
        unsafe { self.at.add(self.n as usize).copy_from_nonoverlapping(more.as_ptr(), more.len()) };
        self.n = n as u32;
    }
}

/// A place the world is wanted around, as the game has it: a box, of which the middle counts, of what form it is, and whether it is in use.
#[repr(C, align(16))]
#[derive(Clone, Copy)]
struct Place {
    corners: [[f32; 4]; 2],
    others: [f32; 12],
    form: u32,
    _kind: u32,
    _kinds: u16,
    _by_range: u8,
    _a: u8,
    used: u8,
    _b: [u8; 3],
}
const _: () = assert!(size_of::<Place>() == 0x60 && std::mem::offset_of!(Place, form) == 0x50 && std::mem::offset_of!(Place, used) == 0x5C);

impl Place {
    fn middle(&self) -> [f32; 3] {
        [0, 1, 2].map(|i| (self.corners[0][i] + self.corners[1][i]) / 2.0)
    }

    fn moved(mut self, by: [f32; 3]) -> Place {
        self.corners.iter_mut().for_each(|c| (0..3).for_each(|i| c[i] += by[i]));
        self
    }
}

/// So far ahead of a place the second one lies, along the way: what is wanted reaches `seconds` of the way, at least `range` and at most twice that.
fn further(speed: [f32; 3], range: f32, seconds: f32) -> [f32; 3] {
    let fast = speed.iter().map(|v| v * v).sum::<f32>().sqrt();
    let far = (fast * seconds - range).clamp(0.0, range.max(0.0));
    if far < 1.0 { [0.0; 3] } else { speed.map(|v| v / fast * far) }
}

fn seconds() -> f32 {
    static SECONDS: std::sync::OnceLock<f32> = std::sync::OnceLock::new();
    *SECONDS.get_or_init(|| std::env::var("VICEH_GROUND_AHEAD_S").ok().and_then(|s| s.trim().parse().ok()).filter(|s: &f32| (0.0..=60.0).contains(s)).unwrap_or(5.0))
}

/// What [`further`] did since the last line.
struct Further {
    way: Way,
    /// The parts wanted around the second place. (Of the game's memory, so it is never given back.)
    list: List<u32>,
    told: Option<Instant>,
    looks: u32,
    ahead: u32,
    own: usize,
    more: usize,
    farthest: f32,
    fastest: f32,
}
// SAFETY: the list is this one's alone.
unsafe impl Send for Further {}
static FURTHER: Mutex<Further> = Mutex::new(Further {
    way: Way { mark: None, speed: [0.0; 3] },
    list: List { room: 0, n: 0, at: std::ptr::null_mut() },
    told: None,
    looks: 0,
    ahead: 0,
    own: 0,
    more: 0,
    farthest: 0.0,
    fastest: 0.0,
});

/// Those of `more` that are not in `own`, by their numbers in the store, from small to great: the game merges lists that stand in this order.
fn besides(own: &[u32], more: &[u32]) -> Vec<u32> {
    let own: std::collections::HashSet<u32> = own.iter().map(|p| p & NUMBER).collect();
    let mut new: Vec<u32> = more.iter().copied().filter(|p| !own.contains(&(p & NUMBER))).collect();
    new.sort_unstable_by_key(|p| p & NUMBER);
    new.dedup_by_key(|p| *p & NUMBER);
    new
}

extern "system" fn list_wanted(object: usize) {
    // SAFETY: the function this stands in for, with its argument.
    unsafe { std::mem::transmute::<usize, extern "system" fn(usize)>(LISTS_WANTED.load(Acquire))(object) };
    let world = World(object);
    // SAFETY: the game's object, on the thread that has just made its list and before anybody takes it over.
    if viceh_trial::on(Trial::GroundAhead) && unsafe { world.get::<u16>(ASKER) } == GROUND {
        // SAFETY: as above.
        unsafe { look_further(world, Instant::now()) };
    }
}

/// # Safety
/// The object is the game's, and its list has just been made and belongs to this thread.
unsafe fn look_further(world: World, now: Instant) {
    let base = crate::system::base();
    let mut further_ = FURTHER.lock().unwrap_or_else(PoisonError::into_inner);
    let f = &mut *further_;
    // SAFETY: by contract: places are 96 bytes each.
    let places = unsafe { std::slice::from_raw_parts(world.get::<*const Place>(PLACES), if world.get::<usize>(PLACES) == 0 { 0 } else { usize::from(world.get::<u16>(HOW_MANY)) }) };
    let Some(place) = places.iter().find(|p| p.form == 0 && p.used == 1).copied() else { return };
    let speed = f.way.goes(now, place.middle());
    // SAFETY: by contract; the first kind is what the box waits for.
    let range = unsafe { world.range(0) };
    let by = further(speed, range, seconds());
    let far = by.iter().map(|v| v * v).sum::<f32>().sqrt();
    f.looks += 1;
    // SAFETY: by contract: the list in the making and its spans are the object's, and the game's own functions are called as it calls them.
    unsafe {
        let making = &mut *((world.0 + MAKING) as *mut List<u32>);
        f.own += making.n as usize;
        if far > 0.0 {
            f.ahead += 1;
            f.list.n = 0;
            let around = std::mem::transmute::<usize, extern "system" fn(usize, *const Place, *mut List<u32>)>(base + AROUND);
            around(world.0, &place.moved(by), &mut f.list);
            let new = besides(making.items(), f.list.items());
            f.more += new.len();
            let give_back = base + GIVE_BACK;
            let begins = making.n;
            if !new.is_empty() {
                making.append(&new, std::mem::transmute::<usize, extern "system" fn(usize, usize) -> *mut u32>(base + TAKE), std::mem::transmute::<usize, extern "system" fn(*mut u32)>(give_back));
                // (With one place the game takes the list over as it is. With more it merges what each has, so ours has to be named too.)
                let spans = &mut *((world.0 + SPANS) as *mut List<[u32; 2]>);
                if spans.n >= 2 && making.n > begins {
                    spans.append(&[[begins, making.n]], std::mem::transmute::<usize, extern "system" fn(usize, usize) -> *mut [u32; 2]>(base + TAKE), std::mem::transmute::<usize, extern "system" fn(*mut [u32; 2])>(give_back));
                }
            }
        }
    }
    f.farthest = f.farthest.max(far);
    f.fastest = f.fastest.max(speed.iter().map(|v| v * v).sum::<f32>().sqrt());
    if f.told.get_or_insert(now).elapsed().as_secs() >= 10 {
        let looks = f.looks.max(1) as usize;
        tracing::info!(
            "viceh-world: ground-ahead is on, for {} s: in {} of {} looks it asked from further on, up to {:.0} m besides the range of {range:.0} m, at up to {:.0} m/s; {} parts wanted around {} places, and {} more ahead, in the mean",
            seconds(), f.ahead, f.looks, f.farthest, f.fastest, f.own / looks, places.len(), f.more / (f.ahead.max(1) as usize)
        );
        (f.told, f.looks, f.ahead, f.own, f.more, f.farthest, f.fastest) = (Some(now), 0, 0, 0, 0, 0.0, 0.0);
    }
}

/// Whether it is told how late parts come: with the ring, or with `VICEH_PAUSES` alone, which only gives the lines of ten seconds.
fn tells() -> bool {
    static ALONE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    super::viceh_ring::on() || *ALONE.get_or_init(|| std::env::var_os("VICEH_PAUSES").is_some())
}

/// Whether any of this is needed in this run.
pub(super) fn wanted() -> bool {
    tells() || [Trial::NearFirst, Trial::GroundAhead, Trial::MorePlaces].into_iter().any(viceh_trial::may_be_on)
}

static PARTS: Mutex<Option<Parts>> = Mutex::new(None);
/// Those that touch the box and lack, of the look that goes on: number and number among the files.
static LACKING: Mutex<Vec<(u32, u32)>> = Mutex::new(Vec::new());

extern "system" fn lacks(context: *const usize, part: u32) -> bool {
    // SAFETY: the function this stands in for, with its arguments.
    let answer = unsafe { std::mem::transmute::<usize, extern "system" fn(*const usize, u32) -> bool>(LACKS.load(Acquire))(context, part) };
    // SAFETY: the list it has just put one into: room, number and place.
    let file = unsafe {
        let list = context.add(1).read();
        let n = ((list + 4) as *const u32).read() as usize;
        ((list + 8) as *const *const u32).read().add(n - 1).read()
    };
    LACKING.lock().unwrap_or_else(PoisonError::into_inner).push((part, file));
    answer
}

/// Where the camera was a moment ago, for how fast it goes.
struct Way {
    mark: Option<(Instant, [f32; 3])>,
    speed: [f32; 3],
}
/// So long ago.
const MOMENT: f32 = 0.25;
/// Faster than this it did not go there, it was put there. (Metres a second.)
const JUMPS: f32 = 150.0;
/// So far ahead reaches the box, in seconds, and so many times the game's own it is wide.
const AHEAD: f32 = 3.0;
const WIDER: f32 = 2.0;

impl Way {
    /// The camera is `at`: how fast it goes, in metres a second.
    fn goes(&mut self, now: Instant, at: [f32; 3]) -> [f32; 3] {
        let (then, from) = *self.mark.get_or_insert((now, at));
        let gone = now.duration_since(then).as_secs_f32();
        if gone >= MOMENT {
            let speed = [0, 1, 2].map(|i| (at[i] - from[i]) / gone);
            self.speed = if speed.iter().map(|v| v * v).sum::<f32>() < JUMPS * JUMPS { speed } else { [0.0; 3] };
            self.mark = Some((now, at));
        }
        self.speed
    }
}
static WAY: Mutex<Way> = Mutex::new(Way { mark: None, speed: [0.0; 3] });

/// As the engine wants a box: its least and its greatest corner.
#[repr(C, align(16))]
#[derive(Debug, PartialEq)]
struct Corners([[f32; 4]; 2]);

/// Around the camera, and from there on along its way.
fn ahead(at: [f32; 3], half: f32, speed: [f32; 3]) -> Corners {
    let mut corners = [[0.0; 4], [2.0 * half, 2.0 * half, 2.0 * half, 2.0 * half]];
    for i in 0..3 {
        let to = at[i] + speed[i] * AHEAD;
        corners[0][i] = at[i].min(to) - half * WIDER;
        corners[1][i] = at[i].max(to) + half * WIDER;
    }
    Corners(corners)
}

/// The engine's: goes through the wanted parts that touch a box and calls back for each that is not in memory. And its object's kinds, by bit.
const EACH_THAT_LACKS: usize = 0x525_4E50;
const KINDS: usize = 0x10A;
/// The number under which it asks for its parts; the engine's class and score of a file follow from it.
const ASKER: usize = 0x15C;

extern "system" fn lacks_ahead(list: *mut Vec<u32>, part: u32) -> bool {
    // SAFETY: the list of [`those_that_lack`], which waits for this.
    unsafe { (*list).push(part) };
    true
}

/// The parts that lack in `corners`, by their numbers among the files.
///
/// # Safety
/// The object is the game's, on the thread that has just looked for what is wanted.
unsafe fn those_that_lack(world: World, corners: &Corners) -> Vec<u32> {
    let mut parts: Vec<u32> = Vec::new();
    // (What to call with, whom, and how to copy and drop it, which nobody does.)
    let mut call = [(&raw mut parts) as usize, lacks_ahead as *const () as usize, 0, 0];
    // SAFETY: by contract: the engine's own function, called as the game calls it in the look before this.
    unsafe {
        let each = std::mem::transmute::<usize, extern "system" fn(usize, *const Corners, u32, u32, *mut [usize; 4]) -> bool>(crate::system::base() + EACH_THAT_LACKS);
        each(world.0, corners, u32::from(world.get::<u16>(KINDS)), 1, &mut call);
        parts.iter().map(|&part| world.file(part)).collect()
    }
}

/// Files that go before all others of their class. Many threads ask, for thousands of files; so a bit for some of the number's digits says at once that a
/// file is not among them.
struct Urgent {
    some: [AtomicU64; 64],
    files: RwLock<Vec<u32>>,
}
static URGENT: Urgent = Urgent { some: [const { AtomicU64::new(0) }; 64], files: RwLock::new(Vec::new()) };

impl Urgent {
    fn set(&self, mut files: Vec<u32>) {
        files.sort_unstable();
        let mut some = [0u64; 64];
        files.iter().for_each(|f| some[(f >> 6 & 63) as usize] |= 1 << (f & 63));
        let mut now = self.files.write().unwrap_or_else(PoisonError::into_inner);
        self.some.iter().zip(some).for_each(|(at, bits)| at.store(bits, Relaxed));
        *now = files;
    }

    fn has(&self, file: u32) -> bool {
        let file = file & FILE;
        self.some[(file >> 6 & 63) as usize].load(Relaxed) >> (file & 63) & 1 != 0 && self.files.read().unwrap_or_else(PoisonError::into_inner).binary_search(&file).is_ok()
    }
}

/// The engine's functions that give a file its score, by class of asker, and the greatest score of each class so far.
const SCORES: usize = 0x1_6880;
const CLASSES: usize = 11;
static SCORE: [AtomicUsize; CLASSES] = [const { AtomicUsize::new(0) }; CLASSES];
static GREATEST: [AtomicU32; CLASSES] = [const { AtomicU32::new(0) }; CLASSES];
/// So many scores were the greatest because the part is near, and so many were halved because it is not.
static RAISED: AtomicU64 = AtomicU64::new(0);
static LOWERED: AtomicU64 = AtomicU64::new(0);
/// The askers for the world's parts, one for each of its two halves.
const WORLDS: [u32; 2] = [5, 6];

extern "system" fn score<const CLASS: usize>(who: u32, file: u32) -> f32 {
    let own = match SCORE[CLASS].load(Acquire) {
        0 => 0.0,
        // SAFETY: the function this stands in for, with its arguments.
        f => unsafe { std::mem::transmute::<usize, extern "system" fn(u32, u32) -> f32>(f)(who, file) },
    };
    // (Scores are not below nought: the engine takes the greatest of nought and them. So their bits stand in the same order.)
    if own > 0.0 && own.is_finite() {
        GREATEST[CLASS].fetch_max(own.to_bits(), Relaxed);
    }
    if !viceh_trial::on(Trial::NearFirst) {
        return own;
    }
    if URGENT.has(file) {
        RAISED.fetch_add(1, Relaxed);
        return f32::MAX;
    }
    if own == f32::MAX && WORLDS.contains(&(who & 0xFFFF)) {
        LOWERED.fetch_add(1, Relaxed);
        return f32::MAX / 2.0;
    }
    own
}

/// Puts ours in place of those the game has set, and where it has set none: such a class has no order, and all of it but what is urgent has nought.
///
/// # Safety
/// `streaming` is the engine's, and nobody asks for a score now.
unsafe fn take_scores(streaming: usize) {
    const OURS: [extern "system" fn(u32, u32) -> f32; CLASSES] = [score::<0>, score::<1>, score::<2>, score::<3>, score::<4>, score::<5>, score::<6>, score::<7>, score::<8>, score::<9>, score::<10>];
    for (class, ours) in OURS.iter().enumerate() {
        let at = (streaming + SCORES + 8 * class) as *mut usize;
        // SAFETY: by contract: a place for a function, or nought.
        unsafe {
            let there = at.read_volatile();
            if there != *ours as usize {
                SCORE[class].store(there, Release);
                at.write_volatile(*ours as usize);
                tracing::info!("viceh-world: files of class {class} have their score from {:#x}", if there == 0 { 0 } else { there.wrapping_sub(crate::system::base()) });
            }
        }
    }
}

/// Chooses what to load next, once an update, on one thread. Its object has the mode, how many files are on their way, and for each thread that worked
/// through what is wanted a list of those that may be loaded.
static CHOOSES: AtomicUsize = AtomicUsize::new(0);
const CHOOSE: Function =
    Function { rva: 0x544_27B0, entry: &[0x55, 0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x53, 0x48, 0x81, 0xEC, 0x28, 0x01, 0x00, 0x00], rip_relative: &[] };
const ON_THE_WAY: usize = 0x1_6528;
const LISTS: usize = 0x1_670C;
const LIST: usize = 0x2CA8;
const IN_LIST: usize = 0x14;
/// The engine's record of a file, or nought; and where that has how far the file is: three and it may be loaded, four and it is chosen.
const RECORD: usize = 0x4E4_F4A0;
const FAR: usize = 0x1A;

/// How many files may be on their way at once.
const PLACES_ON_THE_WAY: u32 = 512;
/// Rounds since the last line in which there were more than that, by the trial.
static MORE: AtomicU64 = AtomicU64::new(0);

fn allowed(mode: u32) -> u32 {
    if matches!(mode, 1 | 2) { 2 * PLACES_ON_THE_WAY } else { PLACES_ON_THE_WAY }
}

/// How many of those on their way the choosing is not told of, so that it lets as many again go. Below the engine's own limit none: what it
/// is told must not go below nought, and the next round gives the rest.
fn hide(on_the_way: u32, mode: u32) -> u32 {
    if allowed(mode) == PLACES_ON_THE_WAY && on_the_way >= PLACES_ON_THE_WAY { PLACES_ON_THE_WAY } else { 0 }
}

/// Of the rounds since the last line: how many, those with more files than places, and the sums of both.
static ROUNDS: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

/// When a part that is wanted could be loaded, and when it was chosen.
type Stages = [Option<Instant>; 2];
static STAGES: Mutex<Option<HashMap<u32, Stages>>> = Mutex::new(None);

extern "system" fn choose(streaming: usize) {
    if viceh_trial::may_be_on(Trial::NearFirst) {
        // SAFETY: the engine's object, between two rounds of scores.
        unsafe { take_scores(streaming) };
    }
    // SAFETY: the count is the engine's, and only the choosing reads it, on this thread, until it is put back below.
    let on_the_way = unsafe { &*((streaming + ON_THE_WAY) as *const AtomicU32) };
    // SAFETY: as above.
    let mode = unsafe { (streaming as *const u32).read_volatile() };
    let hidden = if viceh_trial::on(Trial::MorePlaces) { hide(on_the_way.load(Relaxed), mode) } else { 0 };
    on_the_way.fetch_sub(hidden, Relaxed);
    // SAFETY: the engine's object, as the function this stands in for reads it.
    let (waiting, places) = unsafe {
        let word = |at: usize| (at as *const u32).read_volatile();
        let lists = ((streaming + LISTS + 4) as *const usize).read();
        let waiting: u32 = (0..word(streaming + LISTS) as usize).map(|i| word(lists + i * LIST + IN_LIST)).sum();
        (waiting, allowed(mode).saturating_sub(word(streaming + ON_THE_WAY)))
    };
    for (sum, n) in ROUNDS.iter().zip([1, u32::from(waiting > places), waiting, places]) {
        sum.fetch_add(u64::from(n), Relaxed);
    }
    // SAFETY: the function this stands in for, with its argument.
    unsafe { std::mem::transmute::<usize, extern "system" fn(usize)>(CHOOSES.load(Acquire))(streaming) };
    on_the_way.fetch_add(hidden, Relaxed);
    if hidden != 0 {
        MORE.fetch_add(1, Relaxed);
    }
    if tells()
        && let Some(stages) = STAGES.lock().unwrap_or_else(PoisonError::into_inner).as_mut()
    {
        let now = Instant::now();
        for (&file, stage) in stages.iter_mut().filter(|(_, s)| s[1].is_none()) {
            // SAFETY: the engine's own look for a record, on the thread that has just written into some.
            let far = unsafe {
                let record = std::mem::transmute::<usize, extern "system" fn(usize, u32) -> usize>(crate::system::base() + RECORD)(streaming, file);
                if record == 0 { 0 } else { ((record + FAR) as *const u16).read() >> 5 & 15 }
            };
            for (at, needs) in stage.iter_mut().zip([3, 4]) {
                if far >= needs {
                    at.get_or_insert(now);
                }
            }
        }
    }
}

/// The trial, after each look of the game's.
///
/// # Safety
/// See [`those_that_lack`].
unsafe fn first(world: World, at: [f32; 3], now: Instant) {
    let speed = WAY.lock().unwrap_or_else(PoisonError::into_inner).goes(now, at);
    // SAFETY: by contract.
    let files = unsafe { those_that_lack(world, &ahead(at, world.get(HALF), speed)) };
    let n = files.len();
    URGENT.set(files);
    static TOLD: Mutex<Option<Instant>> = Mutex::new(None);
    let mut told = TOLD.lock().unwrap_or_else(PoisonError::into_inner);
    if told.get_or_insert(now).elapsed().as_secs() >= 10 {
        *told = Some(now);
        let greatest: Vec<f32> = GREATEST.iter().map(|g| f32::from_bits(g.load(Relaxed))).collect();
        tracing::info!("viceh-world: near-first is on: {n} parts are urgent now, {} scores kept or made the greatest and {} halved in ten seconds, the game's greatest by class {greatest:?}", RAISED.swap(0, Relaxed), LOWERED.swap(0, Relaxed));
    }
}

extern "system" fn near(object: usize, at: *const [f32; 3]) {
    let world = World(object);
    if !tells() {
        // SAFETY: the function this stands in for, with its arguments.
        unsafe { std::mem::transmute::<usize, extern "system" fn(usize, *const [f32; 3])>(NEAR.load(Acquire))(object, at) };
    } else {
        look(world, at);
    }
    if viceh_trial::on(Trial::NearFirst) {
        // SAFETY: the game's object and place, on its thread; it has just asked for what it wants.
        unsafe { first(world, at.read_unaligned(), Instant::now()) };
    } else if viceh_trial::may_be_on(Trial::NearFirst) {
        URGENT.set(Vec::new());
    }
}

/// The game's look, with what there is to tell of it.
fn look(world: World, at: *const [f32; 3]) {
    let object = world.0;
    // SAFETY: the game's object, on the thread that looks at it.
    let held = || unsafe { world.get::<usize>(HELD) };
    let before = held();
    LACKING.lock().unwrap_or_else(PoisonError::into_inner).clear();
    // SAFETY: the function this stands in for, with its arguments.
    unsafe { std::mem::transmute::<usize, extern "system" fn(usize, *const [f32; 3])>(NEAR.load(Acquire))(object, at) };
    let lacking = std::mem::take(&mut *LACKING.lock().unwrap_or_else(PoisonError::into_inner));
    // SAFETY: as above.
    let (at, half, wanted) = unsafe { (at.read_unaligned(), world.get::<f32>(HALF), world.wanted()) };
    let now = Instant::now();
    let mut parts = PARTS.lock().unwrap_or_else(PoisonError::into_inner);
    let parts = parts.get_or_insert_default();
    if parts.of != object {
        *parts = Parts { of: object, ..Default::default() };
        // SAFETY: as above.
        let asker = unsafe { world.get::<u16>(ASKER) };
        tracing::info!("viceh-world: the world's parts are asked for by asker {asker}");
    }
    // SAFETY: as above.
    let came = parts.look(now, &wanted, |n| unsafe { world.there(n) });
    if before != held()
        && let Some(update) = super::viceh_tick::told()
    {
        let is = if before == 0 { "is not all there: the game pauses" } else { "is there: the game goes on" };
        tracing::info!("viceh-world: what lies within {half} m of {at:.1?} {is} in update {update}; {} parts wanted, {} lack here; {}", wanted.len(), lacking.len(), super::viceh_ring::line());
    }
    match (held() != 0, parts.stands) {
        (true, None) => parts.stands = Some(now),
        (false, Some(since)) => {
            let ms = now.duration_since(since).as_secs_f32() * 1000.0;
            parts.stood = (parts.stood.0 + 1, parts.stood.1 + ms, parts.stood.2.max(ms));
            parts.stands = None;
        }
        _ => {}
    }
    if held() != 0 {
        for (number, file) in lacking {
            let Some(part) = parts.parts.get_mut(&number).filter(|p| p.late.is_none()) else { continue };
            // SAFETY: as above.
            let (state, range) = unsafe { (world.state(number), world.range(world.state(number))) };
            let waits = now.duration_since(part.since).as_secs_f32() * 1000.0;
            part.late = Some((file, state, waits));
            if super::viceh_tick::told().is_some() {
                let since = if part.before { "since before the first look".to_string() } else { format!("for {waits:.0} ms") };
                tracing::info!("viceh-world: the game waits for part {number:#x}, file {file:#x}, state {state:#06x}{}, wanted {since}, from {range:.0} m on", if state & DEMANDED == DEMANDED { " (demanded)" } else { "" });
            }
        }
    }
    let mut stages = STAGES.lock().unwrap_or_else(PoisonError::into_inner);
    let stages = stages.get_or_insert_default();
    for (number, part) in came {
        // SAFETY: as above.
        let stage = stages.get(&unsafe { world.file(number) }).copied().unwrap_or_default();
        let after = stage.map(|at| at.map_or("?".to_string(), |at| format!("{:.0}", at.duration_since(part.since).as_secs_f32() * 1000.0)));
        if let [Some(may), Some(chosen)] = stage {
            parts.parted.push([may.duration_since(part.since), chosen.duration_since(may), now.duration_since(chosen)].map(|d| d.as_secs_f32() * 1000.0));
        }
        let (Some((file, _, waited)), Some(there)) = (part.late, part.there) else { continue };
        parts.latest = parts.latest.max(there - waited);
        if super::viceh_tick::told().is_some() {
            tracing::info!("viceh-world: part {number:#x}, file {file:#x}, could be loaded after {} ms, was chosen after {}, is there after {there:.0}: {:.0} ms too late", after[0], after[1], there - waited);
        }
    }
    // SAFETY: as above.
    let open: HashMap<u32, Stages> = parts.parts.iter().filter(|(_, p)| !p.before && p.there.is_none()).map(|(&n, _)| unsafe { world.file(n) }).map(|f| (f, stages.get(&f).copied().unwrap_or_default())).collect();
    let waits = open.len();
    *stages = open;
    if parts.told.get_or_insert(now).elapsed().as_secs() >= 10 {
        parts.told = Some(now);
        let left = std::mem::take(&mut parts.left);
        let (n, [half, most, longest]) = parts.times();
        tracing::info!("viceh-world: {n} parts came in ten seconds, half within {half:.0} ms, nine of ten within {most:.0}, the slowest {longest:.0}; {waits} of {} wanted are still to come, {left} were given up", wanted.len());
        let (times, all, longest) = std::mem::take(&mut parts.stood);
        tracing::info!("viceh-world: the game stood {times} times in ten seconds, {all:.0} ms in all, {longest:.0} at the longest; the latest part came {:.0} ms too late", std::mem::take(&mut parts.latest));
        let mut parted = std::mem::take(&mut parts.parted);
        let [needs, choice, load] = [0, 1, 2].map(|i| {
            parted.sort_by(|a, b| a[i].total_cmp(&b[i]));
            [5, 9].map(|tenths| parted.get(parted.len() * tenths / 10).map_or(0.0, |p| p[i]))
        });
        let [rounds, full, files, places] = ROUNDS.each_ref().map(|n| n.swap(0, Relaxed));
        tracing::info!("viceh-world: of {} parts half and nine of ten waited {needs:.0?} ms for what they need, {choice:.0?} to be chosen, {load:.0?} to be loaded; {full} of {rounds} rounds had more files than places, in the mean {} for {}", parted.len(), files / rounds.max(1), places / rounds.max(1));
        if viceh_trial::may_be_on(Trial::MorePlaces) {
            tracing::info!("viceh-world: more-places: in {} of {rounds} rounds {PLACES_ON_THE_WAY} files or more were on their way and as many again were allowed", MORE.swap(0, Relaxed));
        }
    }
}

/// # Safety
/// See [`super::install`]. Only if it is [`wanted`].
pub(super) unsafe fn install(base: usize) -> Result<(), String> {
    // SAFETY: by contract; the bytes are compared.
    unsafe {
        super::before(base, &ONE_LACKS, lacks as *const () as usize, &LACKS, "a part of the world that lacks")?;
        super::before(base, &CHOOSE, choose as *const () as usize, &CHOOSES, "what to load next")?;
        super::before(base, &LIST_WANTED, list_wanted as *const () as usize, &LISTS_WANTED, "which parts of the world are wanted")?;
        super::before(base, &NEAR_IS_THERE, near as *const () as usize, &NEAR, "whether the world is there")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_part_is_timed_from_when_it_is_wanted_until_it_is_there() {
        let mut parts = Parts::default();
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        assert!(parts.look(at(0), &[1], |_| false).is_empty());
        parts.look(at(100), &[1, 2, 3, 4], |n| n == 4);
        parts.parts.get_mut(&2).unwrap().late = Some((9, 0, 0.0));
        assert!(parts.look(at(300), &[1, 2, 4], |n| n == 4).is_empty());
        assert_eq!(parts.left, 1, "the third was wanted no more before it came");
        let came = parts.look(at(400), &[1, 2, 4], |_| true);
        assert_eq!(came.len(), 1);
        assert_eq!((came[0].0, came[0].1.there), (2, Some(300.0)));
        let (n, times) = parts.times();
        assert_eq!((n, times), (1, [300.0; 3]), "what was there already, or wanted before the first look, has no time");
        assert_eq!(parts.times(), (0, [0.0; 3]));
    }

    #[test]
    fn an_urgent_file_goes_before_all_others_of_its_class() {
        extern "system" fn as_the_game(who: u32, file: u32) -> f32 {
            if who == 2 { (file & 0xFF) as f32 } else { f32::MAX }
        }
        let mut streaming = vec![0usize; (SCORES + 8 * CLASSES) / 8];
        streaming[SCORES / 8 + 1] = as_the_game as *const () as usize;
        let at = streaming.as_mut_ptr() as usize;
        // SAFETY: an object of this test's; twice, as every update does.
        unsafe {
            take_scores(at);
            take_scores(at);
        }
        // SAFETY: what has just been put there.
        let [ours, none] = [1, 2].map(|class| unsafe { std::mem::transmute::<usize, extern "system" fn(u32, u32) -> f32>(streaming[SCORES / 8 + class]) });
        URGENT.set(vec![0x1005, 7]);
        let of = |who| [0x1005, 0x5, 0x2005, 0xF000_0007].map(|f| ours(who, f));
        assert_eq!((of(6), of(2)), ([f32::MAX; 4], [5.0, 5.0, 5.0, 7.0]), "the trial is off");
        viceh_trial::hold(Trial::NearFirst, true);
        let half = f32::MAX / 2.0;
        assert_eq!(of(6), [f32::MAX, half, half, f32::MAX]);
        assert_eq!(of(5), of(6));
        assert_eq!(of(1), [f32::MAX; 4], "not a part of the world");
        assert_eq!(of(2), [f32::MAX, 5.0, 5.0, f32::MAX]);
        assert!(half > 255.0);
        assert_eq!([0x1005, 0x1006].map(|f| none(0, f)), [f32::MAX, 0.0], "a class the game gives no order");
        URGENT.set(Vec::new());
        assert_eq!(ours(6, 0x1005), half);
        viceh_trial::hold(Trial::NearFirst, false);
    }

    #[test]
    fn twice_as_many_may_be_on_their_way_and_the_count_never_goes_below_nought() {
        let places = |n: u32, mode| allowed(mode).saturating_sub(n - hide(n, mode));
        assert_eq!([0, 100, 511].map(|n| places(n, 0)), [512, 412, 1]);
        assert_eq!([512, 700, 1023, 1024, 1500].map(|n| places(n, 0)), [512, 324, 1, 0, 0]);
        // Where the engine allows as many by itself it stays with that.
        assert_eq!([0, 512, 1024].map(|n| places(n, 1)), [1024, 512, 0]);
    }

    #[test]
    fn the_second_place_lies_as_far_ahead_as_the_way_is_longer_than_the_range() {
        assert_eq!(further([30.0, 0.0, 0.0], 150.0, 5.0), [0.0; 3], "the range is enough");
        assert_eq!(further([0.0; 3], 150.0, 5.0), [0.0; 3]);
        assert_eq!(further([0.0, -50.0, 0.0], 150.0, 5.0), [0.0, -100.0, 0.0]);
        assert_eq!(further([90.0, 0.0, 0.0], 150.0, 5.0), [150.0, 0.0, 0.0], "twice the range at most");
        assert_eq!(further([90.0, 0.0, 0.0], 0.0, 5.0), [0.0; 3]);
        let place = Place { corners: [[-1.0, -1.0, -1.0, 7.0], [3.0, 1.0, 1.0, 8.0]], others: [5.0; 12], form: 0, _kind: 0, _kinds: 7, _by_range: 1, _a: 0, used: 1, _b: [0; 3] };
        let moved = place.moved([10.0, 0.0, 0.0]);
        assert_eq!((place.middle(), moved.middle()), ([1.0, 0.0, 0.0], [11.0, 0.0, 0.0]));
        assert_eq!((moved.corners[0][3], moved.others), (7.0, [5.0; 12]));
    }

    #[test]
    fn what_lies_ahead_is_put_behind_what_the_game_wants_and_no_part_twice() {
        extern "system" fn take(align: usize, size: usize) -> *mut u32 {
            assert_eq!(align, 4);
            vec![0u32; size / 4].leak().as_mut_ptr()
        }
        extern "system" fn give_back(_: *mut u32) {}
        // (A part's number has the store's in its upper bits.)
        assert_eq!(besides(&[0x740_0005, 0x740_0001], &[0x740_0009, 0x740_0001, 0x740_0002, 0x740_0009]), [0x740_0002, 0x740_0009]);
        let mut own = [5u32, 1];
        let mut list = List { room: 2, n: 2, at: own.as_mut_ptr() };
        // SAFETY: lists of this test's.
        unsafe {
            list.append(&[2, 9], take, give_back);
            assert_eq!((list.items(), list.room), (&[5, 1, 2, 9][..], 6));
            let at = list.at;
            list.append(&[11], take, give_back);
            assert_eq!((list.items(), list.at), (&[5, 1, 2, 9, 11][..], at), "there was room");
            let mut empty = List { room: 0, n: 0, at: std::ptr::null_mut() };
            empty.append(&[3], take, give_back);
            assert_eq!(empty.items(), [3]);
        }
    }

    #[test]
    fn the_box_reaches_ahead_and_not_after_a_jump() {
        let mut way = Way { mark: None, speed: [0.0; 3] };
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        assert_eq!(way.goes(at(0), [0.0; 3]), [0.0; 3]);
        assert_eq!(way.goes(at(100), [5.0, 0.0, 0.0]), [0.0; 3], "too soon to tell");
        let speed = way.goes(at(500), [25.0, -10.0, 0.0]);
        assert_eq!(speed, [50.0, -20.0, 0.0]);
        assert_eq!(ahead([100.0, 100.0, 10.0], 5.0, speed), Corners([[90.0, 30.0, 0.0, 0.0], [260.0, 110.0, 20.0, 10.0]]));
        assert_eq!(way.goes(at(1000), [900.0, 0.0, 0.0]), [0.0; 3], "it was put there");
        assert_eq!(align_of::<Corners>(), 16);
    }

    #[test]
    fn the_games_object_is_read_where_its_fields_are() {
        extern "system" fn there(_: usize, part: u32) -> usize {
            usize::from(part == 2)
        }
        let mut table = [0usize; 14];
        table[IN_MEMORY / 8] = there as *const () as usize;
        let store = [table.as_ptr() as usize];
        let (states, wanted) = ([0u16, 5 << 9 | DEMANDED, 0], [1u32, 2]);
        let mut object = [0u32; 0x60];
        let mut long = |at: usize, value: usize| (object[at / 4], object[at / 4 + 1]) = (value as u32, (value >> 32) as u32);
        long(STORE, store.as_ptr() as usize);
        long(STATES, states.as_ptr() as usize);
        long(WANTED + 4, wanted.as_ptr() as usize);
        object[WANTED / 4] = 2;
        object[RANGES / 4 + 5] = 100f32.to_bits();
        object[FACTORS / 4 + 5] = 1.5f32.to_bits();
        let world = World(object.as_ptr() as usize);
        // SAFETY: an object of this test's, made as the game's is.
        unsafe {
            assert_eq!(world.wanted(), [1, 2]);
            assert_eq!((world.there(1), world.there(2)), (false, true));
            assert_eq!((world.state(1) & DEMANDED, world.range(world.state(1))), (DEMANDED, 150.0));
        }
    }
}
