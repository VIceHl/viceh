//! Whether the card's driver compiles one finished program with the root signature this renderer gives it, before the program goes into
//! the pack: `hustler prepare` takes a program of another source of programs only when it does (`crates/hustler-prepare/src/source.rs`).
//!
//! Only compute programs are compiled here: they make a pipeline alone. A program of another stage needs the rest of its pipeline, so it
//! is refused, and the program made from the player's copy stays.
use std::sync::OnceLock;

use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::*;

use super::bindings::Bindings;
use super::desc::Stage;
use super::rootsig;
use crate::d3d::err;

/// The device of the first card that is not Windows' software one: the card `hustler prepare` translates for.
struct Device(ID3D12Device);
// SAFETY: a D3D12 device is free-threaded.
unsafe impl Send for Device {}
// SAFETY: as above.
unsafe impl Sync for Device {}

fn device() -> Result<&'static ID3D12Device, String> {
    static DEVICE: OnceLock<Result<Device, String>> = OnceLock::new();
    DEVICE
        .get_or_init(|| {
            // SAFETY: plain creations and queries, nothing kept beyond them but the device.
            unsafe {
                let factory: IDXGIFactory1 = CreateDXGIFactory1().map_err(err("a DXGI factory"))?;
                for index in 0..32 {
                    let Ok(card) = factory.EnumAdapters1(index) else { break };
                    let said = card.GetDesc1().map_err(err("a card's description"))?;
                    if said.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
                        continue;
                    }
                    let mut device: Option<ID3D12Device> = None;
                    D3D12CreateDevice(&card, D3D_FEATURE_LEVEL_12_0, &mut device).map_err(err("a Direct3D 12 device"))?;
                    return device.map(Device).ok_or_else(|| "no Direct3D 12 device".to_owned());
                }
                Err("no graphics card".to_owned())
            }
        })
        .as_ref()
        .map(|d| &d.0)
        .map_err(Clone::clone)
}

/// Compiles the compute program `code` with the root signature its binding data `face` (the pack's) gives it. An error says why not.
pub fn compiles(face: &[u8], code: &[u8]) -> Result<(), String> {
    let bindings = Bindings::read(face)?;
    if bindings.stage != Stage::Compute {
        return Err("only compute programs are compiled before they go into the pack".into());
    }
    let signature = rootsig::build(&[(Stage::Compute, &bindings)], false, false)?;
    let device = device()?;
    // SAFETY: descriptions that live for the calls; the code stays where it is until the pipeline is made.
    unsafe {
        let root: ID3D12RootSignature = device.CreateRootSignature(0, &signature.bytes).map_err(err("its root signature"))?;
        let mut desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
            pRootSignature: std::mem::ManuallyDrop::new(Some(root)),
            CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
            ..Default::default()
        };
        let made = device.CreateComputePipelineState::<ID3D12PipelineState>(&desc);
        std::mem::ManuallyDrop::drop(&mut desc.pRootSignature);
        made.map(|_| ()).map_err(err("its pipeline"))
    }
}

#[cfg(test)]
mod tests {
    use super::super::bindings::tests::{Data, PIXEL};

    /// A program of another stage, or binding data that does not read, is refused before any card is asked.
    #[test]
    fn a_program_that_is_not_compute_is_refused() {
        assert_eq!(super::compiles(&Data::of(PIXEL).written(), b"DXBC").unwrap_err(), "only compute programs are compiled before they go into the pack");
        assert!(super::compiles(b"VSH5 and nonsense", b"DXBC").is_err());
    }
}
