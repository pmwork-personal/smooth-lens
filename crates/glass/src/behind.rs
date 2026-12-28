// From Smooth Glass (platform/behind.rs), GPL-3.0-only, changed for Arke 2026-12-28.
//! Which windows are behind a window.
use windows::core::BOOL;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::UI::WindowsAndMessaging::*;

fn id(h: HWND) -> isize {
    h.0 as isize
}
pub type Sides = (i32, i32, i32, i32);
/// A window and its visible frame on the desktop.
pub type Place = (isize, Sides);

/// The windows under this one that reach into `area` (`left, top, right, bottom`), the lowest first. What lies under one that hides
/// everything there is left out.
pub fn below(top: HWND, area: Sides) -> Vec<Place> {
    look(area, Some(top))
}
/// The visible frame of a window on the desktop, if anybody can see it.
pub fn shown(h: HWND) -> Option<Sides> {
    unsafe {
        if !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() {
            return None;
        }
        let (mut r, mut cloaked) = (RECT::default(), 0u32);
        DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as _, size_of::<RECT>() as u32).ok()?;
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut _ as _, 4);
        (cloaked == 0 && r.right > r.left && r.bottom > r.top).then_some((r.left, r.top, r.right, r.bottom))
    }
}
fn look(area: Sides, under: Option<HWND>) -> Vec<Place> {
    struct Look {
        area: Sides,
        /// What is above this does not count.
        under: Option<HWND>,
        found: Vec<Place>,
    }
    unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
        unsafe {
            let look = &mut *(l.0 as *mut Look);
            if let Some(u) = look.under {
                if u == h {
                    look.under = None;
                }
                return true.into();
            }
            if !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() {
                return true.into();
            }
            let mut r = RECT::default();
            if DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as _, size_of::<RECT>() as u32).is_err() {
                return true.into();
            }
            // The desktop spans every monitor, but its picture only the first.
            let at = if h == GetShellWindow() { (0, 0, GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) } else { (r.left, r.top, r.right, r.bottom) };
            if !meets(at, look.area) {
                return true.into();
            }
            let mut cloaked = 0u32;
            let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut _ as _, 4);
            if cloaked != 0 {
                return true.into();
            }
            look.found.push((id(h), at));
            let ex = WINDOW_EX_STYLE(GetWindowLongW(h, GWL_EXSTYLE) as u32);
            // Such a window can be large and show next to nothing.
            let thin = [WS_EX_LAYERED, WS_EX_TRANSPARENT, WS_EX_NOREDIRECTIONBITMAP, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW].into_iter().any(|x| ex.contains(x));
            BOOL::from(thin || !hides(at, look.area))
        }
    }
    let mut look = Look { area, under, found: vec![] };
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut look as *mut _ as isize));
    }
    look.found.reverse();
    look.found
}
fn meets(a: Sides, b: Sides) -> bool {
    a.0 < b.2 && a.2 > b.0 && a.1 < b.3 && a.3 > b.1
}
fn hides(a: Sides, b: Sides) -> bool {
    a.0 <= b.0 && a.1 <= b.1 && a.2 >= b.2 && a.3 >= b.3
}

