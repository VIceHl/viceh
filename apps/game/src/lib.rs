//! The library the game's PC program begins in (`hustler_pc::system::program`, docs/PC_SYSTEM.md): Windows starts the program, whose first
//! instruction jumps to [`hustler_start`].

/// Which build this file is of (`build.rs`), as `VODKA-BUILD-ID:<id>;` in it. (The linker leaves out what nobody reads.)
static BUILD_ID: &str = concat!("VODKA-BUILD-ID:", env!("VODKA_BUILD_ID"), ";");

/// Memory for our own code: every thread takes it from a store of its own, so the threads that record, read files and make pipelines do not wait for
/// each other. (The engine has its own ways; what it asks the C library for is Windows'.)
#[global_allocator]
static MEMORY: mimalloc::MiMalloc = mimalloc::MiMalloc;

unsafe extern "C" {
    // (Of the library the crate brings along, which has no name for it. The numbers are those of its version 3: look at them with every new one.)
    fn mi_option_set_default(option: i32, value: std::ffi::c_long);
    fn mi_option_set(option: i32, value: std::ffi::c_long);
    fn mi_manage_os_memory_ex(
        start: *mut std::ffi::c_void, bytes: usize, there: bool, stays: bool, empty: bool, node: i32, only_if_named: bool, id: *mut *mut std::ffi::c_void,
    ) -> bool;
}

/// The program's beginning: ours is set up on this thread, then it goes on at the game's own beginning, with the stack as Windows gave it.
///
/// # Safety
/// Only the program's first instruction may go here.
#[unsafe(no_mangle)]
#[unsafe(naked)]
pub unsafe extern "system" fn hustler_start() {
    core::arch::naked_asm!("sub rsp, 40", "call {begin}", "add rsp, 40", "jmp rax", begin = sym begin)
}

extern "system" fn begin() -> usize {
    /// After how many milliseconds memory given back goes back to Windows, and that a page of it only counts once it is used.
    const GOES_BACK_AFTER: i32 = 15;
    const ONLY_WHEN_USED: i32 = 40;
    /// How many KiB of addresses it takes at a time: the usual, and as few as it can do with.
    const AT_A_TIME: i32 = 23;
    const USUAL: std::ffi::c_long = 1 << 20;
    const FEW: std::ffi::c_long = 32 << 10;
    // SAFETY: two options that this version has, set before anything else is asked of it.
    unsafe {
        mi_option_set_default(GOES_BACK_AFTER, 200);
        mi_option_set_default(ONLY_WHEN_USED, 1);
        // (It fills what it has in the order it got it. So it begins with little, and goes on in the large pages, if there are any.)
        mi_option_set(AT_A_TIME, FEW);
    }
    std::hint::black_box(BUILD_ID);
    hustler_pc::start::begin(|large| {
        // SAFETY: new memory, all zeros, that stays as long as the process does; nobody else has it. And an option, as above.
        unsafe {
            mi_option_set(AT_A_TIME, USUAL);
            large.is_none_or(|(at, bytes)| mi_manage_os_memory_ex(at as *mut _, bytes, true, true, true, -1, false, std::ptr::null_mut()))
        }
    })
}
