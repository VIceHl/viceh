//! What the older program's files ask of the renderer they live in, answered for this one. Names and shapes are the older program's.
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use windows::Win32::Graphics::Direct3D12::ID3D12Device;

/// The device everything here is made on. Once, before anything else of this crate.
pub fn begin(device: &ID3D12Device) {
    let _ = host::HOST.set(host::Host { device: device.clone() });
}

static SHARPNESS: AtomicU32 = AtomicU32::new(0);

/// How much FSR sharpens what it makes: nought to one.
pub fn set_sharpness(part: f32) {
    SHARPNESS.store(part.clamp(0.0, 1.0).to_bits(), Relaxed);
}

pub mod object {
    /// Something of the game's, by its address.
    pub struct Object(#[allow(dead_code)] u8);
    pub type This = *const Object;
}

pub mod host {
    use std::any::Any;
    use std::cell::RefCell;

    use windows::Win32::Graphics::Direct3D12::{ID3D12GraphicsCommandList, ID3D12Resource};

    use super::object::This;
    use super::{ID3D12Device, OnceLock};

    pub struct Host {
        pub device: ID3D12Device,
    }

    pub(super) static HOST: OnceLock<Host> = OnceLock::new();

    pub fn host() -> Option<&'static Host> {
        HOST.get()
    }

    impl Host {
        pub fn log_video_memory(&self, _when: &str) {}
    }

    /// A list that is open, and the textures the game named for what is recorded into it. They are readable by programs other than the pixels', and the
    /// last one (the outcome) is writable.
    pub struct HostList {
        pub list: ID3D12GraphicsCommandList,
        pub named: Vec<(usize, ID3D12Resource)>,
        pub(super) held: RefCell<Vec<Box<dyn Any + Send>>>,
    }

    impl HostList {
        pub fn new(list: ID3D12GraphicsCommandList, named: Vec<(usize, ID3D12Resource)>) -> HostList {
            HostList { list, named, held: RefCell::default() }
        }

        /// It has to be there until the card is through with the list.
        pub fn hold(&self, what: Box<dyn Any + Send>) {
            self.held.borrow_mut().push(what);
        }

        pub fn keep(&self, texture: &ID3D12Resource) {
            self.hold(Box::new(texture.clone()));
        }

        /// (Ours never wait.)
        pub fn flush_pending_barriers(&self) {}

        pub fn texture(&self, object: This) -> Option<&ID3D12Resource> {
            self.named.iter().find(|(of, _)| !object.is_null() && *of == object as usize).map(|(_, texture)| texture)
        }

        /// What has to be there until the card is through.
        pub fn into_held(self) -> Vec<Box<dyn Any + Send>> {
            self.held.into_inner()
        }
    }
}

pub mod descriptor {
    pub mod host {
        /// Why the device is gone, if it is.
        pub fn device_removed() -> Option<i32> {
            let host = crate::host::host()?;
            // SAFETY: a plain question.
            unsafe { host.device.GetDeviceRemovedReason() }.err().map(|e| e.code().0)
        }
    }
}

pub mod hdr {
    /// (The game is told that the screen has no high range, see `hustler-pc/src/render/screen.rs`.)
    pub fn hdr_active() -> bool {
        false
    }
}

pub mod dlss {
    use windows::Win32::Graphics::Direct3D12::ID3D12Resource;

    use super::host::HostList;
    use super::object::This;

    pub fn input_resource(list: &HostList, object: This) -> Option<&ID3D12Resource> {
        list.texture(object)
    }

    pub fn output_resource(list: &HostList, object: This) -> Option<&ID3D12Resource> {
        list.texture(object)
    }

    pub fn signed_jitter(jitter: [f32; 2], negate: bool) -> [f32; 2] {
        if negate { jitter.map(|j| -j) } else { jitter }
    }
}

pub mod draw {
    /// (The recorder forgets all of a list's state behind such a call by itself.)
    pub struct State;

    impl State {
        pub fn after_foreign(&mut self, _: &super::host::HostList) {}
    }
}

pub mod cardzones {
    pub fn own(_: &super::host::HostList, _: &str) {}
}

pub mod resource {
    /// (What the game names is in the right state before the older program's code sees it, so there is nothing for that to change.)
    pub fn host_side(_: super::object::This) -> Option<()> {
        None
    }
}

pub mod barriers {
    pub fn title_transition(_: &super::host::HostList, _: usize, _: u32, _: u32, _: u32) {}
}

pub mod list {
    use std::cell::Cell;

    use super::draw::State;
    use super::host::HostList;
    use super::object::This;

    thread_local!(static OPEN: Cell<*const HostList> = const { Cell::new(std::ptr::null()) });

    /// The list that is open for the game's.
    pub fn with_state(_: This, f: impl FnOnce(&HostList, &mut State)) {
        let list = OPEN.get();
        if !list.is_null() {
            // SAFETY: [`opened`] has it there for the call this is inside of.
            f(unsafe { &*list }, &mut State);
        }
    }

    /// `f` finds `list` open.
    pub fn opened<T>(list: &HostList, f: impl FnOnce() -> T) -> T {
        struct Closed(*const HostList);
        impl Drop for Closed {
            fn drop(&mut self) {
                OPEN.set(self.0);
            }
        }
        let _closed = Closed(OPEN.replace(list));
        f()
    }
}

pub mod sharpen {
    use std::sync::atomic::Ordering::Relaxed;

    use windows::Win32::Graphics::Direct3D12::ID3D12Resource;

    use super::host::HostList;

    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub enum Mode {
        Rcas,
        Cas,
        Nis,
    }

    /// (FSR has its own. What the others make is sharpened as the window shows it.)
    pub fn mode() -> Mode {
        Mode::Rcas
    }

    pub fn strength() -> f32 {
        f32::from_bits(super::SHARPNESS.load(Relaxed))
    }

    pub fn prepare_target(_: *mut std::ffi::c_void, _: bool, _: f32, _: Mode) -> Option<(ID3D12Resource, f32, Mode)> {
        None
    }

    pub fn record_from(_: &HostList, _: &mut super::draw::State, _: &ID3D12Resource, _: *mut std::ffi::c_void, _: bool, _: f32, _: Mode) {}
}

/// Frames between frames.
pub mod dlssfg {
    use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

    use windows::Win32::Graphics::Direct3D12::{D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE, D3D12_RESOURCE_STATES, ID3D12Resource};

    use super::host::HostList;
    use super::object::This;

    pub struct Dispatched {
        pub depth: This,
        pub vectors: This,
        pub render: [u32; 2],
        pub upscale: [u32; 2],
        pub vectors_scale: [f32; 2],
        pub jitter: [f32; 2],
        pub reset: bool,
        pub planes: [f32; 2],
        pub fov: f32,
        pub depth_inverted: bool,
        pub vectors_jittered: bool,
        pub vectors_at_output: bool,
    }

    pub struct XefgInputs {
        pub depth: ID3D12Resource,
        pub vectors: ID3D12Resource,
        pub vectors_size: [u32; 2],
        pub vectors_scale: [f32; 2],
        pub jitter: [f32; 2],
        pub reset: bool,
        pub depth_inverted: bool,
        pub vectors_jittered: bool,
        pub vectors_at_output: bool,
        pub camera: Option<([[f32; 4]; 4], [[f32; 4]; 4])>,
    }

    pub const XEFG_INPUT_STATE: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;

    pub fn dispatched(list: &HostList, _: This, d: &Dispatched) {
        crate::inputs::gather(list, d);
    }

    pub fn missed_upscale(_: Option<This>) {
        crate::inputs::missed();
    }

    pub fn take_for_xefg() -> Option<XefgInputs> {
        crate::inputs::for_xess()
    }

    /// How many pictures Intel's swap chain is to show for one of the game's; nought: it is not to be made.
    pub fn asked_xess_multiplier() -> u32 {
        crate::choice::xess_pictures()
    }

    pub enum Backend {
        Xess,
    }

    /// How many pictures the last present showed.
    pub struct Observed(AtomicU32);
    pub static OBSERVED: Observed = Observed(AtomicU32::new(0));

    impl Observed {
        pub fn shown(&self, _: Backend, pictures: u32) {
            self.0.store(if pictures < 2 { 0 } else { pictures }, Relaxed);
        }

        pub fn clear(&self) {
            self.0.store(0, Relaxed);
        }

        pub fn pictures(&self) -> u32 {
            self.0.load(Relaxed)
        }
    }
}
