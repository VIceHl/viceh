//! AMD's frame between the last one and this one (`larp-gpu/src/fsrfg.rs`: FSR 4's where the card has it, else FSR 3.1's). It is made of the game's
//! picture without the interface. Who shows it, and when, is the window's part.
use std::any::Any;
use std::ffi::c_void;

use windows::Win32::Graphics::Direct3D12::{ID3D12GraphicsCommandList, ID3D12Resource};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT;

use crate::{ffx, fsrfg, inputs};

/// So many failures one after the other, and there is no more of it in this run.
const ENOUGH: u32 = 8;

#[derive(PartialEq, Clone, Copy)]
struct For {
    size: [u32; 2],
    format: DXGI_FORMAT,
    render: [u32; 2],
    flags: u32,
}

/// What makes them.
#[derive(Default)]
pub struct Between {
    made: Option<(For, std::sync::Arc<fsrfg::Context>)>,
    refused: Option<For>,
    failed: u32,
    /// The frame before was given to it.
    goes_on: bool,
}

/// Whether AMD's library is there and has it for this card.
pub fn offered() -> Result<String, String> {
    ffx::prepare()?;
    let versions = ffx::versions(ffx::CREATE_FRAMEGENERATION);
    versions.into_iter().next().map(|(_, name)| name).ok_or_else(|| "the FidelityFX library has no frame generation for this card".into())
}

impl Between {
    /// Records the frame before `picture` into `outcome`. `picture` is readable by programs other than the pixels', `outcome` writable; both are left
    /// so. `ms`: since the last frame. The answer is whether it is worth showing (the first after a gap has nothing before it
    /// that it could lie between), and what has to be there until the card is through; none: nothing was recorded.
    ///
    /// # Safety
    /// An open list and live textures of the device [`crate::begin`] was told of, both of `size` and `format`; `chain` is the window's.
    #[allow(clippy::too_many_arguments)]
    pub unsafe fn make(
        &mut self,
        list: &ID3D12GraphicsCommandList,
        chain: *mut c_void,
        picture: &ID3D12Resource,
        outcome: &ID3D12Resource,
        size: [u32; 2],
        format: DXGI_FORMAT,
        ms: f32,
    ) -> Result<Option<(bool, Box<dyn Any + Send>)>, String> {
        let goes_on = std::mem::take(&mut self.goes_on);
        let Some(i) = inputs::take() else { return Ok(None) };
        let Some(view) = i.view else { return Ok(None) };
        if self.failed >= ENOUGH {
            return Ok(None);
        }
        let flags = fsrfg::flags(i.depth_inverted, i.vectors_jittered, i.vectors_at_output, format);
        let wants = For { size, format, render: i.render, flags };
        if self.refused == Some(wants) {
            return Ok(None);
        }
        if self.made.as_ref().is_none_or(|(of, _)| *of != wants) {
            // (The one before lives on with the lists that have it.)
            self.made = None;
            match fsrfg::Context::make(size, format, i.render, flags) {
                Ok(context) => {
                    tracing::info!("frames between frames: {} at {}x{} from {}x{}, {} MiB", context.provider, size[0], size[1], i.render[0], i.render[1], context.memory >> 20);
                    self.made = Some((wants, std::sync::Arc::new(context)));
                }
                Err(why) => {
                    self.refused = Some(wants);
                    return Err(why);
                }
            }
        }
        let Some((_, context)) = &self.made else { return Ok(None) };
        let reset = i.reset || !goes_on;
        let frame = fsrfg::Frame {
            swap_chain: chain,
            depth: &i.copies.depth,
            vectors: &i.copies.vectors,
            picture,
            output: outcome,
            size,
            format,
            render: i.render,
            jitter: i.jitter,
            vectors_scale: i.vectors_scale,
            planes: i.planes,
            fov: i.angle,
            frame_ms: ms,
            reset,
            position: view.at,
            up: view.up,
            right: view.right,
            forward: view.forward,
        };
        if let Err(why) = context.generate(list, &frame) {
            self.failed += 1;
            return Err(why);
        }
        self.failed = 0;
        self.goes_on = true;
        let hold: Box<dyn Any + Send> = Box::new((context.clone(), i.copies));
        Ok(Some((!reset, hold)))
    }

    /// The next frame is no neighbour of the last.
    pub fn cut(&mut self) {
        self.goes_on = false;
    }
}
