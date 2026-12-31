//! viceh-late: who changes the program after it has moved into large pages ([`super::viceh_image`]).
//!
//! Mods write to the engine's code whenever they like: they ask Windows to make a few bytes writable, write, and have it as it was again. Windows refuses
//! that for a view of large pages. So its two functions for it ask us first, once the program has moved. What is not the program's goes on to Windows as
//! before, by the same call theirs make.
//!
//! And they look for places in it: they ask Windows what lies where, and go by where the allocation begins and that it is a program's. So the answer to that
//! is the one there was before it moved ([`super::viceh_image::described`]).
use std::ffi::c_void;
use std::sync::OnceLock;

use windows_sys::Win32::Foundation::{ERROR_INVALID_ADDRESS, HANDLE, SetLastError};
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows_sys::Win32::System::Memory::MEMORY_BASIC_INFORMATION;
use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetCurrentProcessId, GetProcessId};
use windows_sys::core::w;

type Protects = unsafe extern "system" fn(HANDLE, *mut *mut c_void, *mut usize, u32, *mut u32) -> i32;
type Asks = unsafe extern "system" fn(HANDLE, *const c_void, i32, *mut c_void, usize, *mut usize) -> i32;
type ErrorOf = unsafe extern "system" fn(i32) -> u32;
/// Windows' own call, and what its answer is as an error.
static WINDOWS: OnceLock<(Protects, Asks, ErrorOf)> = OnceLock::new();

unsafe extern "system" fn asks(at: *const c_void, what: *mut MEMORY_BASIC_INFORMATION, bytes: usize) -> usize {
    // SAFETY: the caller's.
    unsafe { asks_of(GetCurrentProcess(), at, what, bytes) }
}

unsafe extern "system" fn asks_of(process: HANDLE, at: *const c_void, what: *mut MEMORY_BASIC_INFORMATION, bytes: usize) -> usize {
    let Some(&(_, windows, error_of)) = WINDOWS.get() else { return 0 };
    let mut told = 0;
    // SAFETY: what the caller gives goes on as it is; what comes back whole is his structure, filled in.
    unsafe {
        let status = windows(process, at, 0, what.cast(), bytes, &mut told);
        if status < 0 {
            SetLastError(error_of(status));
            return 0;
        }
        if told == size_of::<MEMORY_BASIC_INFORMATION>() && (process == GetCurrentProcess() || GetProcessId(process) == GetCurrentProcessId()) {
            super::viceh_image::described(at as usize, &mut *what);
        }
    }
    told
}

unsafe extern "system" fn protects(at: *mut c_void, bytes: usize, new: u32, old: *mut u32) -> i32 {
    // SAFETY: the caller's.
    unsafe { protects_of(GetCurrentProcess(), at, bytes, new, old) }
}

unsafe extern "system" fn protects_of(process: HANDLE, at: *mut c_void, bytes: usize, new: u32, old: *mut u32) -> i32 {
    let Some(&(windows, _, error_of)) = WINDOWS.get() else { return 0 };
    // SAFETY: what the caller gives goes on as it is; `old` is his, and Windows wants one too.
    unsafe {
        let own = process == GetCurrentProcess() || GetProcessId(process) == GetCurrentProcessId();
        if own && !old.is_null() && let Some(answer) = super::viceh_image::allowed(at as usize, bytes, new) {
            return match answer {
                Some(before) => {
                    old.write(before);
                    1
                }
                None => {
                    SetLastError(ERROR_INVALID_ADDRESS);
                    0
                }
            };
        }
        let (mut from, mut size) = (at, bytes);
        let status = windows(process, &mut from, &mut size, new, old);
        if status < 0 {
            SetLastError(error_of(status));
        }
        i32::from(status >= 0)
    }
}

/// Has Windows' functions for it ask us first.
pub(super) fn install() -> Result<(), String> {
    // SAFETY: libraries every process has, functions of theirs with these signatures, and ours take what they take and do what they do.
    unsafe {
        let (low, base) = (GetModuleHandleW(w!("ntdll.dll")), GetModuleHandleW(w!("kernelbase.dll")));
        let find = |library, name: &std::ffi::CStr| GetProcAddress(library, name.as_ptr().cast()).map(|f| f as usize).ok_or(format!("Windows has no {name:?}"));
        let windows = std::mem::transmute::<usize, Protects>(find(low, c"NtProtectVirtualMemory")?);
        let error_of = std::mem::transmute::<usize, ErrorOf>(find(low, c"RtlNtStatusToDosError")?);
        let queries = std::mem::transmute::<usize, Asks>(find(low, c"NtQueryVirtualMemory")?);
        let _ = WINDOWS.set((windows, queries, error_of));
        let all = [
            (c"VirtualProtect", protects as *const () as usize),
            (c"VirtualProtectEx", protects_of as *const () as usize),
            (c"VirtualQuery", asks as *const () as usize),
            (c"VirtualQueryEx", asks_of as *const () as usize),
        ];
        for (name, ours) in all {
            let at = find(base, name)?;
            let entry = (at as *const [u8; 5]).read_unaligned();
            if entry[0] == 0xE9 || entry[0] == 0xFF {
                return Err(format!("somebody else has {name:?}"));
            }
            larp_loader::replace(at, &entry, ours).map_err(|e| format!("{name:?}: {e}"))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::Foundation::GetLastError;
    use windows_sys::Win32::System::Memory::*;

    /// (For all tests that run beside it as well.)
    #[test]
    fn what_is_not_the_programs_goes_to_windows() {
        install().unwrap();
        // SAFETY: memory of this test's.
        unsafe {
            let at = VirtualAlloc(std::ptr::null(), 8192, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
            let mut what: MEMORY_BASIC_INFORMATION = std::mem::zeroed();
            assert_eq!(VirtualQuery(at.byte_add(5000), &mut what, size_of_val(&what)), 48);
            assert_eq!((what.BaseAddress, what.AllocationBase, what.RegionSize, what.Type), (at.byte_add(4096), at, 4096, MEM_PRIVATE));
            assert_eq!((VirtualQueryEx(GetCurrentProcess(), at, &mut what, 48), what.RegionSize), (48, 8192));
            assert_eq!((VirtualQuery(at, &mut what, 8), GetLastError()), (0, 24), "too little room for the answer");
            let mut old = 0;
            assert_eq!((VirtualProtect(at, 4096, PAGE_READONLY, &mut old), old), (1, PAGE_READWRITE));
            assert_eq!((VirtualProtectEx(GetCurrentProcess(), at, 8192, PAGE_EXECUTE_READ, &mut old), old), (1, PAGE_READONLY));
            assert_eq!((VirtualProtect(at, 4096, PAGE_READWRITE, &mut old), old), (1, PAGE_EXECUTE_READ));
            at.cast::<u8>().write(1);
            VirtualFree(at, 0, MEM_RELEASE);
            assert_eq!((VirtualProtect(at, 4096, PAGE_READWRITE, &mut old), GetLastError()), (0, ERROR_INVALID_ADDRESS));
        }
    }
}
