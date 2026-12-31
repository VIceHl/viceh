//! Whether something in this process has a hand in what is read from files: a mod.
//!
//! Such a mod puts a function of its own where `kernelbase.dll` keeps the address of `NtReadFile`, through which every `ReadFile` goes, and may know a
//! read only as the engine asks for it. (After Darner's `mods/file_reads.rs`, by way of Hustler-ReCity c96902d; GPL-3.0-or-later.)
use std::sync::OnceLock;

use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows_sys::core::w;

/// Asked anew each time, for a mod may come late: it is one look at a word.
pub(super) fn changed() -> bool {
    static PLACES: OnceLock<Option<[usize; 2]>> = OnceLock::new();
    let places = PLACES.get_or_init(|| {
        // SAFETY: a plain question.
        let own = unsafe { GetProcAddress(GetModuleHandleW(w!("ntdll.dll")), c"NtReadFile".as_ptr().cast()) }?;
        Some([slot()? as usize, own as usize])
    });
    // SAFETY: a word of a library that stays loaded.
    places.is_some_and(|[slot, own]| unsafe { (slot as *const usize).read_volatile() } != own)
}

/// Where `kernelbase.dll` keeps the address of `NtReadFile`.
fn slot() -> Option<*mut usize> {
    // SAFETY: a library of Windows' that is loaded for good, whose headers and import table say what is in it.
    unsafe {
        let base = GetModuleHandleW(w!("kernelbase.dll")) as usize;
        if base == 0 {
            return None;
        }
        let word = |at: usize| ((base + at) as *const u32).read_unaligned() as usize;
        let text = |at: usize| std::ffi::CStr::from_ptr((base + at) as *const _).to_bytes();
        // (A 64-bit header's second directory; entries of five words: the names, two we do not need, the library's name, the addresses.)
        let mut entry = word(word(0x3C) + 0x90);
        while entry != 0 && word(entry + 12) != 0 {
            let (names, places) = (word(entry), word(entry + 16));
            if names != 0 && text(word(entry + 12)).eq_ignore_ascii_case(b"ntdll.dll") {
                for i in 0.. {
                    let name = ((base + names) as *const u64).add(i).read_unaligned();
                    if name == 0 {
                        break;
                    }
                    // (By name, not by number; the name stands behind two bytes.)
                    if name >> 63 == 0 && text(name as usize + 2) == b"NtReadFile" {
                        return Some(((base + places) as *mut usize).add(i));
                    }
                }
            }
            entry += 20;
        }
        None
    }
}

#[cfg(test)]
mod tests {
    /// Windows' own is there, and it is found. (What a mod puts there is another word by definition.)
    #[test]
    fn the_place_is_found_and_nobody_has_changed_it() {
        assert!(super::slot().is_some());
        assert!(!super::changed());
    }
}
