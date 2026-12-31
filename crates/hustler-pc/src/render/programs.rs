//! The pipelines of the engine's pipeline objects ([`super::pipelines`] has them by description).
//!
//! The engine draws with an object of its device's; what it described when it created the object was written down then
//! ([`super::device::described`]). An object's address is used again when it is gone, so the description decides: another one at the same address
//! is another pipeline.
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant};

use super::ahead::{Drawn, Wanted};
use super::created;
use super::desc::Pipeline;
use super::fast::Map;
use super::pipelines::{Made, Pipelines};
use super::slow::{self, On};

/// After so many turns what was drawn with in them is written down ([`Drawn::lately`]).
const LATELY: u32 = 120;

/// What the engine's object stands for.
pub(crate) struct Program {
    of: Pipeline,
    /// The engine's words for it.
    words: Arc<[u8]>,
    /// As drawn as a rule, and the form that leaves out pixels of each four ([`super::engine::quad_pixels`]).
    whole: Arc<Made>,
    quad: OnceLock<Arc<Made>>,
    pub(crate) samples: u32,
    pub(crate) sample_mask: u32,
}

/// The words the engine described an object with.
pub(crate) type Describe = Box<dyn Fn(usize) -> Option<Arc<[u8]>> + Send + Sync>;

type Known = (Arc<[u8]>, Option<Arc<Program>>);

pub(crate) struct Programs {
    pub(crate) pipelines: Pipelines,
    describe: Describe,
    /// Whether an object is still described with these words, asked without counting them.
    described_so: Option<fn(usize, &Arc<[u8]>) -> bool>,
    by_object: RwLock<Map<usize, Known>>,
    /// Draws wait this long for a pipeline that is not made yet; then they are left out.
    wait: Duration,
    /// The list of what is drawn with, for the next start.
    drawn: Option<Drawn>,
    pub(crate) counts: Counts,
    failed: Mutex<Whys>,
}

#[derive(Default)]
pub(crate) struct Counts {
    objects: AtomicU64,
    /// Objects nobody described, or whose description says something new.
    unknown: AtomicU64,
    /// Draws and dispatches left out because their pipeline was not there yet, and because there never will be one.
    pub(crate) late: AtomicU64,
    pub(crate) without: AtomicU64,
    waited_us: AtomicU64,
}

/// `LARP_PC_RENDER_CLAIM=0`: only the threads for it make pipelines.
fn claims() -> bool {
    static OFF: OnceLock<bool> = OnceLock::new();
    !*OFF.get_or_init(|| std::env::var("LARP_PC_RENDER_CLAIM").is_ok_and(|v| v.trim() == "0"))
}

impl Program {
    /// The compute program's hash.
    #[inline]
    pub(crate) fn compute(&self) -> Option<u64> {
        self.of.compute
    }

    /// The pixel program's hash.
    #[inline]
    pub(crate) fn pixel(&self) -> Option<u64> {
        self.of.pixel
    }

    /// Its programs' hashes, for people.
    pub(crate) fn names(&self) -> String {
        let of = &self.of;
        let mut names: Vec<String> = Vec::new();
        for (stage, hash) in [("cs", of.compute), ("ms", of.mesh), ("vs", of.vertex), ("ps", of.pixel)] {
            names.extend(hash.map(|h| format!("{stage}={h:016x}")));
        }
        names.join(" ")
    }
}

/// So long a draw waits that can be left out.
const BRIEF: Duration = Duration::from_millis(2);

impl Programs {
    pub(crate) fn new(pipelines: Pipelines, describe: Describe, wait: Duration) -> Programs {
        Programs { pipelines, describe, described_so: None, by_object: RwLock::default(), wait, drawn: None, counts: Counts::default(), failed: Mutex::default() }
    }

    /// Writes down from now on what is drawn with.
    pub(crate) fn noted_in(self, drawn: Option<Drawn>) -> Programs {
        Programs { drawn, ..self }
    }

    /// Makes what was drawn with in earlier runs, the first of `before` first, and leaves room for what is new. (Behind what a draw waits for.)
    pub(crate) fn ahead(&self, before: &[Wanted]) {
        before.iter().take(self.pipelines.most() * 3 / 4).for_each(|(of, quad)| drop(self.pipelines.prepare(of, *quad)));
    }

    /// Behind [`Self::ahead`]: the compute pipelines of `list` nothing was drawn with yet. The game waits for each of these when it comes to it, as it
    /// cannot leave one out, and in a place of the map nobody was at before the first look of the driver took up to two seconds each. There are not
    /// many. As many as there is room for beside those `before`. How many that were.
    pub(crate) fn computes(&self, list: &Path, before: &[Wanted]) -> Result<usize, String> {
        let most = self.pipelines.most();
        let room = (most * 7 / 8).saturating_sub(before.len().min(most * 3 / 4));
        let known: std::collections::HashSet<u64> = before.iter().filter_map(|(of, _)| of.compute).collect();
        let new: Vec<Pipeline> = created::pipelines(list)?.into_iter().filter(|of| of.compute.is_some_and(|hash| !known.contains(&hash))).take(room).collect();
        new.iter().for_each(|of| drop(self.pipelines.prepare(of, false)));
        Ok(new.len())
    }

    /// Has the driver compile what is in this PC's own list ([`super::met`]) and not kept yet: some pipelines more after each run. How many that were.
    pub(crate) fn keep(&self, list: &Path) -> usize {
        let all = created::pipelines(list).unwrap_or_default();
        all.iter().filter(|of| self.pipelines.keep(of, false) == Ok(true)).count()
    }

    /// A turn of the pipelines is over ([`Pipelines::turn`]). Now and then it is written down what was drawn with lately.
    ///
    /// # Safety
    /// As there.
    pub(crate) unsafe fn turn(&self, through: &dyn Fn(Instant) -> bool) {
        // SAFETY: the caller's.
        let now = unsafe { self.pipelines.turn(through) };
        if now.is_multiple_of(LATELY)
            && let Some(d) = &self.drawn
        {
            d.lately(&self.pipelines.wanted_since(now - LATELY));
        }
    }

    fn note(&self, of: &Pipeline, quad: bool, words: &[u8]) {
        if let Some(d) = &self.drawn {
            d.note(of, quad, words);
        }
    }

    /// What an API object of the engine's draws with. `None`: nobody knows it.
    pub(crate) fn of(&self, object: usize) -> Option<Arc<Program>> {
        let words = (self.describe)(object)?;
        if let Some((w, p)) = self.by_object.read().unwrap_or_else(|e| e.into_inner()).get(&object)
            && Arc::ptr_eq(w, &words)
        {
            return p.clone();
        }
        let program = match created::pipeline(&words) {
            Ok(of) => {
                let whole = self.pipelines.get(&of, false);
                self.note(&of, false, &words);
                let (samples, sample_mask) = of.graphics.as_ref().map_or((1, 1), |g| (g.samples.Count.max(1), g.sample_mask));
                self.counts.objects.fetch_add(1, Relaxed);
                Some(Arc::new(Program { of, words: words.clone(), whole, quad: OnceLock::new(), samples, sample_mask }))
            }
            Err(why) => {
                self.counts.unknown.fetch_add(1, Relaxed);
                self.say(&format!("a pipeline's description: {why}"));
                None
            }
        };
        self.by_object.write().unwrap_or_else(|e| e.into_inner()).insert(object, (words, program.clone()));
        program
    }

    /// With a quicker way to ask what [`Self::still`] asks.
    pub(crate) fn asked_by(mut self, so: fn(usize, &Arc<[u8]>) -> bool) -> Programs {
        self.described_so = Some(so);
        self
    }

    /// Whether `p`, which [`Self::of`] once gave for the object, is what it would give now. Changes nothing any other thread looks at.
    pub(crate) fn still(&self, object: usize, p: &Program) -> bool {
        match self.described_so {
            Some(so) => so(object, &p.words),
            None => (self.describe)(object).is_some_and(|w| Arc::ptr_eq(&w, &p.words)),
        }
    }

    /// The pipeline to draw with now. `None`: not yet, or never (counted).
    ///
    /// `must`: this one cannot be left out, so it is waited for. The engine says so of its draws: for the others it leaves a draw out itself while it has
    /// no pipeline, and draws with the next frame that has one. A compile takes the driver up to half a second, and the whole game would stand still for it.
    pub(crate) fn ready<'a>(&self, p: &'a Program, quad: bool, must: bool) -> Option<&'a Arc<Made>> {
        let with_mask = || {
            self.note(&p.of, true, &p.words);
            self.pipelines.get(&p.of, true)
        };
        let made = if quad { p.quad.get_or_init(with_mask) } else { &p.whole };
        if self.pipelines.want(made) {
            return Some(made);
        }
        if let Some(why) = made.failed() {
            self.counts.without.fetch_add(1, Relaxed);
            self.say(why);
            return None;
        }
        // (It may only have been asked for ahead of its time, or its state went because nobody wanted it for long: now it is wanted.)
        let _ = self.pipelines.get(&p.of, quad);
        let began = Instant::now();
        // (What lies on disk is there in a moment. That moment it gets once, not with every frame.)
        let most = if must { self.wait } else if made.first_look() { BRIEF.min(self.wait) } else { Duration::ZERO };
        // (What a dispatch writes is read in the same frame, so it is made here rather than behind others.)
        let claims = must && p.of.compute.is_some() && claims();
        let there = !most.is_zero() && (claims && self.pipelines.claim(made) || made.wait(most).is_some());
        self.counts.waited_us.fetch_add(began.elapsed().as_micros() as u64, Relaxed);
        slow::spent(On::Programs, began.elapsed());
        if !there {
            self.counts.late.fetch_add(1, Relaxed);
        }
        there.then_some(made)
    }

    fn say(&self, why: &str) {
        let mut f = self.failed.lock().unwrap_or_else(|e| e.into_inner());
        let Some(whole) = f.heard(why) else { return };
        if whole {
            tracing::warn!(why, "PC renderer: a pipeline that will not draw");
        } else {
            let (all, missing) = (f.all.len(), f.missing);
            tracing::warn!("PC renderer: {all} reasons so far why a pipeline will not draw; the pack lacks {missing} programs the game asked for");
        }
    }

    pub(crate) fn stats(&self) -> super::pipelines::Stats {
        self.pipelines.stats()
    }

    pub(crate) fn waiting(&self) -> u64 {
        self.pipelines.stats().waiting
    }

    pub(crate) fn line(&self) -> String {
        let (c, s) = (&self.counts, self.pipelines.stats());
        let n = |v: &AtomicU64| v.load(Relaxed);
        format!(
            "pipelines: {} objects of the engine's ({} not understood), {} made in {:.0} ms of threads (longest {:.0} ms), {} of them from disk in {:.0} ms ({} of these compiled again), {} gone again ({} \
             may stay), {} waiting, {} failed ({} programs missing in the pack), {} left out on purpose; \
             {} draws left out until theirs is there, {} for good; waited {} ms; {} root signatures; {}; {} drawn with so far, in all runs",
            n(&c.objects),
            n(&c.unknown),
            s.made,
            s.milliseconds,
            s.longest_milliseconds,
            s.from_disk,
            s.from_disk_milliseconds,
            s.compiled_again,
            s.gone,
            self.pipelines.most(),
            s.waiting,
            s.failed,
            self.failed.lock().unwrap_or_else(|e| e.into_inner()).missing,
            s.left_out,
            n(&c.late),
            n(&c.without),
            n(&c.waited_us) / 1000,
            s.signatures,
            self.pipelines.kept(),
            self.drawn.as_ref().map_or(0, Drawn::len)
        )
    }
}

/// Why pipelines will not draw, each once.
#[derive(Default)]
struct Whys {
    all: std::collections::HashSet<String>,
    /// So many of them say that the pack does not have a program.
    missing: usize,
}

impl Whys {
    /// So many are said whole. Behind them only their number is, each time it has doubled.
    const WHOLE: usize = 40;

    /// Whether this one is said whole (true) or the number of all (false). `None`: neither.
    fn heard(&mut self, why: &str) -> Option<bool> {
        if self.all.contains(why) {
            return None;
        }
        self.all.insert(why.to_owned());
        self.missing += usize::from(why.starts_with(super::pack::MISSING));
        let n = self.all.len();
        if n <= Self::WHOLE {
            return Some(true);
        }
        (n - 1).checked_div(Self::WHOLE).is_some_and(|times| (n - 1) % Self::WHOLE == 0 && times.is_power_of_two()).then_some(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_missing_programs_are_counted_though_only_the_first_are_named() {
        let mut whys = Whys::default();
        let said: Vec<_> = (0..500).map(|n| whys.heard(&format!("{} mesh program {n:016x} in the pack", crate::render::pack::MISSING))).collect();
        assert_eq!((whys.all.len(), whys.missing), (500, 500));
        assert!(said[..40].iter().all(|s| *s == Some(true)));
        let numbers: Vec<_> = said.iter().enumerate().filter(|(_, s)| **s == Some(false)).map(|(n, _)| n + 1).collect();
        assert_eq!(numbers, [41, 81, 161, 321]);
        assert_eq!(whys.heard("the driver refuses it"), None);
        assert_eq!(whys.heard(&format!("{} mesh program {:016x} in the pack", crate::render::pack::MISSING, 3)), None);
        assert_eq!((whys.all.len(), whys.missing), (501, 500));
    }
}
