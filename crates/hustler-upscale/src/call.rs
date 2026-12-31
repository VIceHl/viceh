//! The game's four calls of its FidelityFX library, as `ffx_api.h` has them. A context of the game's is an object of ours with the library's in it.
use std::any::Any;
use std::ffi::c_void;
use std::sync::Mutex;

use windows::Win32::Graphics::Direct3D12::{ID3D12GraphicsCommandList, ID3D12Resource};

use crate::choice::{self, Upscaler};
use crate::host::HostList;
use crate::inputs;
use crate::object::This;
use crate::{ffx, fsr, list, xess};

const WRONG: u32 = ffx::PARAMETER;
const UNKNOWN: u32 = ffx::UNKNOWN_DESCTYPE;

/// Places in the description of a dispatch (`ffxDispatchDescUpscale`).
mod at {
    pub const LIST: usize = 0x10;
    /// Colour, depth, motion, exposure, two masks, the outcome: each a resource of 48 bytes, its state in the last eight.
    pub const RESOURCES: usize = 0x18;
    pub const RESOURCE: usize = 0x30;
    pub const STATE: usize = 0x28;
    pub const JITTER: usize = 0x168;
    pub const MOTION_SCALE: usize = 0x170;
    pub const DRAWN: usize = 0x178;
    pub const SHOWN: usize = 0x180;
    pub const EXPOSED: usize = 0x194;
    pub const RESET: usize = 0x198;
    pub const PLANES: usize = 0x19C;
    pub const ANGLE: usize = 0x1A4;
    pub const SIZE: usize = 0x1B0;
}
/// The textures a dispatch names; the last is written.
pub const NAMED: usize = 7;
pub const OUTCOME: usize = NAMED - 1;

const MOTION_AT_OUTPUT: u32 = 1 << 1;
const MOTION_JITTERED: u32 = 1 << 2;
const DEPTH_INVERTED: u32 = 1 << 3;

enum Made {
    Fsr(fsr::Context),
    Xess(xess::Context),
}

struct Context {
    made: Made,
    flags: u32,
}

/// The one place the game keeps a context in is read by the thread that records and by the one that resets, which take turns.
static LAST: Mutex<[u32; 4]> = Mutex::new([0; 4]);

/// The size the game drew last, and the size that was made of it.
pub fn sizes() -> [u32; 4] {
    *LAST.lock().unwrap_or_else(|e| e.into_inner())
}

/// # Safety
/// There is a `T` at `at` in the description.
unsafe fn read<T: Copy>(description: *const u8, at: usize) -> T {
    // SAFETY: the caller's.
    unsafe { description.add(at).cast::<T>().read_unaligned() }
}

/// `ffxCreateContext`.
pub extern "system" fn create(context: *mut *mut c_void, description: *const u8, _memory: *const c_void) -> u32 {
    if context.is_null() || description.is_null() {
        return WRONG;
    }
    // SAFETY: the game's description, which begins with its kind; the flags are its first field.
    let (kind, flags) = unsafe { (read::<u64>(description, 0), read::<u32>(description, 0x10)) };
    if kind != ffx::CREATE_UPSCALE {
        return UNKNOWN;
    }
    // (With its own upscaler in use the game makes this one all the same, and never calls it. FSR's is there first.)
    let (made, code) = match choice::now() {
        Upscaler::Xess => {
            let (c, code) = xess::create(description);
            (Made::Xess(c), code)
        }
        Upscaler::Fsr => {
            let (c, code) = fsr::create(description);
            (Made::Fsr(c), code)
        }
        Upscaler::Own => return ffx::ERROR,
    };
    // SAFETY: the game's place for its context.
    unsafe { context.write(Box::into_raw(Box::new(Context { made, flags })).cast()) };
    code
}

/// `ffxDestroyContext`. The library's own goes when the last list with it has run.
pub extern "system" fn destroy(context: *mut *mut c_void, _memory: *const c_void) -> u32 {
    if context.is_null() {
        return WRONG;
    }
    // SAFETY: the game's place, with what [`create`] put there, which it gives back once.
    unsafe {
        let ours = context.replace(std::ptr::null_mut());
        if ours.is_null() {
            return WRONG;
        }
        drop(Box::from_raw(ours.cast::<Context>()));
    }
    inputs::cut();
    ffx::OK
}

/// AMD's row of offsets within a pixel (`ffx_fsr3upscaler.cpp`).
fn halton(mut i: i32, base: i32) -> f32 {
    let (mut part, mut sum) = (1.0, 0.0);
    while i > 0 {
        part /= base as f32;
        sum += part * (i % base) as f32;
        i /= base;
    }
    sum
}

/// `ffxQuery`: FSR says how a frame is to be moved within a pixel, and for the others we do, in the same way.
pub extern "system" fn query(context: *mut *mut c_void, question: *mut u8) -> u32 {
    if question.is_null() {
        return WRONG;
    }
    if !context.is_null() {
        // SAFETY: as for [`destroy`]; the context is alive for the call.
        let ours = unsafe { context.read().cast::<Context>().as_ref() };
        if let Some(Context { made: Made::Fsr(c), .. }) = ours
            && let Some(code) = fsr::query(c, question)
        {
            return code;
        }
    }
    // SAFETY: the game's question, with places of its own for the answers.
    unsafe {
        match read::<u64>(question, 0) {
            ffx::QUERY_UPSCALE_JITTER_PHASE_COUNT => {
                let (drawn, shown, to): (u32, u32, *mut i32) = (read(question, 0x10), read(question, 0x14), read(question, 0x18));
                if drawn == 0 || to.is_null() {
                    return WRONG;
                }
                to.write((8.0 * (shown as f32 / drawn as f32).powi(2)) as i32);
            }
            ffx::QUERY_UPSCALE_JITTER_OFFSET => {
                let (i, count): (i32, i32) = (read(question, 0x10), read(question, 0x14));
                let (x, y): (*mut f32, *mut f32) = (read(question, 0x18), read(question, 0x20));
                if count <= 0 || x.is_null() || y.is_null() {
                    return WRONG;
                }
                let i = i.rem_euclid(count) + 1;
                x.write(halton(i, 2) - 0.5);
                y.write(halton(i, 3) - 0.5);
            }
            ffx::QUERY_UPSCALE_GPU_MEMORY => {
                let to: *mut [u64; 2] = read(question, 0x10);
                if to.is_null() {
                    return WRONG;
                }
                to.write_unaligned([0; 2]);
            }
            _ => return UNKNOWN,
        }
    }
    ffx::OK
}

/// A dispatch of the game's, before it is recorded.
pub struct Dispatch {
    context: *const Context,
    words: [u8; at::SIZE],
    /// The game's list it is to go into.
    pub list: usize,
    /// The game's textures, nought where it names none.
    pub named: [usize; NAMED],
}

impl Dispatch {
    /// # Safety
    /// The arguments of the game's own call, whose context stays for as long as this is used.
    pub unsafe fn of(context: *mut *mut c_void, description: *const u8) -> Result<Dispatch, u32> {
        if context.is_null() || description.is_null() {
            return Err(WRONG);
        }
        // SAFETY: the caller's; the description is read whole if it is one of this kind.
        unsafe {
            if read::<u64>(description, 0) != ffx::DISPATCH_UPSCALE {
                return Err(UNKNOWN);
            }
            let context = context.read().cast::<Context>().cast_const();
            if context.is_null() {
                return Err(WRONG);
            }
            let words: [u8; at::SIZE] = read(description, 0);
            let named = std::array::from_fn(|i| read(description, at::RESOURCES + i * at::RESOURCE));
            Ok(Dispatch { context, words, list: read(description, at::LIST), named })
        }
    }

    fn get<T: Copy>(&self, at: usize) -> T {
        assert!(at + size_of::<T>() <= at::SIZE);
        // SAFETY: within the words, whose fields are plain numbers.
        unsafe { read(self.words.as_ptr(), at) }
    }

    /// Records it into `list`. `textures`: ours for the game's, by its addresses; those that are read are in the state for programs other than the
    /// pixels', the outcome in the one for writing, and they are when this comes back. `number`: the list's, for [`inputs::sent`].
    /// The answer: the call's code, and what has to be there until the card is through with the list.
    ///
    /// # Safety
    /// An open list and live textures of the device [`crate::begin`] was told of.
    pub unsafe fn record(mut self, list: ID3D12GraphicsCommandList, textures: Vec<(usize, ID3D12Resource)>, number: u64) -> (u32, Vec<Box<dyn Any + Send>>) {
        for i in 0..NAMED {
            let state = if i == OUTCOME { ffx::STATE_UNORDERED_ACCESS } else { ffx::STATE_COMPUTE_READ };
            self.words[at::RESOURCES + i * at::RESOURCE + at::STATE..][..4].copy_from_slice(&state.to_le_bytes());
        }
        let drawn: [u32; 2] = self.get(at::DRAWN);
        let shown: [u32; 2] = self.get(at::SHOWN);
        *LAST.lock().unwrap_or_else(|e| e.into_inner()) = [drawn[0], drawn[1], shown[0], shown[1]];
        let list = HostList::new(list, textures);
        // SAFETY: alive for the call by [`Self::of`].
        let context = unsafe { &*self.context };
        inputs::recording(number);
        let code = list::opened(&list, || match &context.made {
            Made::Fsr(c) => fsr::dispatch(c, context.flags, self.words.as_ptr(), self.list as This),
            Made::Xess(c) => self.xess(c, context.flags, &list, drawn, shown),
        });
        (code, list.into_held())
    }

    fn xess(&self, c: &xess::Context, flags: u32, list: &HostList, drawn: [u32; 2], shown: [u32; 2]) -> u32 {
        let named = |i: usize| self.named[i] as This;
        let asked = xess::Dispatch {
            color: named(0),
            depth: named(1),
            vectors: named(2),
            exposure: named(3),
            output: named(OUTCOME),
            jitter: self.get(at::JITTER),
            vectors_scale: self.get(at::MOTION_SCALE),
            render: drawn,
            upscale: shown,
            pre_exposure: self.get(at::EXPOSED),
            reset: self.get::<u8>(at::RESET) != 0,
        };
        let Ok(done) = xess::dispatch(c, list, &mut crate::draw::State, &asked) else {
            inputs::missed();
            return ffx::ERROR;
        };
        inputs::gather(
            list,
            &crate::dlssfg::Dispatched {
                depth: asked.depth,
                vectors: asked.vectors,
                render: drawn,
                upscale: shown,
                vectors_scale: asked.vectors_scale,
                jitter: done.jitter,
                reset: done.reset,
                planes: self.get(at::PLANES),
                fov: self.get(at::ANGLE),
                depth_inverted: flags & DEPTH_INVERTED != 0,
                vectors_jittered: flags & MOTION_JITTERED != 0,
                vectors_at_output: flags & MOTION_AT_OUTPUT != 0,
            },
        );
        ffx::OK
    }
}

