//! Smooth Glass: a layer of somebody else right under a window's own, made on another thread.
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        Graphics::Dxgi::IDXGISwapChain1,
        UI::WindowsAndMessaging::{GetPropW, PostMessageW, WM_USER},
    },
    core::w,
};

pub(crate) const WM_GPUI_GLASS: u32 = WM_USER + 40;

struct Layer(Option<IDXGISwapChain1>);
// SAFETY: a swap chain may be used from any thread, one at a time. This one is only handed over, and then shown.
unsafe impl Send for Layer {}

static WAITING: parking_lot::Mutex<Vec<(isize, Layer)>> = parking_lot::Mutex::new(Vec::new());

/// Shows what is on this swap chain under everything the window draws, from its top left corner. `None`: nothing. From any
/// thread. A window with the property `ArkeGlass` is solid black where it draws nothing, until it has such a layer.
pub fn put_glass(window: isize, layer: Option<IDXGISwapChain1>) {
    {
        let mut all = WAITING.lock();
        all.retain(|w| w.0 != window);
        all.push((window, Layer(layer)));
    }
    let _ = unsafe { PostMessageW(Some(HWND(window as _)), WM_GPUI_GLASS, WPARAM(0), LPARAM(0)) };
}

/// The layer that waits for this window, if there is news.
pub(crate) fn take_glass(window: HWND) -> Option<Option<IDXGISwapChain1>> {
    let mut all = WAITING.lock();
    let at = all.iter().position(|w| w.0 == window.0 as isize)?;
    Some(all.swap_remove(at).1.0)
}

pub(crate) fn wants_glass(window: HWND) -> bool {
    !unsafe { GetPropW(window, w!("ArkeGlass")) }.is_invalid()
}
