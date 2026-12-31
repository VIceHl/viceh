//! The mouse while the menu is open: what the window is told of it, as places of the picture. (The game hears of none of it then.)
use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::ScreenToClient;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use super::menu::Mouse;
use crate::render;

/// The menu opens. While the game had the mouse, the arrow was kept inside the window: now it may go where it likes.
pub(super) fn opened() {
    // SAFETY: a plain call.
    unsafe { ClipCursor(std::ptr::null()) };
}

/// What a message says the mouse did, and where in the picture; none for it: nothing the menu wants, but nobody else is to have it either. None at
/// all: it is not about the mouse.
///
/// On the window's own thread.
pub(super) fn message(window: isize, message: u32, wparam: usize, lparam: isize) -> Option<(Option<Mouse>, [f32; 2])> {
    let window = window as HWND;
    let what = match message {
        WM_MOUSEMOVE => Some(Mouse::Moves),
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            // (A slider is followed outside the window, too.)
            // SAFETY: the game's window, on its own thread.
            unsafe { SetCapture(window) };
            Some(Mouse::Presses)
        }
        WM_LBUTTONUP => {
            // SAFETY: a plain call.
            unsafe { ReleaseCapture() };
            Some(Mouse::LetsGo)
        }
        WM_MOUSEWHEEL => Some(Mouse::Turns(f32::from((wparam >> 16) as u16 as i16) / WHEEL_DELTA as f32)),
        WM_RBUTTONDOWN | WM_RBUTTONUP | WM_MBUTTONDOWN | WM_MBUTTONUP | WM_XBUTTONDOWN | WM_XBUTTONUP | WM_MOUSEHWHEEL => None,
        WM_SETCURSOR if (lparam & 0xffff) as u32 == HTCLIENT => {
            // SAFETY: plain calls, with a cursor of Windows' own.
            unsafe { SetCursor(LoadCursorW(std::ptr::null_mut(), IDC_ARROW)) };
            None
        }
        _ => return None,
    };
    let place = |i: u32| i32::from((lparam >> i) as u16 as i16);
    let mut at = POINT { x: place(0), y: place(16) };
    let mut client = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    // SAFETY: plain questions about the game's window.
    unsafe {
        // (The wheel says where the mouse is on the screen, everything else where in the window.)
        if message == WM_MOUSEWHEEL {
            ScreenToClient(window, &mut at);
        }
        GetClientRect(window, &mut client);
    }
    Some((what, render::place_in_picture([at.x, at.y], [client.right, client.bottom])))
}
