// SPDX-License-Identifier: GPL-3.0-or-later
//! Monitor layout and the one coordinate flip the layout crate needs.
//!
//! Win32 reports rectangles top-down relative to the virtual screen; the layout
//! crate uses the CoreGraphics bottom-left convention. `Flip` is an involution:
//! converting twice returns the input, so a rect can round-trip through the
//! pure math without accumulating error.

use windows::Win32::Foundation::{BOOL, LPARAM, RECT, TRUE};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITOR_DEFAULTTOPRIMARY, MONITORINFO,
    MonitorFromWindow,
};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, SM_CYVIRTUALSCREEN, SM_YVIRTUALSCREEN,
};

use crate::window::Window;
use crate::{Error, Result};
use zeta_layout::Rect;

/// Converts between top-down and bottom-left coordinates for this desktop.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Flip {
    bottom: f64,
}

impl Flip {
    pub fn current() -> Self {
        // SAFETY: pure queries.
        let (top, height) = unsafe {
            (
                GetSystemMetrics(SM_YVIRTUALSCREEN),
                GetSystemMetrics(SM_CYVIRTUALSCREEN),
            )
        };
        Self {
            bottom: f64::from(top + height),
        }
    }

    /// Top-down (Win32) to bottom-left (layout crate).
    pub fn to_layout(self, r: Rect) -> Rect {
        Rect::new(r.x, self.bottom - (r.y + r.h), r.w, r.h)
    }

    /// Bottom-left (layout crate) to top-down (Win32).
    pub fn to_screen(self, r: Rect) -> Rect {
        self.to_layout(r)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Monitor {
    pub handle: isize,
    /// Work area in layout coordinates (bottom-left origin).
    pub work: Rect,
    pub primary: bool,
}

/// Every monitor, in enumeration order.
pub fn monitors() -> Result<Vec<Monitor>> {
    let mut found: Vec<Monitor> = Vec::new();
    // SAFETY: the callback only appends to `found`, which outlives the call.
    unsafe {
        EnumDisplayMonitors(None, None, Some(collect), LPARAM((&raw mut found) as isize)).ok()?;
    }
    if found.is_empty() {
        return Err(Error::Unavailable("display monitor"));
    }
    Ok(found)
}

unsafe extern "system" fn collect(monitor: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
    // SAFETY: `data` is the `Vec<Monitor>` pointer passed to EnumDisplayMonitors.
    let found = unsafe { &mut *(data.0 as *mut Vec<Monitor>) };
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: `info` is a live local of the size we just declared.
    if unsafe { GetMonitorInfoW(monitor, &raw mut info) }.as_bool() {
        found.push(Monitor {
            handle: monitor.0 as isize,
            work: Flip::current().to_layout(Rect::new(
                f64::from(info.rcWork.left),
                f64::from(info.rcWork.top),
                f64::from(info.rcWork.right - info.rcWork.left),
                f64::from(info.rcWork.bottom - info.rcWork.top),
            )),
            // MONITORINFOF_PRIMARY; the constant lives outside this feature set.
            primary: info.dwFlags & 1 != 0,
        });
    }
    TRUE
}

/// Work area of the monitor a window sits on (or the primary one).
pub fn work_area_for(window: &Window) -> Result<Rect> {
    let flip = Flip::current();
    // SAFETY: `window.hwnd()` is a live handle owned by the caller.
    let monitor = unsafe { MonitorFromWindow(window.hwnd(), MONITOR_DEFAULTTOPRIMARY) };
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: as above; the struct is a live local.
    if !unsafe { GetMonitorInfoW(monitor, &raw mut info) }.as_bool() {
        return Err(Error::Unavailable("monitor info"));
    }
    Ok(flip.to_layout(Rect::new(
        f64::from(info.rcWork.left),
        f64::from(info.rcWork.top),
        f64::from(info.rcWork.right - info.rcWork.left),
        f64::from(info.rcWork.bottom - info.rcWork.top),
    )))
}

/// Monitor handle of a window, for display transfers.
pub fn monitor_handle_for(window: &Window) -> isize {
    // SAFETY: pure lookup.
    unsafe { MonitorFromWindow(window.hwnd(), MONITOR_DEFAULTTOPRIMARY) }.0 as isize
}

/// Opt into per-monitor DPI once per process. Without it Windows virtualises
/// coordinates and multi-monitor placement drifts.
pub fn init_process() {
    // SAFETY: process-wide, user-scope setting; failure means it was already
    // set (ERROR_ACCESS_DENIED) or the OS is older, both harmless here.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flip_is_an_involution() {
        let flip = Flip::current();
        let top_down = Rect::new(100.0, 40.0, 800.0, 500.0);
        assert_eq!(flip.to_screen(flip.to_layout(top_down)), top_down);
    }

    #[test]
    fn at_least_one_monitor_with_a_sane_work_area() {
        let monitors = monitors().expect("monitors");
        assert!(!monitors.is_empty());
        assert!(
            monitors.iter().any(|m| m.primary),
            "a primary monitor exists"
        );
        for monitor in &monitors {
            assert!(monitor.work.w > 80.0 && monitor.work.h > 80.0);
        }
    }

    #[test]
    fn work_area_matches_the_window_monitor() {
        init_process();
        let window = Window::create_own(
            "Zeta monitor test",
            Rect::new(0.0, 0.0, 400.0, 300.0),
            false,
        )
        .expect("own window");
        let work = work_area_for(&window).expect("work area");
        let monitors = monitors().expect("monitors");
        assert!(monitors.iter().any(|m| m.work == work));
        window.destroy_own().expect("destroy");
    }
}
