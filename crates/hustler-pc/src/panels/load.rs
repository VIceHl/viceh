//! What the game costs the PC: how busy its processor and its graphics card are, and the memory of both.
use std::collections::HashMap;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use windows::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX};
use windows_sys::Win32::Foundation::{CloseHandle, FILETIME, HANDLE};
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes, GetSystemTimes, GetThreadId, GetThreadTimes, THREAD_QUERY_LIMITED_INFORMATION};
use windows_sys::core::w;

use super::figures::{Figures, Which};
use super::gauge::Card;
use super::power::Counters;
use crate::render;
use crate::system::viceh_pages;

fn time(t: FILETIME) -> u64 {
    u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime)
}

/// Time on all processors together: with this program, with nothing, and all there was.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Spent {
    game: u64,
    idle: u64,
    all: u64,
}

impl Spent {
    fn now() -> Option<Spent> {
        let mut t = [FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 }; 7];
        let [born, gone, kernel, user, idle, all_kernel, all_user] = &mut t;
        // SAFETY: plain questions about this process and the system, with room for the answers.
        let known = unsafe { GetProcessTimes(GetCurrentProcess(), born, gone, kernel, user) != 0 && GetSystemTimes(idle, all_kernel, all_user) != 0 };
        // (The kernel's time has the idle time in it.)
        known.then(|| Spent { game: time(t[2]) + time(t[3]), idle: time(t[4]), all: time(t[5]) + time(t[6]) })
    }

    /// How busy the processor was since `before`, in percent: with the game, with everything.
    fn since(self, before: Spent) -> Option<[f32; 2]> {
        let all = self.all.checked_sub(before.all).filter(|&all| all > 0)? as f32;
        let part = |n: u64| (100.0 * n as f32 / all).clamp(0.0, 100.0);
        Some([part(self.game.saturating_sub(before.game)), 100.0 - part(self.idle.saturating_sub(before.idle))])
    }
}

/// How long each thread of the game had run when it was last asked.
struct Threads {
    ran: HashMap<u32, u64>,
    asked: Instant,
}

impl Threads {
    fn now(now: Instant) -> Threads {
        type Next = unsafe extern "system" fn(HANDLE, HANDLE, u32, u32, u32, *mut HANDLE) -> i32;
        static NEXT: OnceLock<Option<Next>> = OnceLock::new();
        let mut ran = HashMap::new();
        // (The list of all threads of the PC, which is the documented way, takes many times as long.)
        // SAFETY: a function of Windows' with this signature, plain questions, and handles that are closed behind the next one.
        unsafe {
            let next = NEXT.get_or_init(|| GetProcAddress(GetModuleHandleW(w!("ntdll.dll")), c"NtGetNextThread".as_ptr().cast()).map(|f| std::mem::transmute(f)));
            let mut last: HANDLE = std::ptr::null_mut();
            while let Some(next) = next {
                let mut one = std::ptr::null_mut();
                let found = next(GetCurrentProcess(), last, THREAD_QUERY_LIMITED_INFORMATION, 0, 0, &mut one) >= 0;
                if !last.is_null() {
                    CloseHandle(last);
                }
                if !found {
                    break;
                }
                last = one;
                let mut t = [FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 }; 4];
                let [born, gone, kernel, user] = &mut t;
                if GetThreadTimes(one, born, gone, kernel, user) != 0 {
                    ran.insert(GetThreadId(one), time(t[2]) + time(t[3]));
                }
            }
        }
        Threads { ran, asked: now }
    }

    /// How much of one processor the busiest one had since `before`, in percent.
    fn since(&self, before: &Threads) -> Option<f32> {
        let took = self.asked.saturating_duration_since(before.asked).as_nanos() as f64 / 100.0;
        // (One that began meanwhile counts with the next time.)
        let most = self.ran.iter().filter_map(|(id, ran)| Some(ran.saturating_sub(*before.ran.get(id)?))).max()?;
        (took > 0.0).then(|| (100.0 * most as f64 / took).clamp(0.0, 100.0) as f32)
    }
}

/// What was last asked for, and what came of it.
#[derive(Default)]
pub(super) struct Load {
    spent: Option<(Instant, Spent)>,
    processor: Option<[f32; 2]>,
    threads: Option<Threads>,
    busiest: Option<f32>,
    card: Option<Card>,
    /// The counters for the processor's clock and power, and for which of the two they are.
    counters: ([bool; 2], Option<Counters>),
    /// Which figures are asked for, since when, and which of them came at least once.
    asked: Option<(Which, Instant)>,
    came: u32,
    /// Those that this PC did not give in all that time ([`Which`]).
    pub(super) absent: u32,
}

impl Load {
    /// Shorter than this the counts of time say little.
    const OVER: Duration = Duration::from_millis(900);
    /// What did not come by now does not come at all.
    const LONG: Duration = Duration::from_secs(5);

    /// Puts those that are wanted into the figures. Nothing is asked for the others.
    pub(super) fn fill(&mut self, figures: &mut Figures, which: Which, now: Instant) {
        self.of_processor(figures, which, now);
        self.of_card(figures, which, now);
        if which.has(Which::MEMORY) || which.has(Which::RESERVED) {
            // (Large pages are the game's, too, and Windows does not count them there.)
            let [_, large] = viceh_pages::held();
            figures.memory = memory().map(|[used, reserved, all]| [used + large, reserved + large, all]);
        }
        figures.large = (which.has(Which::LARGE) && viceh_pages::asked()).then(viceh_pages::held);
        figures.pipelines = render::pipelines_so_far();
        self.looks_what_is_there(figures, which, now);
    }

    fn of_processor(&mut self, figures: &mut Figures, which: Which, now: Instant) {
        let over = |since: Instant| now.saturating_duration_since(since) >= Self::OVER;
        if !which.has(Which::PROCESSOR) {
            (self.spent, self.processor) = (None, None);
        } else if self.spent.is_none_or(|(since, _)| over(since))
            && let Some(spent) = Spent::now()
        {
            self.processor = self.spent.and_then(|(_, before)| spent.since(before));
            self.spent = Some((now, spent));
        }
        if !which.has(Which::THREAD) {
            (self.threads, self.busiest) = (None, None);
        } else if self.threads.as_ref().is_none_or(|before| over(before.asked)) {
            let threads = Threads::now(now);
            self.busiest = self.threads.as_ref().and_then(|before| threads.since(before));
            self.threads = Some(threads);
        }
        let wanted = [Which::PROCESSOR_CLOCK, Which::PROCESSOR_POWER].map(|one| which.has(one));
        if self.counters.0 != wanted {
            self.counters = (wanted, Counters::new(wanted));
        }
        let [mhz, watts] = self.counters.1.as_mut().map(|c| c.now(now)).unwrap_or_default();
        figures.processor = self.processor;
        figures.processor_is = [mhz, watts, self.busiest];
    }

    fn of_card(&mut self, figures: &mut Figures, which: Which, now: Instant) {
        if which.has(Which::CARD_MEMORY) {
            figures.card_memory = render::card_memory_used();
        }
        // (NVIDIA's driver says itself how busy it is.)
        figures.card = if which.has(Which::CARD) { render::card_busy() } else { None };
        let parts = which.has(Which::CARD_CLOCK) || which.has(Which::CARD) && figures.card.is_none();
        let sensors = which.has(Which::CARD_WARMTH) || which.has(Which::CARD_POWER);
        if !parts && !sensors {
            return;
        }
        if self.card.is_none() {
            self.card = render::card_luid().and_then(Card::new);
        }
        let card = self.card.as_mut().map(|card| card.now([parts, sensors], now)).unwrap_or_default();
        figures.card = figures.card.or(card.busy);
        figures.card_is = [card.mhz, card.degrees, card.power];
    }

    /// What was asked for long enough and never came is not there on this PC.
    fn looks_what_is_there(&mut self, figures: &Figures, which: Which, now: Instant) {
        let [gpu_mhz, degrees, power] = figures.card_is;
        let [cpu_mhz, watts, busiest] = figures.processor_is;
        let all = [
            (Which::CARD, figures.card.is_some()),
            (Which::CARD_CLOCK, gpu_mhz.is_some()),
            (Which::CARD_WARMTH, degrees.is_some()),
            (Which::CARD_POWER, power.is_some()),
            (Which::CARD_MEMORY, figures.card_memory.is_some()),
            (Which::PROCESSOR, figures.processor.is_some()),
            (Which::PROCESSOR_CLOCK, cpu_mhz.is_some()),
            (Which::PROCESSOR_POWER, watts.is_some()),
            (Which::THREAD, busiest.is_some()),
        ];
        let since = match self.asked {
            Some((before, since)) if before == which => since,
            _ => now,
        };
        self.asked = Some((which, since));
        let long = now.saturating_duration_since(since) >= Self::LONG;
        for (one, there) in all {
            if there {
                self.came |= one.0;
                self.absent &= !one.0;
            } else if long && which.has(one) && self.came & one.0 == 0 {
                self.absent |= one.0;
            }
        }
    }
}

/// What the game has in the PC's memory now, what it has asked Windows for (a promise, and often twice as much and more), and all the PC has.
fn memory() -> Option<[u64; 3]> {
    let mut game = PROCESS_MEMORY_COUNTERS_EX { cb: size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32, ..Default::default() };
    // SAFETY: questions about this process and the system; both structures say how large they are.
    unsafe {
        let own = windows::Win32::Foundation::HANDLE(GetCurrentProcess());
        if !K32GetProcessMemoryInfo(own, (&raw mut game).cast::<PROCESS_MEMORY_COUNTERS>(), game.cb).as_bool() {
            return None;
        }
        let mut all: MEMORYSTATUSEX = std::mem::zeroed();
        all.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
        (GlobalMemoryStatusEx(&mut all) != 0).then_some([game.WorkingSetSize as u64, game.PrivateUsage as u64, all.ullTotalPhys])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_processor_is_busy_with_what_is_not_idle() {
        let before = Spent { game: 100, idle: 1000, all: 5000 };
        let now = Spent { game: 1100, idle: 3500, all: 10_000 };
        assert_eq!(now.since(before), Some([20.0, 50.0]));
        assert_eq!(before.since(before), None);
        // (Idle time is counted by itself, and may be a little more than all.)
        assert_eq!(Spent { game: 100, idle: 7000, all: 10_000 }.since(before), Some([0.0, 0.0]));
    }

    #[test]
    fn this_program_has_memory_and_takes_time() {
        let [game, reserved, all] = memory().unwrap();
        assert!(game > 1 << 20 && all > 1 << 30, "{game} {reserved} {all}");
        let (mut load, mut figures, t) = (Load::default(), Figures::default(), Instant::now());
        load.fill(&mut figures, Which::EVERY, t);
        assert_eq!(figures.processor, None);
        let before = Spent::now().unwrap();
        while Spent::now().unwrap() == before {
            std::hint::spin_loop();
        }
        load.fill(&mut figures, Which::EVERY, t + Duration::from_secs(1));
        let [game, all] = figures.processor.unwrap();
        assert!((0.0..=100.0).contains(&game) && (0.0..=100.0).contains(&all), "{game} {all}");
        let busiest = figures.processor_is[2].expect("this thread at least");
        assert!((0.0..=100.0).contains(&busiest), "{busiest}");
        // What did not come in all that time is said to be missing; what is off is neither asked for nor missing.
        load.fill(&mut figures, Which::EVERY, t + Duration::from_secs(9));
        assert_eq!(load.absent & (Which::PROCESSOR.0 | Which::THREAD.0), 0);
        // (The meter may have come once and say nothing now: here no second lies between two questions.)
        let came = load.came & Which::PROCESSOR_POWER.0 != 0;
        assert_eq!(load.absent & Which::PROCESSOR_POWER.0 != 0, !came);
        let mut none = Figures::default();
        load.fill(&mut none, Which::MEMORY, t + Duration::from_secs(10));
        assert!(none.memory.is_some() && none.processor.is_none() && none.processor_is == [None; 3] && none.card_is == [None; 3] && none.card.is_none());
        assert!(load.threads.is_none() && load.counters.1.is_none() && load.spent.is_none());
    }

    #[test]
    fn the_busiest_thread_is_of_one_processor() {
        let t = Instant::now();
        let at = |ms, ran: &[(u32, u64)]| Threads { ran: ran.iter().copied().collect(), asked: t + Duration::from_millis(ms) };
        let (before, after) = (at(0, &[(1, 100), (2, 5000), (3, 9)]), at(1000, &[(1, 8_800_100), (2, 1_005_000), (4, 9_999_999)]));
        assert_eq!(after.since(&before), Some(88.0));
        assert_eq!((before.since(&before), at(1000, &[]).since(&before)), (None, None));
    }
}
