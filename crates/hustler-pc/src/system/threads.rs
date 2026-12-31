//! The game's threads and the process they run in (docs/PC_SYSTEM.md, "Threads").
//!
//! The engine lays its threads out for the console: each on one of fourteen processors, some of them far above the rest. Windows knows better
//! where they run on a PC, so its wishes for places are not passed on. What its arithmetic counts on is kept: numbers next to nothing are nothing.
use std::ffi::c_void;
use std::sync::OnceLock;

use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::Media::timeBeginPeriod;
use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
use windows_sys::Win32::System::Power::{ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, SetThreadExecutionState};
use windows_sys::Win32::System::SystemInformation::GROUP_AFFINITY;
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::WindowsAndMessaging::DisableProcessWindowsGhosting;
use windows_sys::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};

use super::imports::Ours;
use crate::engine::viceh_trial::{self, Trial};

pub(super) fn imports() -> Vec<Ours> {
    const THREADS: &str = "api-ms-win-core-processthreads-l1-1-0.dll";
    vec![
        (THREADS, "CreateThread", create as *const () as usize),
        (THREADS, "SetThreadPriority", priority as *const () as usize),
        ("api-ms-win-core-processthreads-l1-1-2.dll", "SetProcessPriorityBoost", boost as *const () as usize),
        ("api-ms-win-core-processtopology-l1-1-0.dll", "SetThreadGroupAffinity", place as *const () as usize),
    ]
}

/// What the library for films asks for besides. It keeps its threads on the console's first four processors, which on a PC are two cores that the
/// workers want as well. With `VICEH_FILM_THREADS=free` they run where Windows puts them, as the game's own do.
pub(super) fn of_films() -> Vec<Ours> {
    if std::env::var("VICEH_FILM_THREADS").as_deref() != Ok("free") {
        return Vec::new();
    }
    tracing::info!("threads: those of the library for films run on every processor");
    vec![("api-ms-win-core-processtopology-obsolete-l1-1-0.dll", "SetThreadAffinityMask", stay as *const () as usize)]
}

/// The thread stays where Windows puts it. The answer is where it was allowed to run, as Windows gives it; 0 would be a failure.
extern "system" fn stay(_thread: HANDLE, _wish: usize) -> usize {
    let (mut process, mut system) = (0, 0);
    // SAFETY: a plain question about this process.
    let known = unsafe { GetProcessAffinityMask(GetCurrentProcess(), &mut process, &mut system) } != 0;
    if known && process != 0 { process } else { usize::MAX }
}

/// What the process asks of Windows for as long as the game runs. On its first thread, before there is a window.
pub(super) fn process() {
    // SAFETY: plain settings of this process and this thread.
    unsafe {
        // The engine asks for its window's messages once a frame. While its first picture is held for the shaders there is none, and Windows would take the
        // game for dead: at a click it put a pale copy over the window and asked, again and again, whether to end it. (The engine has a watchdog itself.)
        DisableProcessWindowsGhosting();
        // It counts in the screen's own pixels.
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        // The engine paces itself with waits of a few milliseconds, which take up to sixteen unless one asks. And it is not slowed down when its
        // window is behind another. (Each by itself: older versions of Windows know only the first.)
        for what in [PROCESS_POWER_THROTTLING_EXECUTION_SPEED, PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION] {
            let never = PROCESS_POWER_THROTTLING_STATE { Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION, ControlMask: what, StateMask: 0 };
            let bytes = size_of_val(&never) as u32;
            SetProcessInformation(GetCurrentProcess(), ProcessPowerThrottling, (&raw const never).cast(), bytes);
        }
        timeBeginPeriod(1);
        // The screen stays on. (Somebody with a gamepad touches neither keys nor mouse.)
        SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED);
    }
    near_nothing_is_nothing();
}

/// On this thread numbers too small to be written in the usual way count as zero, as in every thread of the game's on the console.
fn near_nothing_is_nothing() {
    const RESULTS: u32 = 0x8000;
    const OPERANDS: u32 = 0x0040;
    let mut control = 0u32;
    // SAFETY: the thread's own control word for such arithmetic.
    unsafe {
        std::arch::asm!("stmxcsr [{}]", in(reg) &raw mut control, options(nostack));
        control |= RESULTS | OPERANDS;
        std::arch::asm!("ldmxcsr [{}]", in(reg) &raw const control, options(nostack));
    }
}

struct Begins {
    routine: LPTHREAD_START_ROUTINE,
    own: *mut c_void,
}

unsafe extern "system" fn begins(at: *mut c_void) -> u32 {
    // SAFETY: made by `create` for this thread alone.
    let Begins { routine, own } = *unsafe { Box::from_raw(at.cast::<Begins>()) };
    near_nothing_is_nothing();
    crate::engine::viceh_ranks::begins(own as usize);
    if viceh_trial::may_be_on(Trial::NoBoost) {
        // SAFETY: the calling thread's own.
        unsafe { SetThreadPriorityBoost(GetCurrentThread(), 1) };
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| tracing::info!("threads: Windows does not lift the engine's when they wake"));
    }
    // SAFETY: the engine's routine, with what it wants to have there.
    routine.map_or(0, |routine| unsafe { routine(own) })
}

unsafe extern "system" fn create(
    security: *const SECURITY_ATTRIBUTES,
    stack: usize,
    routine: LPTHREAD_START_ROUTINE,
    own: *mut c_void,
    flags: u32,
    number: *mut u32,
) -> HANDLE {
    let at = Box::into_raw(Box::new(Begins { routine, own }));
    // SAFETY: as the engine asked, with ours in front.
    unsafe {
        let thread = CreateThread(security, stack, Some(begins), at.cast(), flags, number);
        if thread.is_null() {
            drop(Box::from_raw(at));
        }
        thread
    }
}

/// How high a thread may stand where there are few processors: the engine's many threads far above the rest would leave the driver's none.
fn at_most(wish: i32, processors: usize) -> i32 {
    const FEW: usize = 12;
    if processors <= FEW && (THREAD_PRIORITY_ABOVE_NORMAL + 1..THREAD_PRIORITY_TIME_CRITICAL).contains(&wish) {
        THREAD_PRIORITY_ABOVE_NORMAL
    } else {
        wish
    }
}

extern "system" fn priority(thread: HANDLE, wish: i32) -> i32 {
    static PROCESSORS: OnceLock<usize> = OnceLock::new();
    let processors = *PROCESSORS.get_or_init(|| std::thread::available_parallelism().map_or(1, |n| n.get()));
    // SAFETY: the engine's thread.
    unsafe { SetThreadPriority(thread, at_most(wish, processors)) }
}

/// (Windows lifts a thread that was just woken a little. The console's games do without, and the engine asks for that. A worker that is lifted takes the
/// processor from a thread that records: the trial `no-boost` does as the engine asks, thread by thread.)
extern "system" fn boost(_process: HANDLE, _off: i32) -> i32 {
    1
}

/// The thread stays where Windows puts it.
extern "system" fn place(thread: HANDLE, _wish: *const GROUP_AFFINITY, before: *mut GROUP_AFFINITY) -> i32 {
    // SAFETY: the engine's thread, and its room for the answer.
    if before.is_null() { 1 } else { unsafe { GetThreadGroupAffinity(thread, before) } }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn control() -> u32 {
        let mut control = 0u32;
        // SAFETY: as above.
        unsafe { std::arch::asm!("stmxcsr [{}]", in(reg) &raw mut control, options(nostack)) };
        control & 0x8040
    }

    #[test]
    fn a_thread_of_the_games_begins_with_its_arithmetic() {
        unsafe extern "system" fn routine(own: *mut c_void) -> u32 {
            // SAFETY: the test's own number.
            unsafe { own.cast::<u32>().write(control()) };
            41
        }
        let mut seen = 0u32;
        // SAFETY: a thread that is waited for.
        unsafe {
            let thread = create(std::ptr::null(), 0, Some(routine), (&raw mut seen).cast(), 0, std::ptr::null_mut());
            assert!(!thread.is_null());
            WaitForSingleObject(thread, INFINITE);
            let mut code = 0;
            assert!(GetExitCodeThread(thread, &mut code) != 0 && code == 41);
        }
        assert_eq!((seen, control()), (0x8040, 0));
    }

    #[test]
    fn few_processors_hold_priorities_down() {
        let all = [-15, -1, 0, 1, 2, 15];
        assert_eq!(all.map(|wish| at_most(wish, 8)), [-15, -1, 0, 1, 1, 15]);
        assert_eq!(all.map(|wish| at_most(wish, 16)), all);
    }

    #[test]
    fn a_film_thread_is_told_where_it_was_and_stays() {
        // SAFETY: this thread, and room for the answer.
        unsafe {
            let (mut before, mut after): (GROUP_AFFINITY, GROUP_AFFINITY) = (std::mem::zeroed(), std::mem::zeroed());
            assert!(GetThreadGroupAffinity(GetCurrentThread(), &mut before) != 0);
            assert_ne!(stay(GetCurrentThread(), 1), 0);
            assert!(GetThreadGroupAffinity(GetCurrentThread(), &mut after) != 0);
            assert_eq!(before.Mask, after.Mask);
        }
    }

    #[test]
    fn places_are_asked_for_and_not_taken() {
        // SAFETY: this thread, and room for the answer.
        unsafe {
            let (mut now, mut before): (GROUP_AFFINITY, GROUP_AFFINITY) = (std::mem::zeroed(), std::mem::zeroed());
            let wish = GROUP_AFFINITY { Mask: 1, Group: 0, Reserved: [0; 3] };
            assert_eq!(place(GetCurrentThread(), &wish, &mut before), 1);
            assert!(GetThreadGroupAffinity(GetCurrentThread(), &mut now) != 0);
            assert!(before.Mask == now.Mask && now.Mask.count_ones() > 1);
        }
    }
}
