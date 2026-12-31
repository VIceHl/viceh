//! viceh-seen: whether the screen shows what the game means.
//!
//! Pictures may come in time and still be wrong: the same place twice, a picture nobody ever saw, a step of the camera that does not fit the time until
//! the next picture. `VICEH_SEEN=<file>` writes one line for each picture and, every ten seconds, one into the log:
//!
//! - what the game meant: the update it comes from, when that began, and where the camera is and looks ([`updated`], [`begins`]);
//! - when it was handed over ([`handed`]);
//! - when it was on the screen, by the window's own statistics ([`Sample`]). They tell of the last picture the screen took and at which of its
//!   refreshes. Where they skip one, its time stays open and it is counted as never shown only if there were too few refreshes for it.
//!
//! Frames go through the engine in turn, so the oldest that was begun and not shown is the one that is handed over. `waits` in the file has how many
//! were begun behind it: if that changes and stays, the pairing has slipped.
//!
//! A line costs two questions to the window and some writes into memory; a thread of its own writes the file. `VICEH_SEEN_FAULT=<seconds>` proves it: so
//! often, in turn, a picture is handed over [`LATE`] late, one is handed over twice at once, and the camera is told to stand for three pictures.
//! The file has each in `fault`.
use std::collections::VecDeque;
use std::fmt::Write as _;
use std::io::Write as _;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering::*};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::Duration;

use windows::Win32::Graphics::Dxgi::{DXGI_FRAME_STATISTICS, IDXGISwapChain3};

const LATE: Duration = Duration::from_millis(40);
/// Pictures the figures of ten seconds are kept for, at the most.
const MOST: usize = 8192;
/// A camera that stands so long between two moves is told of (milliseconds).
const STANDS: f64 = 30.0;
/// The camera moves if it goes so fast (metres a second), judged over so many pictures to each side.
const GOES: f64 = 2.0;
const AROUND: usize = 6;
/// A step so long (metres) is a jump to another place.
const JUMP: f64 = 25.0;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn QueryPerformanceCounter(ticks: *mut i64) -> i32;
    fn QueryPerformanceFrequency(ticks: *mut i64) -> i32;
}

fn ticks() -> i64 {
    let mut n = 0;
    // SAFETY: a place for the answer.
    unsafe { QueryPerformanceCounter(&mut n) };
    n
}

fn hertz() -> i64 {
    static HERTZ: OnceLock<i64> = OnceLock::new();
    *HERTZ.get_or_init(|| {
        let mut n = 0;
        // SAFETY: as above.
        unsafe { QueryPerformanceFrequency(&mut n) };
        n.max(1)
    })
}

/// What the game meant with a frame.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
struct Meant {
    update: u64,
    began: i64,
    at: [f32; 3],
    looks: [f32; 3],
}

/// What the window says: the last present that the screen took, at which refresh, and when the latest refresh was and which.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
struct Sample {
    count: u32,
    taken_at: u32,
    refresh: u32,
    when: i64,
}

#[derive(Clone, Copy, Default, Debug, PartialEq)]
struct Picture {
    /// None: made between two of the game's.
    meant: Option<Meant>,
    waits: usize,
    handed: i64,
    /// The window's number of the present.
    count: u32,
    /// When it was on the screen, as far as the window said.
    shown: Option<i64>,
    never: bool,
    fault: &'static str,
}

#[derive(Default)]
struct State {
    begun: VecDeque<Meant>,
    /// Of the game's frames that were taken over and not handed over yet, by their number.
    taken: VecDeque<(u64, Option<Meant>, usize)>,
    pictures: VecDeque<Picture>,
    /// The first of them that is not in the file yet, counted from the front.
    written: usize,
    last: Option<Sample>,
    /// Pictures of this window that never came, and questions it did not answer.
    refused: u64,
    faults: u32,
    fault_at: i64,
    camera_stands: u32,
    stood_at: Option<Meant>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
static UPDATE: AtomicU64 = AtomicU64::new(0);
static BEGAN: AtomicI64 = AtomicI64::new(0);

fn file() -> Option<&'static str> {
    static FILE: OnceLock<Option<String>> = OnceLock::new();
    FILE.get_or_init(|| {
        let file = std::env::var("VICEH_SEEN").ok().filter(|f| !f.is_empty())?;
        std::thread::Builder::new().name("viceh-seen".into()).spawn(writes).ok()?;
        Some(file)
    })
    .as_deref()
}

pub(crate) fn on() -> bool {
    file().is_some()
}

fn fault_every() -> i64 {
    static EVERY: OnceLock<i64> = OnceLock::new();
    *EVERY.get_or_init(|| std::env::var("VICEH_SEEN_FAULT").ok().and_then(|v| v.trim().parse::<f64>().ok()).filter(|n| *n >= 1.0).map_or(0, |n| (n * hertz() as f64) as i64))
}

fn with<T>(f: impl FnOnce(&mut State) -> T) -> T {
    f(STATE.lock().unwrap_or_else(PoisonError::into_inner).get_or_insert_default())
}

/// One of the game's updates is over; it `began` then.
pub(crate) fn updated(began: i64) {
    BEGAN.store(began, Relaxed);
    UPDATE.fetch_add(1, Release);
}

/// The clock, for whoever tells of an update.
pub(crate) fn now() -> i64 {
    ticks()
}

/// The engine begins to draw a frame from a camera with this matrix (its fourth row is the place, its third points back from where it looks).
pub(super) fn begins(matrix: &[[f32; 4]; 4]) {
    if !on() {
        return;
    }
    let row = |i: usize| [matrix[i][0], matrix[i][1], matrix[i][2]];
    let mut meant = Meant { update: UPDATE.load(Acquire), began: BEGAN.load(Relaxed), at: row(3), looks: row(2).map(|n| -n) };
    with(|s| {
        if s.camera_stands > 0 {
            s.camera_stands -= 1;
            let from = *s.stood_at.get_or_insert(meant);
            (meant.at, meant.looks) = (from.at, from.looks);
        } else {
            s.stood_at = None;
        }
        s.begun.push_back(meant);
        while s.begun.len() > 8 {
            s.begun.pop_front();
        }
    });
}

/// The game shows its frame with the number `frame`, whether or not that comes to the window.
pub(super) fn taken(frame: u64) {
    if !on() {
        return;
    }
    with(|s| {
        let meant = s.begun.pop_front();
        let waits = s.begun.len();
        s.taken.push_back((frame, meant, waits));
        while s.taken.len() > 8 {
            s.taken.pop_front();
        }
    });
}

fn ask(swap: &IDXGISwapChain3) -> Option<Sample> {
    let mut s = DXGI_FRAME_STATISTICS::default();
    // SAFETY: a live window's buffers, and a place for the answer.
    unsafe { swap.GetFrameStatistics(&mut s) }.ok()?;
    (s.SyncQPCTime != 0).then_some(Sample { count: s.PresentCount, taken_at: s.PresentRefreshCount, refresh: s.SyncRefreshCount, when: s.SyncQPCTime })
}

/// `present` hands a picture over to the window: that of the game's frame `frame`, or one made between two.
pub(super) fn handed<T>(swap: &IDXGISwapChain3, frame: Option<u64>, mut present: impl FnMut() -> T) -> T {
    if !on() {
        return present();
    }
    let fault = with(|s| s.fault_now(ticks(), fault_every()));
    match fault {
        "late" => std::thread::sleep(LATE),
        "twice" => drop(present()),
        _ => {}
    }
    let before = ask(swap);
    let handed = ticks();
    let answer = present();
    // SAFETY: a plain query.
    let count = unsafe { swap.GetLastPresentCount() }.unwrap_or(0);
    let after = ask(swap);
    with(|s| {
        let found = frame.and_then(|f| s.taken.iter().position(|t| t.0 == f)).and_then(|at| s.taken.drain(..=at).next_back());
        if fault == "twice" {
            // (It was handed over a moment before, and nothing says when it was on the screen.)
            s.add(Picture { handed, count: count.wrapping_sub(1), fault: "twice", ..Picture::default() });
        }
        s.add(Picture { meant: found.and_then(|f| f.1), waits: found.map_or(0, |f| f.2), handed, count, fault: if fault == "twice" { "" } else { fault }, ..Picture::default() });
        for sample in [before, after] {
            match sample {
                Some(sample) => s.sampled(sample),
                None => s.refused += 1,
            }
        }
    });
    answer
}

impl State {
    fn fault_now(&mut self, now: i64, every: i64) -> &'static str {
        if every == 0 {
            return "";
        }
        if self.fault_at == 0 {
            self.fault_at = now + every;
        }
        if now < self.fault_at {
            return "";
        }
        self.fault_at = now + every;
        self.faults += 1;
        match self.faults % 3 {
            1 => "late",
            2 => "twice",
            _ => {
                self.camera_stands = 3;
                "stands"
            }
        }
    }

    fn add(&mut self, picture: Picture) {
        self.pictures.push_back(picture);
        while self.pictures.len() > MOST {
            self.pictures.pop_front();
            self.written = self.written.saturating_sub(1);
        }
    }

    /// The window tells of a refresh.
    fn sampled(&mut self, now: Sample) {
        let before = self.last.replace(now);
        // (A new window counts from the beginning.)
        let before = before.filter(|b| now.count.wrapping_sub(b.count) < 1000 && now.taken_at >= b.taken_at);
        if before.is_some_and(|b| b.count == now.count) {
            return;
        }
        if let Some(p) = self.pictures.iter_mut().rev().take(64).find(|p| p.count == now.count && p.shown.is_none()) {
            // What it tells the time of may be a later refresh than the one that took the picture: then only that it was there by then.
            p.shown = (now.refresh == now.taken_at).then_some(now.when);
        }
        let Some(before) = before else { return };
        // Between the two there was room for one picture a refresh. Those that go beyond it were never on the screen; the later one of a pair is.
        let between = now.count.wrapping_sub(before.count).saturating_sub(1);
        let room = now.taken_at.wrapping_sub(before.taken_at).saturating_sub(1);
        for count in (0..between.saturating_sub(room)).map(|i| before.count.wrapping_add(1 + i)) {
            if let Some(p) = self.pictures.iter_mut().rev().take(64).find(|p| p.count == count) {
                p.never = true;
            }
        }
    }
}

fn apart(a: [f32; 3], b: [f32; 3]) -> f64 {
    (0..3).map(|i| f64::from(a[i] - b[i]).powi(2)).sum::<f64>().sqrt()
}

/// The figures of a row of pictures.
#[derive(Default, Debug, PartialEq)]
struct Figures {
    pictures: usize,
    /// How many have a time on the screen.
    timed: usize,
    never: usize,
    /// The camera moves, and this picture has the place of the one before.
    twice: usize,
    /// Intervals over one and a half times the middle one, and the longest (ms).
    late: usize,
    longest: f64,
    /// How often the camera stood between two moves for [`STANDS`] or more, in all and at the longest (ms).
    stood: (usize, f64, f64),
    /// Of the time in which the camera went, how much of the way fits the time it was shown in, of 100.
    smooth: Option<f64>,
    /// From the beginning of the update to the screen (ms): half within, nine of ten within.
    delay: Option<[f64; 2]>,
}

fn figures(pictures: &[Picture], hertz: i64) -> Figures {
    let ms = |ticks: i64| ticks as f64 * 1000.0 / hertz as f64;
    let mut f = Figures { pictures: pictures.len(), never: pictures.iter().filter(|p| p.never).count(), ..Figures::default() };
    let mut delays: Vec<f64> = pictures.iter().filter_map(|p| Some(ms(p.shown? - p.meant.filter(|m| m.began != 0)?.began))).collect();
    delays.sort_by(f64::total_cmp);
    f.timed = pictures.iter().filter(|p| p.shown.is_some()).count();
    f.delay = (!delays.is_empty()).then(|| [5, 9].map(|t| delays[(delays.len() * t / 10).min(delays.len() - 1)]));
    // From here on only the game's own that were on the screen.
    let own: Vec<(&Picture, Meant)> = pictures.iter().filter(|p| !p.never).filter_map(|p| Some((p, p.meant?))).collect();
    // (One clock for both ends of a step: the screen's if both have it.)
    let steps: Vec<(f64, f64)> = own
        .windows(2)
        .map(|w| {
            let time = match (w[0].0.shown, w[1].0.shown) {
                (Some(a), Some(b)) => b - a,
                _ => w[1].0.handed - w[0].0.handed,
            };
            (ms(time), apart(w[0].1.at, w[1].1.at))
        })
        .collect();
    let mut times: Vec<f64> = steps.iter().map(|s| s.0).collect();
    times.sort_by(f64::total_cmp);
    let Some(&middle) = times.get(times.len() / 2) else { return f };
    f.late = times.iter().filter(|&&t| t > 1.5 * middle).count();
    f.longest = times[times.len() - 1];
    let (mut wrong, mut time, mut stands) = (0.0, 0.0, 0.0);
    for (i, &(t, way)) in steps.iter().enumerate() {
        let (from, to) = (i.saturating_sub(AROUND), (i + AROUND + 1).min(steps.len()));
        let near = &steps[from..to];
        let sum = |s: &[(f64, f64)]| s.iter().fold((0.0, 0.0), |a, s| (a.0 + s.0, a.1 + s.1));
        let went = |s: &[(f64, f64)]| s.iter().any(|s| s.1 * 1000.0 >= GOES * s.0.max(1.0) && s.1 < JUMP);
        let still = way == 0.0;
        // It stands only if it went before and goes on after.
        if still && went(&steps[..i][i.saturating_sub(AROUND)..]) || still && stands > 0.0 {
            f.twice += 1;
            stands += t;
        } else if !still && stands > 0.0 {
            if stands >= STANDS && way < JUMP {
                f.stood = (f.stood.0 + 1, f.stood.1 + stands, f.stood.2.max(stands));
            }
            stands = 0.0;
        }
        let (t_all, way_all) = sum(near);
        if near.iter().any(|s| s.1 >= JUMP) || t_all <= 0.0 || way_all * 1000.0 < GOES * t_all {
            continue;
        }
        // The way at the speed of those around it takes so long; it was given `t`.
        wrong += (way * t_all / way_all - t).abs();
        time += t;
    }
    // (All of it is wrong when one step has the way of all others: then this sum is twice the time.)
    f.smooth = (time > 0.0).then(|| (100.0 * (1.0 - wrong / (2.0 * time))).max(0.0));
    f
}

impl std::fmt::Display for Figures {
    fn fmt(&self, to: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(to, "{} pictures, {} with a time on the screen", self.pictures, self.timed)?;
        if let Some(smooth) = self.smooth {
            write!(to, "; smoothness {smooth:.1} of 100")?;
        }
        write!(to, "; {} never shown, {} from the same place as the one before, {} late, {:.0} ms the longest", self.never, self.twice, self.late, self.longest)?;
        write!(to, "; the camera stood {} times for {STANDS} ms or more, {:.0} ms in all, {:.0} at the longest", self.stood.0, self.stood.1, self.stood.2)?;
        if let Some([half, most]) = self.delay {
            write!(to, "; from the update to the screen {half:.0} ms, nine of ten within {most:.0}")?;
        }
        Ok(())
    }
}

const HEAD: &str = "present,update,update_began_qpc,x,y,z,look_x,look_y,look_z,waits,handed_qpc,shown_qpc,never,fault\n";

fn line(to: &mut String, p: &Picture) {
    let _ = write!(to, "{},", p.count);
    match p.meant {
        Some(Meant { update, began, at: [x, y, z], looks: [a, b, c] }) => {
            let _ = write!(to, "{update},{began},{x},{y},{z},{a:.5},{b:.5},{c:.5},");
        }
        None => to.push_str(",,,,,,,,"),
    }
    let shown = p.shown.map_or(String::new(), |n| n.to_string());
    let _ = writeln!(to, "{},{},{shown},{},{}", p.waits, p.handed, u8::from(p.never), p.fault);
}

/// The thread that writes. A picture goes into the file half a second after it was handed over: by then the window has told all it will.
fn writes() {
    let Some(name) = file() else { return };
    let mut to = match std::fs::File::create(name) {
        Ok(to) => to,
        Err(e) => return tracing::warn!("viceh-seen: {name}: {e}"),
    };
    let _ = write!(to, "# qpc_hz={}\n{HEAD}", hertz());
    tracing::info!("viceh-seen: every picture goes into {name}{}", if fault_every() != 0 { ", with faults put in on purpose" } else { "" });
    let mut told = ticks();
    loop {
        std::thread::sleep(Duration::from_millis(500));
        let now = ticks();
        let mut text = String::new();
        let ten = with(|s| {
            let ripe = s.pictures.iter().take_while(|p| now - p.handed > hertz() / 2).count();
            s.pictures.range(s.written.min(ripe)..ripe).for_each(|p| line(&mut text, p));
            s.written = ripe;
            (now - told >= 10 * hertz()).then(|| {
                let all: Vec<Picture> = s.pictures.drain(..ripe).collect();
                s.written = 0;
                (all, std::mem::take(&mut s.refused), s.begun.len())
            })
        });
        if let Err(e) = to.write_all(text.as_bytes()) {
            return tracing::warn!("viceh-seen: {name}: {e}");
        }
        if let Some((all, refused, waits)) = ten {
            told = now;
            if all.iter().any(|p| p.meant.is_some()) {
                tracing::info!("viceh-seen: {}; {refused} questions to the window without an answer, {waits} frames begun and not shown", figures(&all, hertz()));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A picture every 20 ms, a metre on each, on a clock of a thousand a second.
    fn drive(n: i64) -> Vec<Picture> {
        (0..n)
            .map(|i| Picture {
                meant: Some(Meant { update: i as u64, began: i * 20 + 1, at: [i as f32, 0.0, 0.0], looks: [1.0, 0.0, 0.0] }),
                handed: i * 20 + 40,
                count: i as u32,
                shown: Some(i * 20 + 51),
                ..Picture::default()
            })
            .collect()
    }

    #[test]
    fn a_drive_that_is_even_is_smooth() {
        let f = figures(&drive(100), 1000);
        assert_eq!((f.pictures, f.timed, f.never, f.twice, f.late, f.stood.0), (100, 100, 0, 0, 0, 0));
        assert_eq!((f.smooth, f.delay), (Some(100.0), Some([50.0, 50.0])));
    }

    #[test]
    fn a_camera_that_stands_though_pictures_come_in_time_is_found() {
        let mut all = drive(100);
        // Three pictures from the place of the fiftieth, and then where it would have been.
        let at = all[50].meant.unwrap().at;
        all[51..=53].iter_mut().for_each(|p| p.meant.as_mut().unwrap().at = at);
        let f = figures(&all, 1000);
        assert_eq!((f.twice, f.late, f.stood), (3, 0, (1, 60.0, 60.0)));
        assert!(f.smooth.unwrap() < 98.0, "{f}");
    }

    #[test]
    fn a_camera_nobody_moves_does_not_stand_in_the_way() {
        let mut all = drive(100);
        all.iter_mut().for_each(|p| p.meant.as_mut().unwrap().at = [5.0; 3]);
        let f = figures(&all, 1000);
        assert_eq!((f.twice, f.stood.0, f.smooth), (0, 0, None));
        // It went and then stops for good.
        let mut all = drive(100);
        let at = all[50].meant.unwrap().at;
        all[51..].iter_mut().for_each(|p| p.meant.as_mut().unwrap().at = at);
        assert_eq!(figures(&all, 1000).stood.0, 0);
    }

    #[test]
    fn one_that_comes_late_and_one_nobody_saw_are_told() {
        let mut all = drive(100);
        all[50..].iter_mut().for_each(|p| p.shown = p.shown.map(|n| n + 40));
        all[70].never = true;
        let f = figures(&all, 1000);
        assert_eq!((f.late, f.never), (2, 1), "the one before the lost one stays on the screen for two");
        assert_eq!(f.longest, 60.0);
        assert!(f.smooth.unwrap() < 99.0);
    }

    #[test]
    fn the_windows_answers_find_their_pictures() {
        let mut s = State::default();
        for count in 1..=6 {
            s.add(Picture { count, ..Picture::default() });
        }
        let at = |count, taken_at, refresh, when| Sample { count, taken_at, refresh, when };
        s.sampled(at(1, 10, 10, 100));
        s.sampled(at(1, 10, 11, 200));
        // Two and three were given for one refresh: two was never there.
        s.sampled(at(3, 11, 11, 200));
        // Four and five had a refresh each; nobody asked in time for four.
        s.sampled(at(5, 13, 13, 400));
        // It came at 14, and the time is that of 15.
        s.sampled(at(6, 14, 15, 600));
        let told: Vec<_> = s.pictures.iter().map(|p| (p.count, p.shown, p.never)).collect();
        assert_eq!(told, [(1, Some(100), false), (2, None, true), (3, Some(200), false), (4, None, false), (5, Some(400), false), (6, None, false)]);
    }

    #[test]
    fn faults_come_in_turn_and_only_if_asked_for() {
        let mut s = State::default();
        assert_eq!([1, 1000, 100_000].map(|t| s.fault_now(t, 0)), [""; 3]);
        assert_eq!([1, 100, 102, 150, 205, 310].map(|t| s.fault_now(t, 100)), ["", "", "late", "", "twice", "stands"]);
        assert_eq!(s.camera_stands, 3);
    }

    #[test]
    fn a_line_has_as_many_values_as_the_head() {
        let values = |p: &Picture| {
            let mut text = String::new();
            line(&mut text, p);
            text.matches(',').count()
        };
        assert_eq!([values(&drive(1)[0]), values(&Picture::default())], [HEAD.matches(',').count(); 2]);
    }
}
