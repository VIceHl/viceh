//! viceh-graph: what the engine's tasks do in some frames, to find what a frame waits for.
//!
//! The engine has its frame done by a graph of tasks: each is run by a worker once those it needs are done. Which of them hold a frame up nobody sees in
//! what they cost all together. `VICEH_GRAPH=<file>` writes down [`FRAMES`] frames, some time after the world is there: a line for each task, recording job
//! and present, with when it began and ended (microseconds), how long its thread ran (thousands of the processor's clock), the thread, and the
//! place of its function in the engine. `VICEH_GRAPH_LATE=<milliseconds>` writes down frames that take longer instead, each with the two before it, in a
//! file of its own, up to [`MOST`] of them. Without the first variable nothing of the engine is changed.
use std::fmt::Write;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering::*};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::Instant;

use larp_game::hooks::Function;

use super::viceh_ring::{self, What};
use windows_sys::Win32::System::Threading::{GetCurrentThread, GetCurrentThreadId};
use windows_sys::Win32::System::WindowsProgramming::QueryThreadCycleTime;

/// So many frames of the world pass before, and are written down. (`VICEH_GRAPH_AFTER=<numbers, with commas>` says otherwise: each gets a file of its own.)
const AFTER: u32 = 700;
const FRAMES: u32 = 24;
/// So many long frames are written down, and so many frames are kept until it is known whether the last is one.
const MOST: u32 = 150;
const KEPT: u32 = 3;

/// The two functions that run a task: how each begins, and where the task's record has the function that does its work.
const RUNS: [(Function, usize); 2] = [
    (Function { rva: 0x257_0310, entry: &[0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x28], rip_relative: &[] }, 0x30),
    (Function { rva: 0x256_FA70, entry: &[0x41, 0x57, 0x41, 0x56, 0x41, 0x55], rip_relative: &[] }, 0xB0),
];
/// Where what a task's function is given begins in its record (on 16 bytes from here on).
const GIVEN: [usize; 2] = [0x0F, 0x2F];
/// The function of many tasks, which only goes on to the one it is given: `mov rax, rcx; mov rcx, [rcx]; ..; mov rax, [rax+8]; ..; jmp rax`.
const GOES_ON: usize = 0x512_9810;
static ENGINES: [AtomicUsize; 2] = [const { AtomicUsize::new(0) }; 2];
/// Where the engine lies.
static BASE: AtomicUsize = AtomicUsize::new(0);

struct Graph {
    file: String,
    since: Instant,
    frame: AtomicU32,
    after: Vec<u32>,
    /// Long frames only: how long is long (microseconds), when the last frame was shown, and how many were written down.
    late: Option<(u32, AtomicU32, AtomicU32)>,
    lines: Mutex<Vec<Line>>,
}

struct Line {
    what: &'static str,
    frame: u32,
    at: usize,
    thread: u32,
    began: u32,
    ended: u32,
    ran: u64,
}

static GRAPH: OnceLock<Graph> = OnceLock::new();

fn ran() -> u64 {
    let mut cycles = 0;
    // SAFETY: the calling thread's own.
    unsafe { QueryThreadCycleTime(GetCurrentThread(), &mut cycles) };
    cycles
}

impl Graph {
    fn on(&self) -> bool {
        if self.late.is_some() {
            return true;
        }
        let now = self.frame.load(Relaxed);
        self.after.iter().any(|&after| (after..after + FRAMES).contains(&now))
    }

    fn done<T>(&self, what: &'static str, at: usize, f: impl FnOnce() -> T) -> T {
        if !self.on() {
            return f();
        }
        let (began, from) = (self.since.elapsed().as_micros() as u32, ran());
        let answer = f();
        let (ended, ran) = (self.since.elapsed().as_micros() as u32, ran() - from);
        // SAFETY: always there.
        let thread = unsafe { GetCurrentThreadId() };
        let line = Line { what, frame: self.frame.load(Relaxed), at, thread, began, ended, ran: ran / 1000 };
        self.lines.lock().unwrap_or_else(PoisonError::into_inner).push(line);
        answer
    }
}

impl Graph {
    /// Frame `now` begins: the one before is written down if it was long, with those kept before it.
    fn look_back(&self, (long, shown, told): &(u32, AtomicU32, AtomicU32), now: u32) {
        let at = self.since.elapsed().as_micros() as u32;
        let took = at.wrapping_sub(shown.swap(at, Relaxed));
        let mut lines = self.lines.lock().unwrap_or_else(PoisonError::into_inner);
        if took < *long || now <= KEPT || told.load(Relaxed) >= MOST {
            lines.retain(|l| l.frame + KEPT > now);
            return;
        }
        // (What still runs comes into the next one's lines.)
        let lines = std::mem::take(&mut *lines);
        let file = format!("{}.late.{}", self.file, told.fetch_add(1, Relaxed));
        std::thread::spawn(move || {
            if let Err(e) = std::fs::write(&file, text(lines)) {
                tracing::warn!("viceh-graph: {file}: {e}");
            }
        });
    }
}

fn text(lines: impl IntoIterator<Item = Line>) -> String {
    let mut text = String::from("what,frame,at,thread,began,ended,ran\n");
    for l in lines {
        let _ = writeln!(text, "{},{},{:x},{},{},{},{}", l.what, l.frame, l.at, l.thread, l.began, l.ended, l.ran);
    }
    text
}

/// `f` does something for the frame that is to be in the file, if there is one, or for what is kept in memory ([`viceh_ring`]).
pub(super) fn done<T>(what: What, at: usize, f: impl FnOnce() -> T) -> T {
    let _goes = viceh_ring::goes(what, at);
    match GRAPH.get() {
        Some(graph) => graph.done(what.name(), at, f),
        None => f(),
    }
}

/// A frame of the world's was shown.
pub(crate) fn frame() {
    viceh_ring::shown();
    let Some(graph) = GRAPH.get() else { return };
    graph.done("shown", 0, || ());
    let now = graph.frame.fetch_add(1, Relaxed) + 1;
    if let Some(late) = &graph.late {
        return graph.look_back(late, now);
    }
    let Some(after) = now.checked_sub(FRAMES).filter(|after| graph.after.contains(after)) else { return };
    let file = if graph.after.len() > 1 { format!("{}.{after}", graph.file) } else { graph.file.clone() };
    let text = text(graph.lines.lock().unwrap_or_else(PoisonError::into_inner).drain(..));
    match std::fs::write(&file, text) {
        Ok(()) => tracing::info!("viceh-graph: {FRAMES} frames are in {file}"),
        Err(e) => tracing::warn!("viceh-graph: {file}: {e}"),
    }
}

extern "system" fn run<const N: usize>(job: usize) -> u64 {
    // SAFETY: the function this stands in for, with its argument.
    let engines = || unsafe { std::mem::transmute::<usize, extern "system" fn(usize) -> u64>(ENGINES[N].load(Acquire))(job) };
    let base = BASE.load(Relaxed);
    if !viceh_ring::on() && !GRAPH.get().is_some_and(Graph::on) {
        return engines();
    }
    // SAFETY: a job of the engine's names its task's record, and that the function.
    let record = unsafe { ((job + 0x18) as *const usize).read() };
    // SAFETY: as above; and what the function is given: for this one, an argument and the function to go on to.
    let at = unsafe {
        match ((record + RUNS[N].1) as *const usize).read() {
            at if at == base + GOES_ON => ((((record + GIVEN[N]) & !15) + 8) as *const usize).read(),
            at => at,
        }
    };
    done([What::Task, What::LargeTask][N], at.wrapping_sub(base), engines)
}

/// # Safety
/// See [`super::install`].
pub(super) unsafe fn install(base: usize) -> Result<(), String> {
    viceh_ring::install();
    let file = std::env::var("VICEH_GRAPH").ok();
    if file.is_none() && !viceh_ring::on() {
        return Ok(());
    }
    BASE.store(base, Relaxed);
    let after = std::env::var("VICEH_GRAPH_AFTER").ok().map(|v| v.split(',').filter_map(|n| n.trim().parse().ok()).collect::<Vec<u32>>());
    let after = after.filter(|a| !a.is_empty()).unwrap_or_else(|| vec![AFTER]);
    let late = std::env::var("VICEH_GRAPH_LATE").ok().and_then(|v| v.trim().parse::<f32>().ok());
    let late = late.map(|ms| ((ms * 1000.0) as u32, AtomicU32::new(0), AtomicU32::new(0)));
    if let Some(file) = file {
        let _ = GRAPH.set(Graph { file, since: Instant::now(), after, late, frame: AtomicU32::new(0), lines: Mutex::default() });
    }
    for (n, ours) in [run::<0> as *const () as usize, run::<1> as *const () as usize].into_iter().enumerate() {
        // SAFETY: by contract.
        unsafe { super::before(base, &RUNS[n].0, ours, &ENGINES[n], "viceh-graph") }?;
    }
    Ok(())
}
