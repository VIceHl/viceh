//! viceh-trial: whether a change is worth it, found out within one run.
//!
//! Two runs differ by more than most changes bring. So `VICEH_TRIAL=<names, with commas>` switches the changes named there on and off while the world
//! is shown, every [`TURN`], each by a pattern of its own: in a whole round every change is on for half the time, and with every other one as often as
//! without it. The log says every round how long a frame took with each and without. Without the variable those that proved themselves are on ([`USUAL`]).
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::Duration;

/// What can be tried, by its bit and name.
#[derive(Clone, Copy)]
pub(crate) enum Trial {
    /// The recorder has the processor fetch what a table names ahead of the draw's need.
    Prefetch,
    /// Threads that read have a rank by how late a read is.
    ReadRank,
    /// Threads that record stand beside the engine's workers, not behind them.
    RecordBeside,
    /// They stand before them.
    RecordBefore,
    /// The lighting is recorded in two parts.
    DivideLight,
    /// The far things of the g-buffer are recorded in two parts.
    DivideFar,
    /// The thread that makes a frame's jobs stands before the workers.
    RenderBefore,
    /// What a stream of a file unpacks to is kept for the next who wants it.
    KeepStreams,
    /// The renderer's own threads that others wait for stand before the workers.
    OwnRanks,
    /// Those that bring textures to the card stand before all others while a recording thread waits for one.
    HurryTextures,
    /// What a stream unpacks to is kept from the first time on, not from the second.
    StreamsFirst,
    /// What a stream unpacked to is read from the faster disk instead of unpacked (`VICEH_FAST_STREAMS_GB`).
    StreamsOnDisk,
    /// A worker that looks on rests its half of the core with `MWAITX` between two looks ([`super::viceh_rest`]).
    LookRest,
    /// It rests until the first queue of its pool is written, or a time is over.
    LookWatch,
    /// The game's next update waits for the recording of the frame before ([`super::viceh_tick`]).
    TickLate,
    /// A view is made once and copied to the second heap, and one of nothing is always a copy.
    CopyViews,
    /// The thread that puts memory behind the card's addresses stands before all others: whoever submits lists waits for it.
    MappingFirst,
    /// No more than a few of the threads that read unpack at a time, as long as their reads are in time ([`crate::system`]).
    FewUnpack,
    /// Windows does not lift a thread that reads when it wakes.
    ReadNoBoost,
    /// The threads that help with many reads stand below the engine's always, and are not lifted when they wake.
    HelpersBelow,
    /// Windows does not lift the engine's threads when they wake, as the engine asks. (For whole runs only: it is set when a thread begins.)
    NoBoost,
    /// Two of the workers that look on do so much longer, so that somebody is awake when a queue fills ([`super::jobs`]).
    LongWatch,
    /// The worker each pool wakes first stands before all others ([`super::jobs`]).
    LeadWorker,
    /// A worker that was woken and finds nothing sleeps again at once, without looking on ([`super::jobs`]).
    EmptyWake,
    /// All but one of the threads that decode sound stand just above the workers, not at the mixer's priority. (For whole runs only.)
    SoundBehind,
    /// The engine's pool with a single worker, which mixes the sound, stands just above the other workers, not before all threads ([`super::jobs`]).
    MixBehind,
    /// A table's words are written in one go: the entries a program wants otherwise are met on the way, not looked for at every entry.
    QuickWords,
    /// That memory stands behind an address is looked up once a list for each 64 KiB.
    QuickReach,
    /// A table bound anew with what was in it keeps the words written for it.
    SameWords,
    /// Draws of a list that bring a view of the same bytes share one descriptor.
    SameViews,
    /// The thread that brings the world in stands beside the workers, not below them ([`super::viceh_ranks`]).
    StreamsBeside,
    /// It stands before them.
    StreamsBefore,
    /// The parts of the world the camera is about to reach stand before the world's other parts when the engine chooses what to load ([`super::viceh_world`]).
    NearFirst,
    /// The game asks for the parts of the world the sooner the faster it goes, those that lie ahead ([`super::viceh_world`]).
    GroundAhead,
    /// Twice as many files may be on their way at once, 1,024, as in two modes of the engine's own ([`super::viceh_world`]).
    MorePlaces,
    /// A thread that reads has a processor before the engine's workers while it reads, and stands beside them while it unpacks ([`crate::system`]).
    ReadFirst,
    /// A read from the faster disk that does not end is left alone, and the game's own file read ([`crate::system`]).
    LeaveSlow,
    /// The kinds the game is known to fade are wanted before anything was drawn ([`crate::render::ahead`]).
    FadesFirst,
    /// Each shard of the constant cache counts its requests under its own lock, not in one counter shared by all recording threads.
    ShardCounts,
    /// A heap's idle count is taken once per return of heaps, and a heap retires only at its last empty entry, checked by a count, not a search.
    RetireOnce,
    /// The retained pages of the streaming pool are kept in words of 64: each word changes at once, and a queued range is released run by run.
    KeptWords,
    /// Whether the memory of a range within one step stands behind it is read from the step's part once, not granule by granule.
    BackedInPart,
}
const NAMES: [&str; 42] = ["prefetch", "read-rank", "record-beside", "record-before", "divide-light", "divide-far", "render-before", "keep-streams", "own-ranks", "hurry-textures", "streams-first", "streams-on-disk", "look-rest", "look-watch", "tick-late", "copy-views", "mapping-first", "few-unpack", "read-no-boost", "helpers-below", "no-boost", "long-watch", "lead-worker", "empty-wake", "sound-behind", "mix-behind", "quick-words", "quick-reach", "same-words", "same-views", "streams-beside", "streams-before", "near-first", "ground-ahead", "more-places", "read-first", "leave-slow", "fades-first", "shard-counts", "retire-once", "kept-words", "backed-in-part"];
/// What is on without being tried: those that brought something, or nothing worse.
/// (Recording threads before the workers seemed to halve the frames over 33 ms within a drive. Whole drives with one setting each did not confirm it, and
/// were 0.7 frames a second slower than with them beside the workers.)
/// (`long-watch` was on for some hours and seemed faster: 53.7 against 47.5 frames a second. But 7 of 14 drives with it had the game stand for over a second, 2 of 16 without,
/// a quarter fewer files were read, so there was less to draw, and uneven frames were three times as many. Workers that look on take the processor from the threads
/// that bring the world in, which stand below them.)
/// (`streams-before`: the one thread that brings the world in had what the workers left, two steps below them. Three drives each, by turns: 478,000 to 485,000
/// reads against 365,000 to 423,000, no pause of the game against 0 to 4, 2 to 4 uneven frames a minute against 9 to 14, a batch of reads there after 18 ms
/// against 44. The frame rate was 46.2 against 49.7, with more of the world to draw.)
/// (`leave-slow`: three drives each, by turns: 0.9 ms a read against 1.6 to 2.2, the longest wait 224 to 243 ms against 386 to 946, 5 to 9 uneven frames a
/// minute against 6 to 16, the rate the same.)
/// (The last five come from vodka-continued: less work for the same result, checked by tests.)
const USUAL: u64 = 0b1_1000_0010_1111_0111 | 1 << Trial::StreamsBefore as u32 | 1 << Trial::LeaveSlow as u32
    | 1 << Trial::FadesFirst as u32 | 1 << Trial::ShardCounts as u32 | 1 << Trial::RetireOnce as u32 | 1 << Trial::KeptWords as u32 | 1 << Trial::BackedInPart as u32;

/// (Short, so that the place in a flight is the same for both.)
const TURN: Duration = Duration::from_millis(300);
/// The world is still loading so long.
const WARM: Duration = Duration::from_secs(20);
/// So much at the beginning of a turn counts for nobody: frames begun before it.
const SETTLES: Duration = Duration::from_millis(60);
/// So many rounds from one line in the log to the next.
const ROUNDS: usize = 4;

static ON: AtomicU64 = AtomicU64::new(USUAL);

/// [`USUAL`], but with those on that `on` names and those off that `off` names.
fn held(on: &str, off: &str) -> u64 {
    let bits = |names: &str| names.split(',').filter_map(|name| NAMES.iter().position(|n| *n == name.trim())).fold(0u64, |bits, n| bits | 1 << n);
    (USUAL | bits(on)) & !bits(off)
}

/// What is on where nothing is tried: `VICEH_ON=<names>` and `VICEH_OFF=<names>` hold changes for a whole run.
fn usual() -> u64 {
    static HELD: OnceLock<u64> = OnceLock::new();
    *HELD.get_or_init(|| {
        let names = |v: &str| std::env::var(v).unwrap_or_default();
        held(&names("VICEH_ON"), &names("VICEH_OFF"))
    })
}

/// Whether it can be on in this run.
pub(crate) fn may_be_on(what: Trial) -> bool {
    let name = NAMES[what as usize];
    usual() & 1 << what as u32 != 0 || std::env::var("VICEH_TRIAL").is_ok_and(|names| names.split(',').any(|n| n.trim() == name))
}

/// Before the first frame.
pub(crate) fn begin() {
    ON.store(usual(), Relaxed);
    if usual() != USUAL {
        tracing::info!("viceh-trial: held for the whole run: {:?}", (0..NAMES.len()).filter(|n| usual() >> n & 1 != 0).map(|n| NAMES[n]).collect::<Vec<_>>());
    }
}

#[inline]
pub(crate) fn on(what: Trial) -> bool {
    ON.load(Relaxed) & 1 << what as u32 != 0
}

/// For a test: `what` is on or off from now on.
#[cfg(test)]
pub(crate) fn hold(what: Trial, on: bool) {
    let bit = 1u64 << what as u32;
    if on { ON.fetch_or(bit, Relaxed) } else { ON.fetch_and(!bit, Relaxed) };
}

/// One change: the turns' mean frame times of this round, without it and with it, what it brought in each round before (both in milliseconds), and every
/// frame.
#[derive(Default)]
struct Change {
    round: [Vec<f64>; 2],
    brought: Vec<f64>,
    frames: [Vec<f64>; 2],
}

fn mean(v: &[f64]) -> f64 {
    v.iter().sum::<f64>() / v.len().max(1) as f64
}

struct Trials {
    /// Those that are tried.
    tried: Vec<usize>,
    turn: u32,
    gone: Duration,
    now: Vec<f64>,
    changes: Vec<Change>,
    warm: Duration,
}

impl Trials {
    fn new(names: &str) -> Trials {
        let tried: Vec<usize> = names.split(',').filter_map(|name| NAMES.iter().position(|n| *n == name.trim())).collect();
        Trials { changes: tried.iter().map(|_| Default::default()).collect(), warm: Duration::ZERO, tried, turn: 0, gone: Duration::ZERO, now: Vec::new() }
    }

    /// Whether the `n`th of those tried is on in this turn. (The patterns are the bits of the turn's number, and every other round the other way round, so
    /// that what only grows or falls with time falls on both alike.)
    fn is_on(&self, n: usize) -> bool {
        let round = self.turn >> self.tried.len();
        (self.turn >> n & 1) ^ (round & 1) != 0
    }

    fn bits(&self) -> u64 {
        self.tried.iter().enumerate().fold(usual(), |bits, (n, &what)| if self.is_on(n) { bits | 1 << what } else { bits & !(1 << what) })
    }

    /// One more frame. What there is to say, if two rounds are over.
    fn frame(&mut self, took: Duration) -> Vec<String> {
        if self.warm < WARM {
            self.warm += took;
            return Vec::new();
        }
        self.gone += took;
        if self.gone >= SETTLES {
            self.now.push(took.as_secs_f64() * 1000.0);
        }
        if self.gone < TURN {
            return Vec::new();
        }
        let took = mean(&self.now);
        for n in 0..self.tried.len() {
            let way = usize::from(self.is_on(n));
            self.changes[n].round[way].push(took);
            self.changes[n].frames[way].extend(&self.now);
        }
        self.now.clear();
        self.gone = Duration::ZERO;
        self.turn += 1;
        if self.turn % (2 << self.tried.len()) != 0 {
            return Vec::new();
        }
        for c in &mut self.changes {
            c.brought.push(mean(&c.round[1]) - mean(&c.round[0]));
            c.round = Default::default();
        }
        if self.changes[0].brought.len() % ROUNDS != 0 {
            return Vec::new();
        }
        self.told()
    }

    fn told(&self) -> Vec<String> {
        let late = |v: &[f64]| {
            let mut v = v.to_vec();
            v.sort_by(f64::total_cmp);
            v.get(v.len() * 99 / 100).copied().unwrap_or(0.0)
        };
        let over = |v: &[f64]| v.iter().filter(|&&ms| ms > 33.3).count();
        let of = |(&what, c): (&usize, &Change)| {
            let n = c.brought.len();
            let mut brought = c.brought.clone();
            brought.sort_by(f64::total_cmp);
            let middle = brought[n / 2];
            // (One hitch must not count for more than a hundred good frames: the outermost tenth on either side counts as its innermost.)
            let cut = n / 10;
            let (least, most) = (brought[cut], brought[n - 1 - cut]);
            brought.iter_mut().for_each(|b| *b = b.clamp(least, most));
            let all = mean(&brought);
            // (How far that may be off, from how the rounds differ.)
            let off = (brought.iter().map(|x| (x - all).powi(2)).sum::<f64>() / (n.max(2) - 1) as f64 / n as f64).sqrt() / (1.0 - 2.0 * cut as f64 / n as f64);
            let [without, with] = &c.frames;
            format!(
                "trial: {} {all:+.2} ms a frame, give or take {off:.2}, {middle:+.2} in the middle, of {:.2} without it; 99th {:.1} with it and {:.1} without; {} and {} frames over 33 ms; {n} rounds",
                NAMES[what],
                mean(without),
                late(with),
                late(without),
                over(with),
                over(without)
            )
        };
        self.tried.iter().zip(&self.changes).map(of).collect()
    }
}

/// The window shows another picture of the world, so long after the last one.
pub(crate) fn frame(took: Duration) {
    static TRIALS: OnceLock<Option<Mutex<Trials>>> = OnceLock::new();
    let trials = TRIALS.get_or_init(|| std::env::var("VICEH_TRIAL").ok().map(|names| Trials::new(&names)).filter(|t| !t.tried.is_empty()).map(Mutex::new));
    if let Some(trials) = trials {
        let mut trials = trials.lock().unwrap_or_else(PoisonError::into_inner);
        let said = trials.frame(took);
        ON.store(trials.bits(), Relaxed);
        drop(trials);
        said.iter().for_each(|line| tracing::info!("{line}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_is_told_from_another_and_from_a_drift() {
        let mut t = Trials::new("read-rank, prefetch,nothing");
        assert_eq!(t.tried, [1, 0]);
        let mut said = Vec::new();
        let mut all = 0.0;
        while t.turn < 32 {
            // The first brings 2 ms, the second costs 1, and all frames grow longer.
            let ms = 20.0 - 2.0 * f64::from(t.is_on(0)) + f64::from(t.is_on(1)) + all / 1e5;
            all += ms;
            said = t.frame(Duration::from_secs_f64(ms / 1000.0));
        }
        assert_eq!(said.len(), 2);
        assert!(said[0].starts_with("trial: read-rank -2.0") && said[1].starts_with("trial: prefetch +1.0"), "{said:?}");
    }

    #[test]
    fn bits_name_what_is_off() {
        let mut t = Trials::new("prefetch");
        assert_eq!(t.bits(), USUAL & !1);
        t.turn = 1;
        assert_eq!(t.bits(), USUAL);
        // (The other way round in the next round.)
        t.turn = 2;
        assert_eq!(t.bits(), USUAL);
        assert_eq!(held("", "nothing"), USUAL);
        assert!(USUAL & 1 << Trial::LongWatch as u32 == 0 && USUAL & 1 << Trial::EmptyWake as u32 == 0, "a worker cannot both look on for longer and not at all");
        assert_eq!(held("own-ranks", "prefetch, copy-views"), (USUAL | 1 << 8) & !1 & !(1 << 15));
    }
}
