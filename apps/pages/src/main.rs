//! viceh-lpages: hands one program memory in pages of 2 MiB.
//!
//! Windows gives such pages only to who has the right "Lock pages in memory". The game does not get it, nor does it run elevated: mods and libraries out
//! of folders anybody may write to run in it. This program has the right instead (SYSTEM has it by itself). It waits for one client on this PC, makes
//! one section for it, gives it a handle that can do nothing but map that section, and ends. What the client gets is memory, as it could have had
//! from Windows, only in larger pages.
//!
//! It takes one number and nothing else: no path, no name, no command. It has to lie where only administrators may write.
#![cfg(windows)]

use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Security::Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1};
use windows_sys::Win32::Security::*;
use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, FlushFileBuffers, PIPE_ACCESS_DUPLEX, ReadFile, WriteFile};
use windows_sys::Win32::System::LibraryLoader::{LOAD_LIBRARY_SEARCH_SYSTEM32, SetDefaultDllDirectories};
use windows_sys::Win32::System::Memory::*;
use windows_sys::Win32::System::Pipes::*;
use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_DUP_HANDLE};

/// What the client says: these four bytes, and how many MiB it wants (u32, little end first). It hears a handle of its own (u64), or nought.
const ASKS: [u8; 4] = *b"VPG1";
/// The same for memory that may also be run: the client puts its own program there.
const ASKS_TO_RUN: [u8; 4] = *b"VPX1";
const PIPE: &str = r"\\.\pipe\viceh-lpages";
/// SYSTEM and administrators have the pipe; who sits at this PC may read and write.
const WHO: &str = "D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;0x12019b;;;IU)";
/// No more than this, and so much stays free for everybody else.
const MOST: u64 = 4 << 30;
const FREE: u64 = 6 << 30;
/// So long somebody may come, and so long he may take to say what he wants.
const COMES: Duration = Duration::from_secs(180);
const SAYS: Duration = Duration::from_secs(5);

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn why(what: &str) -> String {
    // SAFETY: a plain question.
    format!("{what}: error {}", unsafe { GetLastError() })
}

/// How much of what is asked for there may be: whole pages, within the bounds.
fn granted(mib: u32, page: u64, free: u64) -> Option<u64> {
    if page == 0 {
        return None;
    }
    let bytes = (u64::from(mib) << 20).checked_next_multiple_of(page)?;
    (bytes > 0 && bytes <= MOST && free.checked_sub(bytes)? >= FREE).then_some(bytes)
}

/// How many MiB, and whether they may be run.
fn asked(said: [u8; 8]) -> Option<(u32, bool)> {
    let (tag, mib) = said.split_at(4);
    (tag == ASKS || tag == ASKS_TO_RUN).then(|| (u32::from_le_bytes([mib[0], mib[1], mib[2], mib[3]]), tag == ASKS_TO_RUN))
}

/// Turns the right on and every other one off for good.
fn only_this_right() -> Result<(), String> {
    // SAFETY: this process' own token, and structures that live through the calls.
    unsafe {
        let mut token = null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut token) == 0 {
            return Err(why("its token"));
        }
        let mut lock = LUID::default();
        if LookupPrivilegeValueW(null(), wide("SeLockMemoryPrivilege").as_ptr(), &mut lock) == 0 {
            return Err(why("the right"));
        }
        let mut words = vec![0u64; 512];
        let mut bytes = 0;
        if GetTokenInformation(token, TokenPrivileges, words.as_mut_ptr().cast(), (words.len() * 8) as u32, &mut bytes) == 0 {
            return Err(why("its rights"));
        }
        let all = words.as_mut_ptr().cast::<TOKEN_PRIVILEGES>();
        let first = (&raw mut (*all).Privileges).cast::<LUID_AND_ATTRIBUTES>();
        let mut has = false;
        for i in 0..(*all).PrivilegeCount as usize {
            let one = &mut *first.add(i);
            let is = (one.Luid.LowPart, one.Luid.HighPart) == (lock.LowPart, lock.HighPart);
            one.Attributes = if is { SE_PRIVILEGE_ENABLED } else { SE_PRIVILEGE_REMOVED };
            has |= is;
        }
        let done = AdjustTokenPrivileges(token, 0, all, 0, null_mut(), null_mut()) != 0;
        CloseHandle(token);
        if !has {
            return Err("it has no right to lock pages in memory".into());
        }
        if done { Ok(()) } else { Err(why("its rights")) }
    }
}

/// Reads or writes all of `bytes` bytes with a pipe that never blocks, until `until`.
fn whole(mut step: impl FnMut(usize) -> Option<usize>, bytes: usize, until: Instant) -> bool {
    let mut done = 0;
    while done < bytes {
        match step(done) {
            Some(0) | None if Instant::now() >= until => return false,
            Some(n) if n > 0 => done += n,
            Some(_) => std::thread::sleep(Duration::from_millis(5)),
            None => return false,
        }
    }
    true
}

fn serve() -> Result<String, String> {
    only_this_right()?;
    // SAFETY (all of it): handles of ours, checked before they are used, and buffers that live through the calls. The process ends behind this, and
    // every handle with it.
    unsafe {
        let mut descriptor = null_mut();
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(wide(WHO).as_ptr(), SDDL_REVISION_1, &mut descriptor, null_mut()) == 0 {
            return Err(why("who may come"));
        }
        let security = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: descriptor, bInheritHandle: 0 };
        // (The first of its name, or none: nobody else has put one there before.)
        let pipe = CreateNamedPipeW(
            wide(PIPE).as_ptr(),
            PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_NOWAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            64,
            64,
            0,
            &security,
        );
        if pipe == INVALID_HANDLE_VALUE {
            return Err(why("the pipe"));
        }
        let until = Instant::now() + COMES;
        while ConnectNamedPipe(pipe, null_mut()) == 0 {
            match GetLastError() {
                ERROR_PIPE_CONNECTED => break,
                ERROR_PIPE_LISTENING if Instant::now() < until => std::thread::sleep(Duration::from_millis(20)),
                ERROR_PIPE_LISTENING => return Ok("nobody came".into()),
                _ => return Err(why("somebody who comes")),
            }
        }
        let until = Instant::now() + SAYS;
        let mut said = [0u8; 8];
        let heard = whole(
            |at| {
                let mut n = 0;
                let ok = ReadFile(pipe, said.as_mut_ptr().add(at), (8 - at) as u32, &mut n, null_mut()) != 0;
                if ok || GetLastError() == ERROR_NO_DATA { Some(n as usize) } else { None }
            },
            8,
            until,
        );
        let (mib, runs) = asked(said).filter(|_| heard).ok_or("somebody came who did not say what this is for")?;
        let mut memory = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        GlobalMemoryStatusEx(&mut memory);
        let bytes = granted(mib, GetLargePageMinimum() as u64, memory.ullAvailPhys);
        let given = bytes.ok_or(format!("{mib} MiB are too many, {} are free", memory.ullAvailPhys >> 20)).and_then(|bytes| give(pipe, bytes, runs));
        let answer = given.as_ref().map_or(0, |&(handle, _)| handle).to_le_bytes();
        let mut n = 0;
        if WriteFile(pipe, answer.as_ptr(), 8, &mut n, null_mut()) == 0 || n != 8 {
            return Err(why("the answer"));
        }
        FlushFileBuffers(pipe);
        given.map(|(_, who)| format!("{} MiB for process {who}", bytes.unwrap_or(0) >> 20))
    }
}

/// Makes the section and gives the client a handle: that, as he knows it, and who he is.
unsafe fn give(pipe: HANDLE, bytes: u64, runs: bool) -> Result<(u64, u32), String> {
    let map = SECTION_QUERY | SECTION_MAP_READ | SECTION_MAP_WRITE | if runs { SECTION_MAP_EXECUTE } else { 0 };
    let how = if runs { PAGE_EXECUTE_READWRITE } else { PAGE_READWRITE };
    // SAFETY: the caller's pipe with a client, who lives as long as he waits for the answer.
    unsafe {
        let mut who = 0;
        if GetNamedPipeClientProcessId(pipe, &mut who) == 0 {
            return Err(why("who came"));
        }
        let client = OpenProcess(PROCESS_DUP_HANDLE, 0, who);
        if client.is_null() {
            return Err(why("the client"));
        }
        // viceh-lpages: the L stands for "large", mostly... No larping with the user's administrator rights.
        let section = CreateFileMappingW(INVALID_HANDLE_VALUE, null(), how | SEC_COMMIT | SEC_LARGE_PAGES, (bytes >> 32) as u32, bytes as u32, null());
        if section.is_null() {
            return Err(why("memory in large pages"));
        }
        let mut theirs = null_mut();
        if DuplicateHandle(GetCurrentProcess(), section, client, &mut theirs, map, 0, 0) == 0 {
            return Err(why("handing it over"));
        }
        Ok((theirs as u64, who))
    }
}

fn main() {
    // SAFETY: a plain setting of this process.
    unsafe { SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32) };
    // (Somebody who comes and then hears nothing out does not keep it here.)
    std::thread::spawn(|| {
        std::thread::sleep(COMES + 2 * SAYS);
        std::process::exit(2);
    });
    match serve() {
        Ok(what) => println!("viceh-lpages: {what}"),
        Err(why) => {
            eprintln!("viceh-lpages: {why}");
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_is_a_bound_and_the_rest_of_the_pc_keeps_its_memory() {
        const PAGE: u64 = 2 << 20;
        assert_eq!(granted(1024, PAGE, 20 << 30), Some(1 << 30));
        assert_eq!(granted(3, PAGE, 20 << 30), Some(4 << 20));
        assert_eq!(granted(4096, PAGE, 20 << 30), Some(4 << 30));
        for (mib, page, free) in [(4097, PAGE, 20 << 30), (0, PAGE, 20 << 30), (u32::MAX, PAGE, u64::MAX), (1024, PAGE, FREE), (1024, 0, 20 << 30)] {
            assert_eq!(granted(mib, page, free), None, "{mib} {page} {free}");
        }
    }

    #[test]
    fn who_says_something_else_gets_nothing() {
        assert_eq!(asked(*b"VPG1\x00\x04\x00\x00"), Some((1024, false)));
        assert_eq!(asked(*b"VPX1\x02\x00\x00\x00"), Some((2, true)));
        assert_eq!(asked(*b"GET / HT"), None);
        assert_eq!(asked([0; 8]), None);
    }
}
