//! What frames between frames are made from: a frame's depth, its motion and its camera, as the game gives them to its upscaler.
//!
//! The game writes into those textures again before the frame is shown, so they are copied where the upscaler's call stands. It records the next frame
//! while this one still waits for its present: a frame's copies are known by the list they were made in, and count from the moment that list goes to the
//! card, on the thread that also presents (`larp-gpu/src/dlssfg.rs`).
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use windows::Win32::Graphics::Direct3D12::*;

use crate::dlssfg::{Dispatched, XefgInputs};
use crate::host::HostList;

/// So the copies lie between the lists that use them.
pub(crate) const REST: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;
/// Pairs of copies: of the frame on the screen, those on their way, and the one that is recorded.
const MOST: usize = 5;

/// The camera of a frame as the game keeps it: rows for right, up, back and where it is.
#[derive(Clone, Copy, Debug)]
pub struct Camera {
    pub matrix: [[f32; 4]; 4],
    pub near: f32,
    pub far: f32,
    /// How much it sees from top to bottom, in degrees.
    pub degrees: f32,
    pub aspect: f32,
}

static CAMERA: OnceLock<fn() -> Option<Camera>> = OnceLock::new();

/// Who knows the camera of the frame that the calling thread records.
pub fn camera_from(ask: fn() -> Option<Camera>) {
    let _ = CAMERA.set(ask);
}

static WANTED: AtomicBool = AtomicBool::new(false);

/// Whether anybody makes frames between frames.
pub fn want(on: bool) {
    if WANTED.swap(on, Relaxed) != on && !on {
        cut();
        all().copies.clear();
    }
}

pub(crate) struct Copies {
    pub(crate) depth: ID3D12Resource,
    pub(crate) vectors: ID3D12Resource,
    made_for: [D3D12_RESOURCE_DESC; 2],
}

// SAFETY: textures, which any thread may use.
unsafe impl Send for Copies {}
// SAFETY: as above.
unsafe impl Sync for Copies {}

pub(crate) struct Inputs {
    pub(crate) copies: Arc<Copies>,
    pub(crate) render: [u32; 2],
    pub(crate) vectors_size: [u32; 2],
    pub(crate) vectors_scale: [f32; 2],
    pub(crate) jitter: [f32; 2],
    pub(crate) reset: bool,
    pub(crate) planes: [f32; 2],
    pub(crate) angle: f32,
    pub(crate) depth_inverted: bool,
    pub(crate) vectors_jittered: bool,
    pub(crate) vectors_at_output: bool,
    pub(crate) view: Option<View>,
}

#[derive(Default)]
struct All {
    copies: Vec<Arc<Copies>>,
    /// By the number of the list they are recorded in; none: that frame had no upscaler that worked.
    recorded: Vec<(u64, Option<Inputs>)>,
    sent: Option<Option<Inputs>>,
    /// Something is missing between the last frame that was taken and the next.
    cut: bool,
}

static ALL: Mutex<Option<All>> = Mutex::new(None);
/// The list that is recorded into now is told to [`gather`] by its thread.
static NUMBER: AtomicU64 = AtomicU64::new(0);

struct Held(MutexGuard<'static, Option<All>>);
impl std::ops::Deref for Held {
    type Target = All;
    fn deref(&self) -> &All {
        self.0.as_ref().expect("made in `all`")
    }
}
impl std::ops::DerefMut for Held {
    fn deref_mut(&mut self) -> &mut All {
        self.0.as_mut().expect("made in `all`")
    }
}

fn all() -> Held {
    let mut all = ALL.lock().unwrap_or_else(PoisonError::into_inner);
    all.get_or_insert_with(All::default);
    Held(all)
}

pub(crate) fn recording(number: u64) {
    NUMBER.store(number, Relaxed);
}

/// Nothing from before is a neighbour of what comes.
pub fn cut() {
    let mut all = all();
    all.recorded.clear();
    all.sent = None;
    all.cut = true;
}

fn note(what: Option<Inputs>) {
    let number = NUMBER.load(Relaxed);
    let mut all = all();
    all.recorded.retain(|(n, _)| *n != number);
    // (A list that never went leaves its entry behind.)
    if all.recorded.len() > 2 * MOST {
        all.recorded.remove(0);
    }
    all.recorded.push((number, what));
}

pub(crate) fn missed() {
    if WANTED.load(Relaxed) {
        note(None);
    }
}

fn like(texture: &ID3D12Resource) -> D3D12_RESOURCE_DESC {
    // SAFETY: a plain question.
    let mut desc = unsafe { texture.GetDesc() };
    desc.Alignment = 0;
    desc.Flags &= D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL;
    desc
}

fn made(desc: &D3D12_RESOURCE_DESC) -> Option<ID3D12Resource> {
    let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
    let mut texture = None;
    // SAFETY: a plain creation.
    let done = unsafe { crate::host::host()?.device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, desc, REST, None, &mut texture) };
    if let Err(e) = done {
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Relaxed) {
            tracing::warn!("frames between frames: no memory for a copy of {}x{}: {e}", desc.Width, desc.Height);
        }
    }
    texture
}

fn copies_for(depth: &ID3D12Resource, vectors: &ID3D12Resource) -> Option<Arc<Copies>> {
    let wanted = [like(depth), like(vectors)];
    let mut all = all();
    let free = |c: &Arc<Copies>| Arc::strong_count(c) == 1;
    if let Some(c) = all.copies.iter().find(|c| free(c) && c.made_for == wanted) {
        return Some(c.clone());
    }
    all.copies.retain(|c| !free(c) || c.made_for == wanted);
    if all.copies.len() >= MOST {
        return None;
    }
    let new = Arc::new(Copies { depth: made(&wanted[0])?, vectors: made(&wanted[1])?, made_for: wanted });
    all.copies.push(new.clone());
    Some(new)
}

pub(crate) fn barrier(texture: &ID3D12Resource, before: D3D12_RESOURCE_STATES, after: D3D12_RESOURCE_STATES) -> D3D12_RESOURCE_BARRIER {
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

/// The upscaler's call was recorded into `list`: what the frame was made from is copied behind it.
pub(crate) fn gather(list: &HostList, d: &Dispatched) {
    const FROM: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_COPY_SOURCE;
    const TO: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_COPY_DEST;
    if !WANTED.load(Relaxed) {
        return;
    }
    let (Some(depth), Some(vectors)) = (list.texture(d.depth), list.texture(d.vectors)) else { return note(None) };
    let Some(copies) = copies_for(depth, vectors) else { return note(None) };
    // SAFETY: an open list; the sources are readable as [`crate::call::Dispatch::record`] says, the copies are at rest, and `hold` keeps those.
    unsafe {
        let pairs = [(depth, &copies.depth), (vectors, &copies.vectors)];
        let there: Vec<_> = pairs.iter().flat_map(|(from, to)| [barrier(from, REST, FROM), barrier(to, REST, TO)]).collect();
        list.list.ResourceBarrier(&there);
        pairs.iter().for_each(|(from, to)| list.list.CopyResource(*to, *from));
        let back: Vec<_> = pairs.iter().flat_map(|(from, to)| [barrier(from, FROM, REST), barrier(to, TO, REST)]).collect();
        list.list.ResourceBarrier(&back);
    }
    list.hold(Box::new(copies.clone()));
    let camera = CAMERA.get().and_then(|ask| ask());
    note(Some(Inputs {
        copies,
        render: d.render,
        vectors_size: if d.vectors_at_output { d.upscale } else { d.render },
        vectors_scale: d.vectors_scale,
        jitter: d.jitter,
        reset: d.reset,
        planes: d.planes,
        angle: d.fov,
        depth_inverted: d.depth_inverted,
        vectors_jittered: d.vectors_jittered,
        vectors_at_output: d.vectors_at_output,
        view: camera.and_then(|c| View::of(&c, d.planes, d.fov, d.depth_inverted)),
    }));
}

/// The list with this number goes to the card. (On the thread that presents, in the card's order.)
pub fn sent(number: u64) {
    if !WANTED.load(Relaxed) {
        return;
    }
    let mut all = all();
    let Some(i) = all.recorded.iter().position(|(n, _)| *n == number) else { return };
    let (_, what) = all.recorded.remove(i);
    // (One that no present took is a gap.)
    all.cut |= all.sent.is_some();
    all.sent = Some(what);
}

/// What the frame that is shown next was made from. None: the frame has no upscaler of ours, and nothing can be put before it.
pub(crate) fn take() -> Option<Inputs> {
    let mut all = all();
    let found = all.sent.take().flatten();
    match found {
        Some(mut i) => {
            i.reset |= std::mem::take(&mut all.cut);
            Some(i)
        }
        None => {
            all.cut = true;
            None
        }
    }
}

pub(crate) fn for_xess() -> Option<XefgInputs> {
    let i = take()?;
    Some(XefgInputs {
        depth: i.copies.depth.clone(),
        vectors: i.copies.vectors.clone(),
        vectors_size: i.vectors_size,
        vectors_scale: i.vectors_scale,
        jitter: i.jitter,
        reset: i.reset,
        depth_inverted: i.depth_inverted,
        vectors_jittered: i.vectors_jittered,
        vectors_at_output: i.vectors_at_output,
        camera: i.view.as_ref().map(|v| (v.from_world, v.to_clip)),
    })
}

/// A camera as the libraries want it. (Rows are vectors, and a matrix stands to their right; the older program's `dlssfg::View`.)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub right: [f32; 3],
    pub up: [f32; 3],
    pub forward: [f32; 3],
    pub at: [f32; 3],
    pub from_world: [[f32; 4]; 4],
    /// Without the frame's offset within a pixel.
    pub to_clip: [[f32; 4]; 4],
}

impl View {
    /// None: what the game keeps there is not the camera of this call.
    pub fn of(camera: &Camera, planes: [f32; 2], angle: f32, depth_inverted: bool) -> Option<View> {
        let [right, up, back, at] = camera.matrix.map(|r| [r[0], r[1], r[2]].map(f64::from));
        let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        if ![right, up, back, at].iter().flatten().all(|v| v.is_finite()) {
            return None;
        }
        let unit = |a| (dot(a, a) - 1.0).abs() < 0.02;
        let square = |a, b| dot(a, b).abs() < 0.02;
        if !(unit(right) && unit(up) && unit(back) && square(right, up) && square(up, back) && square(back, right)) {
            return None;
        }
        let (near, far) = (f64::from(camera.near.min(camera.far)), f64::from(camera.near.max(camera.far)));
        let (sees, aspect) = (f64::from(camera.degrees).to_radians(), f64::from(camera.aspect));
        if !(near > 0.0 && far > near && far.is_finite() && (0.01..3.1).contains(&sees) && (0.1..10.0).contains(&aspect)) {
            return None;
        }
        let close = |a: f64, b: f32| (a - f64::from(b)).abs() <= 1e-3 * a.abs().max(f64::from(b).abs());
        if !(close(near, planes[0].min(planes[1])) && close(far, planes[0].max(planes[1])) && close(sees, angle)) {
            return None;
        }
        let y = 1.0 / (sees / 2.0).tan();
        let (a, b) = if depth_inverted { (near / (far - near), near * far / (far - near)) } else { (far / (near - far), near * far / (near - far)) };
        let row = |v: [f64; 4]| v.map(|n| n as f32);
        let single = |v: [f64; 3]| v.map(|n| n as f32);
        Some(View {
            right: single(right),
            up: single(up),
            forward: single(back.map(|n| -n)),
            at: single(at),
            from_world: [
                row([right[0], up[0], back[0], 0.0]),
                row([right[1], up[1], back[1], 0.0]),
                row([right[2], up[2], back[2], 0.0]),
                row([-dot(at, right), -dot(at, up), -dot(at, back), 1.0]),
            ],
            to_clip: [row([y / aspect, 0.0, 0.0, 0.0]), row([0.0, y, 0.0, 0.0]), row([0.0, 0.0, a, -1.0]), row([0.0, 0.0, b, 0.0])],
        })
    }
}
