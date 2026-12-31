//! What reaches the device: how much mixed sound was in store each time Windows asked, and on request what it was given.
//!
//! The engine mixes a step of 256 samples every 5.33 ms into a ring for each channel. A thread of its own waits for Windows and hands over what Windows
//! wants, 10 ms of it as a rule. If less is in store it hands over nothing for that channel, and that is a gap in the sound. So the least that was left
//! says how late a step may come, and nobody has to listen for it.
use std::cell::Cell;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::*};
use std::sync::mpsc::{SyncSender, sync_channel};
use std::time::Instant;

/// One channel's ring, as the engine keeps it: how many bytes of sound are in it is all that is asked.
#[repr(C)]
pub struct Channel {
    _0: [u32; 2],
    bytes: u32,
    _3: u32,
}

/// All that is handed over at a time: the engine's part for the output, whether that is lost.
type HandOver = unsafe extern "system" fn(usize, *mut u8);
/// How many channels, the first, which: its ring or none.
type Find = unsafe extern "system" fn(u32, usize, u32) -> *const Channel;
/// The rings of an output, where to, how many bytes, which channel.
type Take = unsafe extern "system" fn(usize, *mut u8, u32, u32);

pub static HAND_OVER: AtomicUsize = AtomicUsize::new(0);
pub static FIND: AtomicUsize = AtomicUsize::new(0);
pub static TAKE: AtomicUsize = AtomicUsize::new(0);

/// Where the rings of the first output are in the engine's part.
const RINGS: usize = 0x530;
/// Bytes of a millisecond of one channel: 48 samples of four.
const MILLISECOND: f64 = 192.0;

/// One time Windows asked.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
struct Asked {
    /// Channels looked for, and those that were given something.
    channels: u32,
    given: u32,
    /// The first output's rings.
    rings: usize,
    /// What the channel looked for last had in store, and the least that any had left (bytes).
    store: u32,
    left: Option<u32>,
}

thread_local! {
    static NOW: Cell<Asked> = const { Cell::new(Asked { channels: 0, given: 0, rings: 0, store: 0, left: None }) };
}

pub struct Tally {
    times: AtomicU64,
    /// Times a channel had too little and got nothing.
    dry: AtomicU64,
    /// The least that was left behind one (bytes; the largest number: nobody asked).
    least: AtomicU64,
    /// All that was left, for the mean.
    left: AtomicU64,
}

pub static TALLY: Tally = Tally::new();

impl Tally {
    const fn new() -> Tally {
        Tally { times: AtomicU64::new(0), dry: AtomicU64::new(0), least: AtomicU64::new(u64::MAX), left: AtomicU64::new(0) }
    }

    fn add(&self, asked: Asked) {
        if asked.channels == 0 {
            return;
        }
        self.times.fetch_add(1, Relaxed);
        let left = if asked.given < asked.channels {
            self.dry.fetch_add(1, Relaxed);
            0
        } else {
            u64::from(asked.left.unwrap_or(0))
        };
        self.least.fetch_min(left, Relaxed);
        self.left.fetch_add(left, Relaxed);
    }

    /// Since the last line.
    pub fn line(&self) -> String {
        let (times, dry) = (self.times.swap(0, Relaxed), self.dry.swap(0, Relaxed));
        let (least, left) = (self.least.swap(u64::MAX, Relaxed), self.left.swap(0, Relaxed));
        if times == 0 {
            return "the device asked for nothing".into();
        }
        format!(
            "the device asked {times} times, {dry} of them for more than there was; {:.1} ms were left in the mean, {:.1} at the least",
            left as f64 / times as f64 / MILLISECOND,
            least as f64 / MILLISECOND
        )
    }
}

/// # Safety
/// The engine's arguments. (So for all three.)
pub unsafe extern "system" fn hand_over(part: usize, lost: *mut u8) {
    NOW.set(Asked { rings: part + RINGS, ..Asked::default() });
    // SAFETY: the function this stands in for.
    unsafe { std::mem::transmute::<usize, HandOver>(HAND_OVER.load(Relaxed))(part, lost) };
    let asked = NOW.take();
    TALLY.add(asked);
    if let Some(tape) = TAPE.get() {
        tape.ends(asked);
    }
}

pub unsafe extern "system" fn find(count: u32, first: usize, which: u32) -> *const Channel {
    // SAFETY: as above; what it gives is the engine's, under the lock it holds now.
    unsafe {
        let channel = std::mem::transmute::<usize, Find>(FIND.load(Relaxed))(count, first, which);
        let mut now = NOW.get();
        (now.channels, now.store) = (now.channels + 1, channel.as_ref().map_or(0, |c| c.bytes));
        NOW.set(now);
        channel
    }
}

pub unsafe extern "system" fn take(rings: usize, to: *mut u8, bytes: u32, which: u32) {
    // SAFETY: as above.
    unsafe { std::mem::transmute::<usize, Take>(TAKE.load(Relaxed))(rings, to, bytes, which) };
    let mut now = NOW.get();
    let left = now.store.saturating_sub(bytes);
    (now.given, now.left) = (now.given + 1, Some(now.left.map_or(left, |l| l.min(left))));
    NOW.set(now);
    if rings == now.rings
        && let Some(tape) = TAPE.get()
    {
        // SAFETY: so many bytes were just written there.
        tape.takes(which, now.store, unsafe { std::slice::from_raw_parts(to, bytes as usize) });
    }
}

/// The first two channels of the first output, as they were handed over, in a file: for each time a head of 32 bytes ([`Block::head`]), then the
/// samples of the one, then those of the other. `scripts/viceh_sound_gaps.py` reads it.
struct Tape {
    since: Instant,
    to: SyncSender<Block>,
}

static TAPE: OnceLock<Tape> = OnceLock::new();
/// So many times are kept, ten minutes of them.
const LONGEST: u32 = 60_000;

#[derive(Clone, Default, Debug, PartialEq)]
struct Block {
    nanoseconds: u64,
    store: u32,
    channels: u32,
    given: u32,
    sound: [Vec<u8>; 2],
}

impl Block {
    fn head(&self) -> [u8; 32] {
        let mut head = [0; 32];
        head[..8].copy_from_slice(b"VHSOUND1");
        head[8..16].copy_from_slice(&self.nanoseconds.to_le_bytes());
        for (n, word) in [self.store, self.channels << 16 | self.given, self.sound[0].len() as u32, self.sound[1].len() as u32].into_iter().enumerate() {
            head[16 + 4 * n..20 + 4 * n].copy_from_slice(&word.to_le_bytes());
        }
        head
    }
}

thread_local! {
    static BLOCK: std::cell::RefCell<Block> = std::cell::RefCell::new(Block::default());
}

impl Tape {
    fn takes(&self, which: u32, store: u32, sound: &[u8]) {
        BLOCK.with_borrow_mut(|b| {
            if which == 0 {
                b.store = store;
            }
            if let Some(channel) = b.sound.get_mut(which as usize) {
                channel.extend_from_slice(sound);
            }
        });
    }

    fn ends(&self, asked: Asked) {
        let mut block = BLOCK.take();
        if asked.channels != 0 {
            (block.nanoseconds, block.channels, block.given) = (self.since.elapsed().as_nanos() as u64, asked.channels, asked.given);
            // (The device's thread waits for nobody: what the disk cannot take is missing in the file, and its times say so.)
            let _ = self.to.try_send(block);
        }
    }
}

/// From now on what is handed over goes into `sound-device.bin` in `folder`, too.
pub fn record(folder: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(folder)?;
    let mut file = BufWriter::with_capacity(1 << 20, File::create(folder.join("sound-device.bin"))?);
    let (to, blocks) = sync_channel::<Block>(1024);
    std::thread::Builder::new().name("sound: device file".into()).spawn(move || {
        for (n, block) in (0..LONGEST).zip(blocks) {
            let written = [&block.head()[..], &block.sound[0], &block.sound[1]].into_iter().try_for_each(|part| file.write_all(part));
            // (A game that is ended from outside leaves all but the last second.)
            if written.and_then(|()| if n % 100 == 99 { file.flush() } else { Ok(()) }).is_err() {
                return;
            }
        }
        let _ = file.flush();
    })?;
    let _ = TAPE.set(Tape { since: Instant::now(), to });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_left_and_what_was_missing_is_said_once() {
        let tally = Tally::new();
        assert_eq!(tally.line(), "the device asked for nothing");
        tally.add(Asked::default());
        assert_eq!(tally.line(), "the device asked for nothing", "an output that was lost is no gap");
        tally.add(Asked { channels: 2, given: 2, left: Some(1920), ..Asked::default() });
        tally.add(Asked { channels: 2, given: 2, left: Some(3840), ..Asked::default() });
        assert_eq!(tally.line(), "the device asked 2 times, 0 of them for more than there was; 15.0 ms were left in the mean, 10.0 at the least");
        tally.add(Asked { channels: 2, given: 1, left: Some(1920), ..Asked::default() });
        assert!(tally.line().contains("asked 1 times, 1 of them for more than there was; 0.0 ms"));
    }

    /// The engine's side: three channels with their stores, the last with too little.
    static STORES: [Channel; 3] = [store(2400), store(2304), store(1000)];

    const fn store(bytes: u32) -> Channel {
        Channel { _0: [0; 2], bytes, _3: 0 }
    }

    #[test]
    fn a_time_the_device_asks_is_followed_through_the_engines_three_functions() {
        unsafe extern "system" fn finds(_: u32, _: usize, which: u32) -> *const Channel {
            &STORES[which as usize]
        }
        unsafe extern "system" fn takes(_: usize, to: *mut u8, bytes: u32, which: u32) {
            // SAFETY: the test's own room.
            unsafe { to.write_bytes(which as u8 + 1, bytes as usize) };
        }
        unsafe extern "system" fn hands(part: usize, _: *mut u8) {
            let mut room = [0u8; 1920];
            for which in 0..3 {
                // SAFETY: as the engine calls them.
                unsafe {
                    if (*find(3, 0, which)).bytes > 1920 {
                        take(part + RINGS, room.as_mut_ptr(), 1920, which);
                        assert_eq!(room, [which as u8 + 1; 1920]);
                    }
                }
            }
            assert_eq!(NOW.get(), Asked { channels: 3, given: 2, rings: part + RINGS, store: 1000, left: Some(384) });
        }
        HAND_OVER.store(hands as *const () as usize, Relaxed);
        FIND.store(finds as *const () as usize, Relaxed);
        TAKE.store(takes as *const () as usize, Relaxed);
        TALLY.line();
        // SAFETY: stand-ins that touch nothing else.
        unsafe { hand_over(0x1000, std::ptr::null_mut()) };
        assert!(TALLY.line().contains("asked 1 times, 1 of them"));
        assert_eq!(NOW.get(), Asked::default());
    }

    #[test]
    fn a_block_says_how_long_its_channels_are() {
        let block = Block { nanoseconds: 5, store: 2400, channels: 8, given: 7, sound: [vec![1; 12], vec![2; 8]] };
        let head = block.head();
        let word = |at: usize| u32::from_le_bytes(head[at..at + 4].try_into().unwrap());
        assert_eq!((&head[..8], word(8), word(12)), (&b"VHSOUND1"[..], 5, 0));
        assert_eq!([16, 20, 24, 28].map(word), [2400, 8 << 16 | 7, 12, 8]);
    }
}
