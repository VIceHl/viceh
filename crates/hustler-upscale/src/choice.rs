//! Which upscaler makes the picture as large as the screen, and how large the game draws for it.
//!
//! What the player wants may change at any time. The game goes by it from its next frame reset on, which makes all of its pictures and its upscaler
//! anew: until then it is answered as before, or one part of it would have another size in mind than the next (`larp-gpu/src/dlss.rs`).
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};

/// Numbers as the option has them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Upscaler {
    /// The game's own.
    Own = 0,
    Fsr = 2,
    Xess = 3,
}

impl Upscaler {
    fn of(number: u32) -> Upscaler {
        match number {
            2 => Upscaler::Fsr,
            3 => Upscaler::Xess,
            _ => Upscaler::Own,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Upscaler::Own => "TAAU",
            Upscaler::Fsr => "FSR",
            Upscaler::Xess => "XeSS",
        }
    }
}

/// The part of the width and height that is drawn if nobody says: the older program's for the larger console, and for the smaller one.
const USUAL: [f32; 2] = [0.5, 2.0 / 3.0];
/// The game's filters work on squares of 16 pixels.
const SQUARE: f64 = 16.0;

static WANTED: AtomicU32 = AtomicU32::new(0);
/// Nought: the usual.
static PART: AtomicU32 = AtomicU32::new(0);
static SMALL_CONSOLE: AtomicBool = AtomicBool::new(false);
/// What the game was told: the part's bits, and the upscaler above them.
static TOLD: AtomicU64 = AtomicU64::new(0);
/// The places of the game's that this needs are ours.
static IN_PLACE: AtomicBool = AtomicBool::new(false);
static PICTURES: AtomicU32 = AtomicU32::new(0);

static READY: [OnceLock<Result<String, String>>; 2] = [const { OnceLock::new() }; 2];

/// The game's functions around its upscaler are ours, and `small`: it has the smaller console's settings.
pub fn begin(small: bool) {
    SMALL_CONSOLE.store(small, Relaxed);
    IN_PLACE.store(true, Relaxed);
    TOLD.store(asked(), Relaxed);
}

/// Loads an upscaler's library, the first time. What it is, or why there is none.
pub fn ready(upscaler: Upscaler) -> Result<String, String> {
    match upscaler {
        Upscaler::Own => Ok(String::new()),
        Upscaler::Fsr => READY[0].get_or_init(crate::fsr::prepare).clone(),
        Upscaler::Xess => READY[1].get_or_init(crate::xess::prepare).clone(),
    }
}

/// The library's version, as it calls itself.
pub fn version(upscaler: Upscaler) -> Option<String> {
    match upscaler {
        Upscaler::Own => None,
        Upscaler::Fsr => crate::fsr::version(),
        Upscaler::Xess => crate::xess::version(),
    }
}

/// The player's choice, by the option's number. None: the game's own.
pub fn want(upscaler: Option<u32>) {
    WANTED.store(upscaler.unwrap_or(0), Relaxed);
}

/// The part of the picture's width and height that is drawn.
pub fn want_part(part: Option<f32>) {
    PART.store(part.filter(|p| (0.2..=1.0).contains(p)).map_or(0, f32::to_bits), Relaxed);
}

/// How many pictures Intel's swap chain is to show for one of the game's. Before the window has its buffers.
pub fn want_xess_pictures(pictures: u32) {
    PICTURES.store(pictures, Relaxed);
}

pub(crate) fn xess_pictures() -> u32 {
    PICTURES.load(Relaxed)
}

/// The player has the game's own.
pub fn wants_own() -> bool {
    Upscaler::of(WANTED.load(Relaxed)) == Upscaler::Own
}

pub fn usual_part() -> f32 {
    USUAL[usize::from(SMALL_CONSOLE.load(Relaxed))]
}

fn asked() -> u64 {
    let upscaler = Upscaler::of(WANTED.load(Relaxed));
    if upscaler == Upscaler::Own || !IN_PLACE.load(Relaxed) || ready(upscaler).is_err() {
        // (A part nobody goes by is no reason for a reset.)
        return 0;
    }
    let part = match PART.load(Relaxed) {
        0 => usual_part().to_bits(),
        bits => bits,
    };
    (upscaler as u64) << 32 | u64::from(for_upscaler(upscaler, f32::from_bits(part)).to_bits())
}

/// XeSS has steps of its own, and between two of them its picture can fall apart: at 1488x832 for 2560x1440, which is 58% and AMD's "balanced", it
/// was covered with a grid, although the library says that it takes that size. Its own step there is a picture 1.7 times as large.
pub fn for_upscaler(upscaler: Upscaler, part: f32) -> f32 {
    if upscaler == Upscaler::Xess && (0.56..0.589).contains(&part) { 0.589 } else { part }
}

/// Whether the game has to make its pictures anew for what the player wants.
pub fn has_news() -> bool {
    IN_PLACE.load(Relaxed) && TOLD.load(Relaxed) != asked()
}

/// The game is about to make its pictures anew: from here on it is told what the player wants now.
pub fn taken() {
    let (now, before) = (asked(), TOLD.load(Relaxed));
    TOLD.store(now, Relaxed);
    if now != before {
        tracing::info!("upscaler: {} from now on, at {:.0}% of the width and height", Upscaler::of((now >> 32) as u32).name(), f32::from_bits(now as u32) * 100.0);
    }
}

/// The upscaler the game was told of.
pub fn now() -> Upscaler {
    Upscaler::of((TOLD.load(Relaxed) >> 32) as u32)
}

/// How large the game draws for a picture of this size.
pub fn drawn(picture: [i32; 2]) -> [i32; 2] {
    rounded(picture, f32::from_bits(TOLD.load(Relaxed) as u32))
}

/// Whole squares, at least one and no more than the picture has.
pub fn rounded(picture: [i32; 2], part: f32) -> [i32; 2] {
    picture.map(|n| {
        let squares = (f64::from(n) * f64::from(part) / SQUARE).round() as i32;
        squares.min(n / SQUARE as i32).max(1) * SQUARE as i32
    })
}
