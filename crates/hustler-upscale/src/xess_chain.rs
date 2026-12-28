//! Intel's frames between frames: its library makes the window's buffers itself, and shows what it makes at each present (`larp-gpu/src/xefg.rs`).
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct3D12::{D3D12_RESOURCE_STATES, ID3D12CommandQueue, ID3D12Device, ID3D12GraphicsCommandList, ID3D12Resource};
use windows::Win32::Graphics::Dxgi::{DXGI_SWAP_CHAIN_DESC1, IDXGIFactory2, IDXGISwapChain3};

use crate::xefg;

/// The window's buffers by Intel, if [`crate::choice::want_xess_pictures`] asks for that; none: they are made as usual.
pub fn buffers(factory: &IDXGIFactory2, device: &ID3D12Device, queue: &ID3D12CommandQueue, window: HWND, desc: &DXGI_SWAP_CHAIN_DESC1) -> Option<IDXGISwapChain3> {
    let made = xefg::swap_chain(factory, device, queue, window, desc);
    HAS.store(made.is_some(), Relaxed);
    made
}

static HAS: AtomicBool = AtomicBool::new(false);

/// Whether it has the window. (The library's own part is not asked: it takes the player's choice at the first question, whenever that comes.)
pub fn has_the_window() -> bool {
    HAS.load(Relaxed)
}

/// Tells it of the frame that is shown next, in the list that draws it: `picture` without the interface, in `state`; it lies in the window's buffer from
/// `at` on, `size` large, and `alone`: it covers all of it. The answer has to be there until the card is through with the list.
pub fn tag(list: &ID3D12GraphicsCommandList, picture: &ID3D12Resource, state: D3D12_RESOURCE_STATES, at: [u32; 2], size: [u32; 2], alone: bool) -> Option<[ID3D12Resource; 2]> {
    xefg::tag(list, picture, state, (at, size), !alone)
}

pub fn before_present() {
    xefg::before_present();
}

pub fn after_present() {
    xefg::after_present();
}

/// How many pictures the last present showed; nought: only the game's.
pub fn pictures() -> u32 {
    crate::dlssfg::OBSERVED.pictures()
}
