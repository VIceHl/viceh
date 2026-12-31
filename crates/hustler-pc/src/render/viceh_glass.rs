//! viceh-glass: a panel through which the game shows blurred ([`larp_overlay::Glass`]).
//!
//! What lies behind such a panel is taken out of the window's buffer, made four times smaller and blurred there, in two steps. The panel's own draw
//! (`screen.hlsl`, `glassy`) then looks through it: bent at the edge, stronger in colour, and never so bright or dark that the panel's text is hard to
//! read. A panel without glass, or one that lies beside the game's picture, has nothing of all this.
use std::any::Any;

use larp_overlay::Glass;
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use crate::d3d::err;

/// So much smaller is what gets blurred. (The same is written in `screen.hlsl`, `shrink`.)
const SMALLER: u32 = 4;
/// The blur reaches so many times its sigma.
const REACH: f32 = 3.0;
/// The bent edge looks at most so far aside, in parts of its width.
const ASIDE: f32 = 33.0 / 36.0;
/// Views a panel needs: what is behind it, that made smaller, and the step between the two directions of the blur.
pub(super) const VIEWS: u32 = 3;
/// What is blurred has more steps than the window's eight bits: they would be seen in a wide blur.
const SOFT: DXGI_FORMAT = DXGI_FORMAT_R16G16B16A16_FLOAT;

/// Which part of the window is taken for a panel at `at`: its place and size. The size fits the smaller picture.
fn part(at: [u32; 2], size: [u32; 2], glass: &Glass, window: [u32; 2]) -> Option<([u32; 2], [u32; 2])> {
    let beside = (REACH * glass.blur + ASIDE * glass.bend).ceil().clamp(0.0, 1024.0) as u32;
    let mut all = ([0; 2], [0; 2]);
    for i in 0..2 {
        // (From a multiple on: else the smaller picture would tremble when a panel moves or grows.)
        let from = at[i].saturating_sub(beside) / SMALLER * SMALLER;
        let to = (at[i] + size[i] + beside).min(window[i]);
        all.0[i] = from;
        all.1[i] = to.checked_sub(from).filter(|&n| n > 0)?;
    }
    Some(all)
}

/// Whether some of the panel lies over the game's picture, and not beside it.
pub(super) fn over(at: [u32; 2], size: [u32; 2], (from, large): ([u32; 2], [u32; 2])) -> bool {
    (0..2).all(|i| at[i] < from[i] + large[i] && at[i] + size[i] > from[i])
}

/// How a texture lies: for whom, and as what.
type Lies = (D3D12_BARRIER_SYNC, D3D12_BARRIER_ACCESS, D3D12_BARRIER_LAYOUT);
/// Whatever was in it is of no use any more.
const ANYHOW: Lies = (D3D12_BARRIER_SYNC_ALL, D3D12_BARRIER_ACCESS_NO_ACCESS, D3D12_BARRIER_LAYOUT_UNDEFINED);
const FILLED: Lies = (D3D12_BARRIER_SYNC_COPY, D3D12_BARRIER_ACCESS_COPY_DEST, D3D12_BARRIER_LAYOUT_COPY_DEST);
const DRAWN: Lies = (D3D12_BARRIER_SYNC_RENDER_TARGET, D3D12_BARRIER_ACCESS_RENDER_TARGET, D3D12_BARRIER_LAYOUT_RENDER_TARGET);
const READ: Lies = (D3D12_BARRIER_SYNC_PIXEL_SHADING, D3D12_BARRIER_ACCESS_SHADER_RESOURCE, D3D12_BARRIER_LAYOUT_SHADER_RESOURCE);

/// # Safety
/// An open list; `texture` lives until it has run.
unsafe fn lies(list: &ID3D12GraphicsCommandList7, texture: &ID3D12Resource, from: Lies, to: Lies) {
    // (A target nobody drew into yet may hold anything, also what only looks like a compressed picture.)
    let anew = from.2 == D3D12_BARRIER_LAYOUT_UNDEFINED && to.2 == D3D12_BARRIER_LAYOUT_RENDER_TARGET;
    let one = [D3D12_TEXTURE_BARRIER {
        SyncBefore: from.0,
        SyncAfter: to.0,
        AccessBefore: from.1,
        AccessAfter: to.1,
        LayoutBefore: from.2,
        LayoutAfter: to.2,
        // SAFETY: a borrowed pointer the barrier never releases.
        pResource: unsafe { std::mem::transmute_copy(texture) },
        Subresources: D3D12_BARRIER_SUBRESOURCE_RANGE { IndexOrFirstMipLevel: u32::MAX, ..Default::default() },
        Flags: if anew { D3D12_TEXTURE_BARRIER_FLAG_DISCARD } else { D3D12_TEXTURE_BARRIER_FLAG_NONE },
    }];
    let group = [D3D12_BARRIER_GROUP {
        Type: D3D12_BARRIER_TYPE_TEXTURE,
        NumBarriers: 1,
        Anonymous: D3D12_BARRIER_GROUP_0 { pTextureBarriers: one.as_ptr() },
    }];
    // SAFETY: the caller's.
    unsafe { list.Barrier(&group) };
}

struct Texture {
    texture: ID3D12Resource,
    size: [u32; 2],
    format: DXGI_FORMAT,
}

fn texture(device: &ID3D12Device, size: [u32; 2], format: DXGI_FORMAT, drawn: bool) -> Result<Texture, String> {
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: size[0].into(),
        Height: size[1],
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Flags: if drawn { D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET } else { D3D12_RESOURCE_FLAG_NONE },
        ..Default::default()
    };
    let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
    let mut made = None;
    // SAFETY: a plain creation.
    unsafe { device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COMMON, None, &mut made) }.map_err(err("what lies behind a panel"))?;
    Ok(Texture { texture: made.ok_or("no room for what lies behind a panel")?, size, format })
}

/// What a panel is looked through with, for its own draw ([`Behind::take`]).
pub(super) struct Through {
    /// The view of the blurred picture.
    pub(super) view: u32,
    /// Where in the window it begins.
    pub(super) from: [u32; 2],
    /// What a pixel of the window is on it, and the last place on it that has something.
    pub(super) pixel: [f32; 2],
    pub(super) most: [f32; 2],
}

/// The pipelines of the steps before a panel's own draw.
pub(super) struct Steps {
    pub(super) shrink: ID3D12PipelineState,
    pub(super) soften: ID3D12PipelineState,
}

/// The textures. One panel after the other uses them, and one present after the other: all of them go through one queue.
#[derive(Default)]
pub(super) struct Behind {
    taken: Option<Texture>,
    small: [Option<Texture>; 2],
    targets: Option<ID3D12DescriptorHeap>,
}

/// The format of what is blurred, for its pipelines.
pub(super) const DRAWS_INTO: DXGI_FORMAT = SOFT;

impl Behind {
    /// Room for so much; what there was goes to `old`, which has to live until the list has run.
    fn room(&mut self, device: &ID3D12Device, size: [u32; 2], format: DXGI_FORMAT, old: &mut Vec<Box<dyn Any + Send>>) -> Result<(), String> {
        let grown = |has: &Option<Texture>, size: [u32; 2], format| match has {
            Some(t) if t.format == format && t.size[0] >= size[0] && t.size[1] >= size[1] => None,
            Some(t) if t.format == format => Some([t.size[0].max(size[0]), t.size[1].max(size[1])]),
            _ => Some(size),
        };
        let mut put = |place: &mut Option<Texture>, size, format, drawn| -> Result<(), String> {
            if let Some(size) = grown(place, size, format) {
                let new = texture(device, size, format, drawn)?;
                old.extend(place.replace(new).map(|t| Box::new(t.texture) as Box<dyn Any + Send>));
            }
            Ok(())
        };
        put(&mut self.taken, size, format, false)?;
        for one in &mut self.small {
            put(one, size.map(|n| n.div_ceil(SMALLER)), SOFT, true)?;
        }
        if self.targets.is_none() {
            let desc = D3D12_DESCRIPTOR_HEAP_DESC { Type: D3D12_DESCRIPTOR_HEAP_TYPE_RTV, NumDescriptors: 2, ..Default::default() };
            // SAFETY: a plain creation.
            self.targets = Some(unsafe { device.CreateDescriptorHeap(&desc) }.map_err(err("views of what lies behind a panel"))?);
        }
        Ok(())
    }

    /// Records what is needed to look through a panel at `at`. `buffer`: the window's, `window` large, which is to be copied from now; its colours have
    /// `format`. `views`: the heap that is set and the first of the [`VIEWS`] places in it that are this panel's alone.
    ///
    /// Behind it the list has another target, another pipeline, another viewport and other constants.
    ///
    /// # Safety
    /// An open list with the present's root signature and heap; `buffer` lies as said, and it, the heap and `old` live until the list has run.
    #[allow(clippy::too_many_arguments)]
    pub(super) unsafe fn take(
        &mut self,
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList7,
        steps: &Steps,
        (buffer, format, window): (&ID3D12Resource, DXGI_FORMAT, [u32; 2]),
        (at, size, glass): ([u32; 2], [u32; 2], &Glass),
        (heap, first): (&ID3D12DescriptorHeap, u32),
        old: &mut Vec<Box<dyn Any + Send>>,
    ) -> Result<Option<Through>, String> {
        let Some((from, large)) = part(at, size, glass, window) else { return Ok(None) };
        self.room(device, large, format, old)?;
        let (Some(taken), [Some(one), Some(two)], Some(targets)) = (&self.taken, &self.small, &self.targets) else {
            return Err("nothing to look through a panel with".into());
        };
        // SAFETY: the caller's; the views are of live textures, in places nobody else has.
        unsafe {
            let begins = heap.GetCPUDescriptorHandleForHeapStart().ptr;
            let step = device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV) as usize;
            for (i, t) in [taken, one, two].into_iter().enumerate() {
                let desc = D3D12_SHADER_RESOURCE_VIEW_DESC {
                    Format: t.format,
                    ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
                    Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
                    Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 { Texture2D: D3D12_TEX2D_SRV { MipLevels: 1, ..Default::default() } },
                };
                device.CreateShaderResourceView(&t.texture, Some(&desc), D3D12_CPU_DESCRIPTOR_HANDLE { ptr: begins + step * (first as usize + i) });
            }
            // (The list keeps what a target's view says, and not the view.)
            let begins = targets.GetCPUDescriptorHandleForHeapStart().ptr;
            let step = device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_RTV) as usize;
            let target = [one, two].map(|t| {
                let view = D3D12_CPU_DESCRIPTOR_HANDLE { ptr: begins + step * usize::from(std::ptr::eq(t, two)) };
                device.CreateRenderTargetView(&t.texture, None, view);
                view
            });

            lies(list, &taken.texture, ANYHOW, FILLED);
            let place = |texture: &ID3D12Resource| D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(texture),
                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
            };
            let area = D3D12_BOX { left: from[0], top: from[1], front: 0, right: from[0] + large[0], bottom: from[1] + large[1], back: 1 };
            list.CopyTextureRegion(&place(&taken.texture), 0, 0, 0, &place(buffer), Some(&area));
            lies(list, &taken.texture, FILLED, READ);

            let small = large.map(|n| n.div_ceil(SMALLER));
            let pixel = |t: &Texture| t.size.map(|n| 1.0 / n as f32);
            let most = |t: &Texture, used: [u32; 2]| [0, 1].map(|i| (used[i] as f32 - 0.5) / t.size[i] as f32);
            list.RSSetViewports(&[D3D12_VIEWPORT { Width: small[0] as f32, Height: small[1] as f32, MaxDepth: 1.0, ..Default::default() }]);
            list.RSSetScissorRects(&[RECT { right: small[0] as i32, bottom: small[1] as i32, ..Default::default() }]);
            let draw = |(into, view), pipeline: &ID3D12PipelineState, (source, used, at): (&Texture, [u32; 2], u32), along: [f32; 2]| {
                let into: &Texture = into;
                lies(list, &into.texture, ANYHOW, DRAWN);
                let ([pw, ph], [mw, mh]) = (pixel(source), most(source, used));
                let numbers = [glass.blur / SMALLER as f32, pw, ph, mw, mh, along[0], along[1]].map(f32::to_bits);
                list.SetPipelineState(pipeline);
                list.SetGraphicsRoot32BitConstants(0, 1, (&raw const at).cast(), 0);
                list.SetGraphicsRoot32BitConstants(0, numbers.len() as u32, numbers.as_ptr().cast(), 1);
                list.OMSetRenderTargets(1, Some(&view), false, None);
                list.DrawInstanced(3, 1, 0, 0);
                lies(list, &into.texture, DRAWN, READ);
            };
            draw((one, target[0]), &steps.shrink, (taken, large, first), [0.0; 2]);
            draw((two, target[1]), &steps.soften, (one, small, first + 1), [1.0, 0.0]);
            draw((one, target[0]), &steps.soften, (two, small, first + 2), [0.0, 1.0]);
            Ok(Some(Through { view: first + 1, from, pixel: pixel(one).map(|n| n / SMALLER as f32), most: most(one, small) }))
        }
    }
}

#[test]
fn what_is_taken_reaches_as_far_as_the_blur_and_no_further_than_the_window() {
    let glass = Glass { blur: 16.0, bend: 36.0, light: false, corner: 22.0 };
    // 48 for the blur and 33 for the edge.
    assert_eq!(part([500, 400], [300, 200], &glass, [2560, 1440]), Some(([416, 316], [465, 365])));
    assert_eq!(part([10, 1300], [300, 200], &glass, [2560, 1440]), Some(([0, 1216], [391, 224])));
    assert_eq!(part([3000, 0], [300, 200], &glass, [2560, 1440]), None);
    let picture = ([440, 0], [2560, 1440]);
    assert!(!over([20, 20], [400, 700], picture) && over([20, 20], [421, 700], picture) && over([3020, 0], [10, 10], ([440, 0], [2581, 1440])));
}
