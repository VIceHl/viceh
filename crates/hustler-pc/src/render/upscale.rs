//! FSR and XeSS in the place of the game's own upscaler (`crates/hustler-upscale`).
//!
//! The game has two ways to make its picture as large as the screen: an upscaler of its own, and AMD's FidelityFX, which it takes on the smaller console.
//! For the second it calls four functions of a library, with all that such an upscaler wants to know. Those are ours, and so is the game's choice
//! between the two and the size it draws at. What it calls for is recorded by AMD's or Intel's library for the PC, in a list of ours by itself
//! ([`Recorder::aside`]), where the call stands.
use std::any::Any;
use std::ffi::c_void;
use std::sync::atomic::{AtomicUsize, Ordering::*};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use hustler_upscale::call::{Dispatch, NAMED, OUTCOME};
use hustler_upscale::choice::{self, Upscaler};
use hustler_upscale::inputs::{self, Camera};
use windows::Win32::Graphics::Direct3D12::*;
use windows::core::Interface;

use super::recorder::{Lists, Recorder};
use super::textures::Tex;
use crate::engine;
use crate::title::get;

/// What the game imports of the library.
pub(crate) fn imports() -> Vec<(&'static str, &'static str, usize)> {
    vec![
        (LIBRARY, "ffxCreateContext", hustler_upscale::call::create as *const () as usize),
        (LIBRARY, "ffxDestroyContext", hustler_upscale::call::destroy as *const () as usize),
        (LIBRARY, "ffxQuery", hustler_upscale::call::query as *const () as usize),
        (LIBRARY, "ffxDispatch", dispatch as *const () as usize),
    ]
}
pub(crate) const LIBRARY: &str = "amd_fidelityfx_loader_xbox.dll";

extern "system" fn dispatch(context: *mut *mut c_void, description: *const u8) -> u32 {
    // SAFETY: the game's own call.
    match unsafe { Dispatch::of(context, description) } {
        Ok(d) => super::hooks::upscale(d),
        Err(code) => code,
    }
}

static BASE: AtomicUsize = AtomicUsize::new(0);
static DRAWN: AtomicUsize = AtomicUsize::new(0);
static ANEW: AtomicUsize = AtomicUsize::new(0);
static BEGINS: AtomicUsize = AtomicUsize::new(0);

/// In place of the size the game draws at for this upscaler.
extern "system" fn drawn(object: usize, width: *mut i32, height: *mut i32, out_width: i32, out_height: i32) -> i32 {
    // SAFETY: the function whose place this took, with its own arguments, two of which are places for the answer.
    unsafe {
        let game: extern "system" fn(usize, *mut i32, *mut i32, i32, i32) -> i32 = std::mem::transmute(DRAWN.load(Acquire));
        let result = game(object, width, height, out_width, out_height);
        if choice::now() == Upscaler::Own {
            return result;
        }
        let [w, h] = choice::drawn([out_width, out_height]);
        width.write(w);
        height.write(h);
        h
    }
}

/// The game makes its pictures anew: its first step sets their sizes, and what the player wants counts from there on.
extern "system" fn anew() {
    choice::taken();
    inputs::cut();
    // SAFETY: the function whose place this took.
    let game: extern "system" fn() = unsafe { std::mem::transmute(ANEW.load(Acquire)) };
    game();
}

/// The thread that draws begins a frame. Only here it may be asked to make everything anew: it looks for that twice as a frame ends, and one that is found
/// the second time overtakes the thread that already works on the next frame (`larp-gpu/src/dlss.rs`).
extern "system" fn begins(token: u64) -> u64 {
    if let Some(c) = camera() {
        // (The fourth row: where it is in the world.)
        let [x, y, z, _] = c.matrix[3];
        engine::viceh_ring::camera([x, y, z]);
        super::viceh_seen::begins(&c.matrix);
    }
    if choice::has_news()
        && let Ok(places) = engine::places()
        && let Some(mode) = &places.upscaler_mode
    {
        // SAFETY: a byte of the game's, which its own settings set to 1 for this.
        unsafe { ((BASE.load(Acquire) + mode.reset_request) as *mut u8).write_volatile(1) };
    }
    // SAFETY: the function whose place this took, with its own argument.
    let game: extern "system" fn(u64) -> u64 = unsafe { std::mem::transmute(BEGINS.load(Acquire)) };
    game(token)
}

/// Whether the game takes the way that calls the library, if `picked` is what it chose: 7 is that way, 6 its own upscaler.
pub(crate) fn way(picked: u32) -> u32 {
    let ours = choice::now() != Upscaler::Own;
    // (A bit of what the game found out about itself: the way is there at all.)
    let there = || {
        let caps = engine::places().ok().and_then(|p| p.upscaler_mode.as_ref()).map(|m| BASE.load(Acquire) + m.caps);
        // SAFETY: a byte of the game's.
        caps.is_some_and(|at| unsafe { (at as *const u8).read_volatile() } & 0x40 != 0)
    };
    match picked {
        6 if ours && there() => 7,
        7 if !ours => 6,
        other => other,
    }
}

/// The camera of the frame the calling thread records, as the game's last steps of a frame pick it.
fn camera() -> Option<Camera> {
    let v = engine::places().ok()?.viewports.as_ref()?;
    let (base, block) = (BASE.load(Acquire), engine::thread_block());
    if block == 0 {
        return None;
    }
    // SAFETY: the thread's own block of the game's; the game's variables; a record of its table.
    unsafe {
        let flags: u32 = get(block + v.thread_flags);
        let which: i32 = get(base + v.index[usize::from(flags & v.thread_mask != 0)]);
        if !(0..16).contains(&which) {
            return None;
        }
        let record = base + v.table + which as usize * v.record;
        let [near, far, degrees, aspect]: [f32; 4] = get(record + v.perspective);
        Some(Camera { matrix: get(record + v.camera), near, far, degrees, aspect })
    }
}

/// Puts ours in place. An error: the game keeps its own upscaler, and that is all.
///
/// # Safety
/// As for [`super::start::install`].
pub(super) unsafe fn install(base: usize, device: &ID3D12Device) -> Result<(), String> {
    hustler_upscale::begin(device);
    BASE.store(base, Release);
    let places = engine::places()?;
    let mode = places.upscaler_mode.as_ref().ok_or("the choice of the upscaler is not in the table for this build")?;
    let begin = places.post_frame_token.as_ref().ok_or("the beginning of a frame is not in the table for this build")?;
    let ours = [
        (&mode.render_size, drawn as *const () as usize, &DRAWN),
        (&mode.reset_sizes, anew as *const () as usize, &ANEW),
        (begin, begins as *const () as usize, &BEGINS),
    ];
    for (f, ours, before) in ours {
        // SAFETY: by contract; the bytes are compared.
        unsafe { larp_loader::detour(base + f.rva, f.entry, f.rip_relative, ours, before) }.map_err(|e| format!("the upscaler's place at +{:#x}: {e}", f.rva))?;
    }
    inputs::camera_from(camera);
    let small = std::env::var("LARP_CONSOLE").is_ok_and(|v| v.trim().eq_ignore_ascii_case("series-s"));
    choice::begin(small);
    for upscaler in [Upscaler::Fsr, Upscaler::Xess] {
        match choice::ready(upscaler) {
            Ok(what) => tracing::info!("upscaler: {what}"),
            Err(why) => tracing::info!("upscaler: no {}: {why}", upscaler.name()),
        }
    }
    // (What was asked for before the libraries were there.)
    choice::taken();
    Ok(())
}

/// What the card needs until it is through with the lists begun before a time.
static HELD: Mutex<Vec<(Instant, Vec<Box<dyn Any + Send>>)>> = Mutex::new(Vec::new());

/// A frame is over.
pub(super) fn frame(lists: &dyn Lists) {
    let gone: Vec<_> = {
        let mut held = HELD.lock().unwrap_or_else(PoisonError::into_inner);
        let through = held.iter().take_while(|(when, _)| lists.through(*when)).count();
        held.drain(..through).collect()
    };
    // (Not under the lock: a library may take its time to give something back.)
    drop(gone);
}

impl Recorder {
    /// Records what the game asks its upscaler for.
    ///
    /// # Safety
    /// See [`Recorder::begin`]; the call is still going on.
    pub(super) unsafe fn upscale(&mut self, d: Dispatch) -> u32 {
        const FAILED: u32 = 1;
        // SAFETY: the caller's.
        unsafe { self.barriers() };
        let r = self.renderer();
        let named: [Option<Arc<Tex>>; NAMED] = std::array::from_fn(|i| if d.named[i] == 0 { None } else { r.texture(d.named[i], true) });
        // (Colour, depth and motion; exposure and the masks may be missing.)
        if [0, 1, 2, OUTCOME].iter().any(|&i| named[i].is_none()) {
            r.why("the upscaler is given a texture that nothing was drawn into");
            return FAILED;
        }
        let mut all: Vec<Arc<Tex>> = Vec::new();
        for tex in named.iter().flatten() {
            if !all.iter().any(|t| Arc::ptr_eq(t, tex)) {
                all.push(tex.clone());
            }
        }
        let outcome = named[OUTCOME].clone();
        let pairs: Vec<(usize, ID3D12Resource)> = named.iter().zip(d.named).filter_map(|(t, object)| Some((object, t.as_ref()?.resource.clone()))).collect();
        let mut code = FAILED;
        let mut held = Vec::new();
        let done = |list: &ID3D12GraphicsCommandList7, number: u64| {
            let used = |t: &Arc<Tex>| {
                if outcome.as_ref().is_some_and(|o| Arc::ptr_eq(o, t)) { D3D12_RESOURCE_STATE_UNORDERED_ACCESS } else { D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE }
            };
            let Ok(plain) = list.cast::<ID3D12GraphicsCommandList>() else { return };
            const HOME: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_COMMON;
            // SAFETY: an open list; the textures lie at home and are kept with it ([`Self::aside`]).
            unsafe {
                let there: Vec<_> = all.iter().map(|t| transition(&t.resource, HOME, used(t))).collect();
                plain.ResourceBarrier(&there);
                (code, held) = d.record(plain.clone(), pairs, number);
                let back: Vec<_> = all.iter().map(|t| transition(&t.resource, used(t), HOME)).collect();
                plain.ResourceBarrier(&back);
            }
        };
        // SAFETY: the caller's.
        if !unsafe { self.aside_numbered(&all, done) } {
            return FAILED;
        }
        if !held.is_empty() {
            HELD.lock().unwrap_or_else(PoisonError::into_inner).push((Instant::now(), held));
        }
        code
    }
}

/// A texture's change of state, as Direct3D had it before there were layouts: the libraries know no other.
pub(super) fn transition(texture: &ID3D12Resource, before: D3D12_RESOURCE_STATES, after: D3D12_RESOURCE_STATES) -> D3D12_RESOURCE_BARRIER {
    D3D12_RESOURCE_BARRIER {
        Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
        Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
        Anonymous: D3D12_RESOURCE_BARRIER_0 {
            Transition: std::mem::ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                // SAFETY: a borrowed pointer that the barrier never releases.
                pResource: unsafe { std::mem::transmute_copy(texture) },
                Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                StateBefore: before,
                StateAfter: after,
            }),
        },
    }
}
