//! Pictures between two of the game's (`screen.rs` shows them): AMD's are made here, of copies, and the game's own picture waits for its turn. Intel's
//! come from its own library behind the window's buffers.
//!
//! The game's picture and its interface lie in textures it draws into again before the later of the two is shown, so both are copied. When each is shown
//! is [`super::viceh_pace`]'s.
use std::any::Any;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::Interface;

use super::upscale::transition;
use crate::d3d::err;

static WANTED: AtomicBool = AtomicBool::new(false);
static BY_XESS: AtomicBool = AtomicBool::new(false);
/// How many pictures there were for the last of the game's, one with its own.
static SHOWN: AtomicU32 = AtomicU32::new(1);

pub(super) fn want(on: bool, by_xess: bool) {
    WANTED.store(on, Relaxed);
    BY_XESS.store(by_xess, Relaxed);
    // (It has the window from its beginning on. What is asked for later waits for the next start.)
    hustler_upscale::choice::want_xess_pictures(if on && by_xess { 2 } else { 0 });
    told();
}

/// Whoever makes them needs what a frame was made from.
fn told() {
    let any = WANTED.load(Relaxed) || hustler_upscale::xess_chain::has_the_window();
    hustler_upscale::inputs::want(any && (amds() || hustler_upscale::xess_chain::has_the_window()));
}

pub(super) fn window_is_there() {
    told();
}

/// AMD's are asked for. (If Intel's library has the window, it makes them, whatever is chosen meanwhile.)
pub(super) fn amds() -> bool {
    WANTED.load(Relaxed) && !BY_XESS.load(Relaxed) && !hustler_upscale::xess_chain::has_the_window()
}

pub(super) fn shows(pictures: u32) {
    SHOWN.store(pictures.max(1), Relaxed);
}

pub(super) fn pictures() -> u32 {
    SHOWN.load(Relaxed)
}

/// The times between the last pictures that were shown, in microseconds, and when the last was.
static TIMES: Mutex<(Vec<u32>, Option<Instant>)> = Mutex::new((Vec::new(), None));

/// One was shown. While there are pictures between two, the log has every few seconds how evenly they come: that is what the eye sees of them.
pub(super) fn shown_at(now: Instant) {
    const MANY: usize = 600;
    let mut t = TIMES.lock().unwrap_or_else(|e| e.into_inner());
    let last = t.1.replace(now);
    if pictures() < 2 || hustler_upscale::xess_chain::has_the_window() {
        return t.0.clear();
    }
    t.0.extend(last.map(|l| now.saturating_duration_since(l).as_micros().min(u32::MAX as u128) as u32));
    if t.0.len() >= MANY {
        let mut all = std::mem::take(&mut t.0);
        // (The odd ones are half frames of the one kind, the even ones of the other.)
        let mean = |of: usize| all.iter().skip(of).step_by(2).map(|&n| f64::from(n)).sum::<f64>() / (MANY / 2) as f64 / 1000.0;
        let (one, other) = (mean(0), mean(1));
        all.sort_unstable();
        let at = |part: usize| f64::from(all[all.len() * part / 100]) / 1000.0;
        tracing::info!("frames between frames: {MANY} pictures, half within {:.1} ms, 95 of 100 within {:.1}, 5 of 100 within {:.1}; the two halves of a frame {one:.1} and {other:.1}", at(50), at(95), at(5));
    }
}

/// A texture of ours in the size and format of a picture.
pub(super) struct Copy {
    pub(super) texture: ID3D12Resource,
    size: [u32; 2],
    format: DXGI_FORMAT,
}

/// So they lie between two lists.
const REST: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATES(D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE.0 | D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE.0);
/// ... and the game's, which are at home then.
const HOME: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_COMMON;

fn copy(device: &ID3D12Device, size: [u32; 2], format: DXGI_FORMAT, written: bool) -> Result<Copy, String> {
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: size[0].into(),
        Height: size[1],
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Flags: if written { D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS } else { D3D12_RESOURCE_FLAG_NONE },
        ..Default::default()
    };
    let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
    let mut texture = None;
    // SAFETY: a plain creation.
    unsafe { device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, REST, None, &mut texture) }.map_err(err("a picture between two"))?;
    Ok(Copy { texture: texture.ok_or("no picture between two")?, size, format })
}

/// The three textures of a pair.
#[derive(Default)]
pub(super) struct Copies {
    /// The game's picture, its interface, and the picture before it.
    pub(super) picture: Option<Copy>,
    pub(super) over: Option<Copy>,
    pub(super) made: Option<Copy>,
}

impl Copies {
    /// A place for something of that size: the one that is there, if it fits. What was there goes to `old`.
    fn place<'a>(at: &'a mut Option<Copy>, device: &ID3D12Device, size: [u32; 2], format: DXGI_FORMAT, written: bool, old: &mut Vec<ID3D12Resource>) -> Result<&'a ID3D12Resource, String> {
        if at.as_ref().is_none_or(|c| c.size != size || c.format != format) {
            old.extend(at.take().map(|c| c.texture));
            *at = Some(copy(device, size, format, written)?);
        }
        at.as_ref().map(|c| &c.texture).ok_or_else(|| "no picture between two".into())
    }

    /// Records the copies of the game's picture and interface, each with its size and format. `old`: what the card may still read.
    ///
    /// # Safety
    /// An open list; the game's textures are at home.
    pub(super) unsafe fn take(
        &mut self,
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList,
        picture: (&ID3D12Resource, [u32; 2], DXGI_FORMAT),
        over: Option<(&ID3D12Resource, [u32; 2], DXGI_FORMAT)>,
        old: &mut Vec<ID3D12Resource>,
    ) -> Result<(), String> {
        const FROM: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_COPY_SOURCE;
        const TO: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_COPY_DEST;
        Self::place(&mut self.made, device, picture.1, picture.2, true, old)?;
        let mut pairs = vec![(picture.0, Self::place(&mut self.picture, device, picture.1, picture.2, false, old)?)];
        if let Some((from, size, format)) = over {
            pairs.push((from, Self::place(&mut self.over, device, size, format, false, old)?));
        }
        // SAFETY: the caller's; ours rest.
        unsafe {
            let there: Vec<_> = pairs.iter().flat_map(|(from, to)| [transition(from, HOME, FROM), transition(to, REST, TO)]).collect();
            list.ResourceBarrier(&there);
            for (from, to) in &pairs {
                // (The first level alone: the game's may have more, and another format of the same family.)
                let place = |r: &ID3D12Resource| D3D12_TEXTURE_COPY_LOCATION {
                    pResource: std::mem::transmute_copy(r),
                    Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                    Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
                };
                list.CopyTextureRegion(&place(to), 0, 0, 0, &place(from), None);
            }
            let back: Vec<_> = pairs.iter().flat_map(|(from, to)| [transition(from, FROM, HOME), transition(to, TO, REST)]).collect();
            list.ResourceBarrier(&back);
        }
        Ok(())
    }

    /// Records the picture between the last one and [`Self::picture`]. The answer: what the card needs for it, if it was made.
    ///
    /// # Safety
    /// An open list behind [`Self::take`]; `chain` is the window's.
    pub(super) unsafe fn make(
        &self,
        by: &mut hustler_upscale::between::Between,
        list: &ID3D12GraphicsCommandList,
        chain: &windows::Win32::Graphics::Dxgi::IDXGISwapChain3,
        since: Duration,
    ) -> Result<Option<(bool, Box<dyn Any + Send>)>, String> {
        const WRITTEN: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_UNORDERED_ACCESS;
        let (Some(picture), Some(made)) = (&self.picture, &self.made) else { return Ok(None) };
        // SAFETY: the caller's.
        unsafe {
            list.ResourceBarrier(&[transition(&made.texture, REST, WRITTEN)]);
            let done = by.make(list, chain.as_raw(), &picture.texture, &made.texture, picture.size, picture.format, since.as_secs_f32() * 1000.0);
            list.ResourceBarrier(&[transition(&made.texture, WRITTEN, REST)]);
            done
        }
    }
}
