//! viceh-hold: the first picture stays until the pipelines that earlier runs drew with are there.
//!
//! What was compiled once lies on disk, and the driver takes it back within some thousandths of a second each; for some five thousand of them that
//! is seconds of all threads. The game would begin its intro meanwhile, and stand still wherever it draws with one that is not there yet. So its first
//! picture is shown with how far the loading is, again and again, and the engine goes on when all are there. Whatever the disk does not have, or has for
//! another driver or another version of the programs, is compiled then as well: only that, the rest is used as it is.
//!
//! (Where much is missing the window before the game's own does it, [`super::prepare`]. Then there is little left to do here.)
//!
//! The engine has a watchdog that ends the process when no frame of its own ends for 30 seconds. With a driver that keeps nothing yet the first
//! compiles take longer than that. [`watch`] has it wait for as long as pipelines are being made, and no longer: if none of them comes to an end for
//! [`STUCK`], something hangs, and the watchdog is right.
//!
//! `VICEH_HOLD=0` lets the game begin at once. The log says how much was used as it was, how much was made anew, and how long that took.
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::*};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use larp_overlay::Notice;

use super::pipelines::Stats;

/// Without any pipeline coming to an end for so long, nobody waits any more.
const STUCK: Duration = Duration::from_secs(90);
/// How often the picture is shown again, and how often the watchdog is told.
const SHOWN: Duration = Duration::from_millis(50);
const TOLD: Duration = Duration::from_millis(500);
/// Fewer than these are not worth a word.
const FEW: u64 = 16;

type Ask = Box<dyn Fn() -> Stats + Send + Sync>;
/// How far the pipelines are.
static HOW_FAR: OnceLock<Ask> = OnceLock::new();
/// All that earlier runs drew with is asked for.
static LISTED: AtomicBool = AtomicBool::new(false);
/// The first picture was held, or need not be.
static OVER: AtomicBool = AtomicBool::new(false);
/// The first picture is held just now: nothing else is to do for the processor.
static HOLDS: AtomicBool = AtomicBool::new(false);
static NOTICE: Mutex<Option<Notice>> = Mutex::new(None);

pub(super) fn asks(how_far: impl Fn() -> Stats + Send + Sync + 'static) {
    let _ = HOW_FAR.set(Box::new(how_far));
}

pub(super) fn holds() -> bool {
    HOLDS.load(Relaxed)
}

pub(super) fn listed() {
    LISTED.store(true, Release);
}

/// What stands over the picture while it is held.
pub(crate) fn notice() -> Option<Notice> {
    NOTICE.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

fn say(notice: Option<Notice>) {
    *NOTICE.lock().unwrap_or_else(PoisonError::into_inner) = notice;
    crate::panels::notices();
}

fn done(s: &Stats) -> u64 {
    s.made + s.failed
}

/// Whether anything still comes to an end.
struct Progress {
    done: u64,
    since: Instant,
}

impl Progress {
    fn new(now: Instant) -> Progress {
        Progress { done: 0, since: now }
    }

    fn goes_on(&mut self, s: &Stats, now: Instant) -> bool {
        if done(s) != self.done || s.waiting == 0 {
            (self.done, self.since) = (done(s), now);
        }
        now.duration_since(self.since) < STUCK
    }
}

/// So many that the driver had to compile, since there was nothing of them that could be used.
fn anew(s: &Stats) -> u64 {
    s.made.saturating_sub(s.from_disk)
}

fn words(s: &Stats) -> Notice {
    let new = anew(s);
    Notice::Progress {
        headline: "Loading shaders".into(),
        detail: (new > 0).then(|| format!("{new} of them are new and were compiled")),
        done: Some((done(s), done(s) + s.waiting)),
        warning: None,
    }
}

/// The engine has shown a picture; `again` shows it once more. Comes back when the game may go on: at once, but for the first picture.
pub(super) fn shown(again: impl FnMut()) {
    if OVER.load(Relaxed) || OVER.swap(true, Relaxed) {
        return;
    }
    let Some(how_far) = HOW_FAR.get() else {
        crate::panels::waiting::over();
        return;
    };
    if std::env::var("VICEH_HOLD").is_ok_and(|v| v.trim() == "0") {
        tracing::info!("viceh-hold: the game begins at once (VICEH_HOLD=0)");
        crate::panels::waiting::over();
        return;
    }
    HOLDS.store(true, Relaxed);
    hold(how_far, &LISTED, again);
    HOLDS.store(false, Relaxed);
}

fn hold(how_far: &dyn Fn() -> Stats, listed: &AtomicBool, mut again: impl FnMut()) {
    let began = Instant::now();
    let mut progress = Progress::new(began);
    let mut said = None;
    let mut panel = crate::panels::waiting::is_open();
    loop {
        let s = how_far();
        let all_there = s.waiting == 0 && listed.load(Acquire);
        let goes_on = progress.goes_on(&s, Instant::now());
        if all_there || !goes_on {
            crate::render::prepare::finish_bar(began.elapsed());
            if panel {
                crate::panels::waiting::over();
            }
            if said.is_some() {
                say(None);
                again();
            }
            let how = if all_there { "everything is there" } else { "nothing came to an end any more, so the game goes on without the rest" };
            tracing::info!(
                "viceh-hold: the first picture was held for {:.1} s: {how}; {} pipelines were used as they lay on disk, {} compiled anew, {} failed, {} still wait",
                began.elapsed().as_secs_f64(),
                s.from_disk,
                anew(&s),
                s.failed,
                s.waiting
            );
            return;
        }
        if !panel && (s.waiting >= FEW || began.elapsed() >= Duration::from_secs(6)) {
            let already_open = crate::panels::waiting::is_open();
            panel = crate::panels::waiting::open();
            if panel && !already_open {
                let had_total = crate::panels::waiting::total_value() != 0;
                crate::panels::waiting::total_if_empty(done(&s) + s.waiting);
                if !had_total {
                    crate::panels::waiting::plan(0, None);
                    crate::panels::waiting::leave_out(crate::panels::waiting::Step::Checking);
                    crate::panels::waiting::leave_out(crate::panels::waiting::Step::Compiling);
                }
                crate::panels::waiting::begins();
            }
        }
        if panel {
            let total = done(&s) + s.waiting;
            crate::panels::waiting::total_if_empty(total);
            let fraction = if total == 0 { 0.0 } else { done(&s) as f32 / total as f32 };
            crate::panels::waiting::at(
                crate::panels::waiting::Progress {
                    part: crate::panels::waiting::part(crate::panels::waiting::Step::Loading, fraction),
                    step: crate::panels::waiting::Step::Loading,
                    line: crate::panels::waiting::ready(),
                    detail: Some(crate::panels::waiting::opening(done(&s), total)),
                },
                None,
            );
        }
        // (While the list is read there may be none yet.)
        if (s.waiting >= FEW || said.is_some()) && said != Some((done(&s), s.waiting)) {
            said = Some((done(&s), s.waiting));
            say(Some(words(&s)));
        }
        again();
        std::thread::sleep(SHOWN);
    }
}

/// Begins to have the engine's watchdog wait while pipelines are made. `heartbeat`: the number in the engine's memory that it looks at.
///
/// # Safety
/// Eight bytes at an address for them, there for good, which the engine only stores to and compares.
pub(super) unsafe fn watch(heartbeat: usize) {
    let watching = move || {
        let mut progress = Progress::new(Instant::now());
        let (mut told, mut gave_up) = (0u64, false);
        loop {
            std::thread::sleep(TOLD);
            let Some(s) = HOW_FAR.get().map(|f| f()) else { continue };
            if s.waiting == 0 {
                if told > 0 {
                    tracing::info!("viceh-hold: the engine's watchdog waited for pipelines for {:.1} s", told as f64 * TOLD.as_secs_f64());
                }
                (told, gave_up, progress) = (0, false, Progress::new(Instant::now()));
            } else if progress.goes_on(&s, Instant::now()) {
                // SAFETY: the caller's.
                unsafe { &*(heartbeat as *const AtomicU64) }.fetch_add(1, Relaxed);
                told += 1;
            } else if !std::mem::replace(&mut gave_up, true) {
                tracing::warn!("viceh-hold: no pipeline came to an end for {STUCK:?}, {} wait: the engine's watchdog is left to itself", s.waiting);
            }
        }
    };
    if let Err(e) = std::thread::Builder::new().name("viceh-watch".into()).spawn(watching) {
        tracing::warn!("viceh-hold: the engine's watchdog does not wait for pipelines: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(made: u64, waiting: u64) -> Stats {
        Stats { made, from_disk: made / 2, waiting, ..Stats::default() }
    }

    #[test]
    fn who_makes_none_for_long_is_not_waited_for() {
        let now = Instant::now();
        let mut p = Progress::new(now);
        assert!(p.goes_on(&at(0, 5), now + STUCK / 2));
        assert!(!p.goes_on(&at(0, 5), now + STUCK));
        assert!(p.goes_on(&at(1, 4), now + STUCK), "one more is there");
        assert!(p.goes_on(&at(1, 4), now + STUCK * 2 - TOLD));
        assert!(p.goes_on(&at(1, 0), now + STUCK * 9), "none is wanted");
    }

    #[test]
    fn a_picture_is_held_until_all_are_there() {
        let (left, all) = (AtomicU64::new(40), AtomicBool::new(false));
        let mut seen = Vec::new();
        hold(&|| at(100 - left.load(Relaxed), left.load(Relaxed)), &all, || {
            seen.push(notice().is_some());
            // The list has an end only later.
            match left.load(Relaxed) {
                0 => all.store(true, Release),
                n => left.store(n - 20, Relaxed),
            }
        });
        assert!(seen.len() >= 4 && seen[0] && seen.last() == Some(&false), "{seen:?}");
        assert!(notice().is_none());
    }
}
