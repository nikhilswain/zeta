// SPDX-License-Identifier: GPL-3.0-or-later
//! Thin window surface: read a frame, write a frame, inspect what we are
//! allowed to touch.
//!
//! Tier-4 rules that live here: only the *foreground* window is ever targeted,
//! our own process is never a target for placement, and every write is a
//! `SetWindowPos` with `SWP_NOACTIVATE | SWP_NOZORDER` so a placement can never
//! raise, activate or reorder someone else's window.

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GWL_STYLE,
    GetForegroundWindow, GetWindowLongW, GetWindowRect, GetWindowThreadProcessId, IsWindow,
    IsWindowVisible, MSG, PM_REMOVE, PeekMessageW, RegisterClassW, SW_SHOWNOACTIVATE,
    SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos, ShowWindow, TranslateMessage, WM_QUIT, WNDCLASSW,
    WS_OVERLAPPEDWINDOW, WS_THICKFRAME,
};

use crate::Error;
use crate::Result;
use crate::monitors::Flip;
use zeta_layout::Rect;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Window {
    hwnd: HWND,
}

impl Window {
    pub(crate) fn hwnd(self) -> HWND {
        self.hwnd
    }

    /// Stable identity for the placement journal.
    pub fn id(self) -> isize {
        self.hwnd.0 as isize
    }

    /// The window the user is working in, or `None`.
    pub fn foreground() -> Option<Self> {
        // SAFETY: pure query.
        let hwnd = unsafe { GetForegroundWindow() };
        (!hwnd.is_invalid()).then_some(Self { hwnd })
    }

    pub fn still_exists(self) -> bool {
        // SAFETY: pure query.
        unsafe { IsWindow(self.hwnd).as_bool() }
    }

    pub fn is_visible(self) -> bool {
        // SAFETY: pure query.
        unsafe { IsWindowVisible(self.hwnd).as_bool() }
    }

    pub fn is_own_process(self) -> bool {
        let mut pid = 0u32;
        // SAFETY: `pid` is a live local.
        unsafe { GetWindowThreadProcessId(self.hwnd, Some(&raw mut pid)) };
        // SAFETY: pure query.
        pid == unsafe { GetCurrentProcessId() }
    }

    /// Windows without a thick frame cannot be resized; placements skip them.
    pub fn is_resizable(self) -> bool {
        // SAFETY: pure query; GWL_STYLE returns the style bits.
        let style = unsafe { GetWindowLongW(self.hwnd, GWL_STYLE) } as u32;
        style & WS_THICKFRAME.0 != 0
    }

    /// Window frame in layout coordinates (bottom-left origin).
    pub fn frame(self) -> Result<Rect> {
        let mut rect = RECT::default();
        // SAFETY: `rect` is a live local.
        unsafe { GetWindowRect(self.hwnd, &raw mut rect) }.map_err(Error::Win)?;
        Ok(Flip::current().to_layout(Rect::new(
            f64::from(rect.left),
            f64::from(rect.top),
            f64::from(rect.right - rect.left),
            f64::from(rect.bottom - rect.top),
        )))
    }

    /// Move/resize without activating or reordering the window.
    pub fn set_frame(self, frame: Rect) -> Result<()> {
        let top_down = Flip::current().to_screen(frame);
        // SAFETY: a plain `SetWindowPos` on a handle the caller has already
        // chosen; no z-order, no activation.
        unsafe {
            SetWindowPos(
                self.hwnd,
                None,
                top_down.x.round() as i32,
                top_down.y.round() as i32,
                top_down.w.round() as i32,
                top_down.h.round() as i32,
                SWP_NOACTIVATE | SWP_NOZORDER,
            )
        }
        .map_err(Error::Win)
    }

    /// Our own window, used by the smoke tests and by `--layout-smoke`.
    pub fn create_own(title: &str, frame: Rect, visible: bool) -> Result<Self> {
        // SAFETY: returns this process's module handle; no arguments to get wrong.
        let instance = unsafe { windows::Win32::System::LibraryLoader::GetModuleHandleW(None) }
            .map_err(Error::Win)?;
        let instance = windows::Win32::Foundation::HINSTANCE(instance.0);
        let class = windows::core::w!("ZetaOwnWindow");

        // SAFETY: our own window uses the default handler for every message.
        unsafe extern "system" fn default_proc(
            hwnd: HWND,
            msg: u32,
            wparam: windows::Win32::Foundation::WPARAM,
            lparam: windows::Win32::Foundation::LPARAM,
        ) -> windows::Win32::Foundation::LRESULT {
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }

        let window_class = WNDCLASSW {
            lpfnWndProc: Some(default_proc),
            hInstance: instance,
            lpszClassName: class,
            ..Default::default()
        };
        // SAFETY: a well-formed class; registering an existing one is fine.
        unsafe { RegisterClassW(&window_class) };

        let top_down = Flip::current().to_screen(frame);
        let wide: Vec<u16> = title.encode_utf16().chain([0]).collect();
        // SAFETY: pointers valid for the call; no parent, no menu.
        let hwnd = unsafe {
            CreateWindowExW(
                Default::default(),
                class,
                windows::core::PCWSTR(wide.as_ptr()),
                WS_OVERLAPPEDWINDOW,
                top_down.x.round() as i32,
                top_down.y.round() as i32,
                top_down.w.round() as i32,
                top_down.h.round() as i32,
                None,
                None,
                instance,
                None,
            )
        }
        .map_err(Error::Win)?;

        if visible {
            // SAFETY: showing our own window without stealing focus.
            let _ = unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE) };
        }
        Ok(Self { hwnd })
    }

    /// Destroy a window this process created.
    pub fn destroy_own(self) -> Result<()> {
        if !self.is_own_process() {
            return Err(Error::Unavailable("window ownership"));
        }
        // SAFETY: the caller established that the window belongs to us.
        unsafe { DestroyWindow(self.hwnd) }.map_err(Error::Win)
    }
}

/// Show text in a plain message box. Used by the clipboard viewer until a real
/// panel exists; it is our own window and owns nothing.
pub fn show_text(title: &str, body: &str) {
    use windows::Win32::UI::WindowsAndMessaging::{MB_ICONINFORMATION, MB_OK, MessageBoxW};

    let title: Vec<u16> = title.encode_utf16().chain([0]).collect();
    let body: Vec<u16> = body.encode_utf16().chain([0]).collect();
    // SAFETY: both strings are null-terminated and live for the call.
    unsafe {
        MessageBoxW(
            None,
            windows::core::PCWSTR(body.as_ptr()),
            windows::core::PCWSTR(title.as_ptr()),
            MB_OK | MB_ICONINFORMATION,
        );
    }
}

/// Drain the thread's message queue once. Returns `false` on `WM_QUIT`.
pub fn pump_once() -> bool {
    let mut message = MSG::default();
    // SAFETY: `message` is a live local.
    unsafe {
        while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
            if message.message == WM_QUIT {
                return false;
            }
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use zeta_layout::Rect;

    #[test]
    fn own_hidden_window_round_trips_a_frame() {
        crate::monitors::init_process();
        let window = Window::create_own("Zeta test", Rect::new(120.0, 150.0, 800.0, 500.0), false)
            .expect("own window");
        assert!(window.is_own_process());
        assert!(window.is_resizable());

        let start = window.frame().expect("frame");
        assert_eq!(
            (start.x, start.y, start.w, start.h),
            (120.0, 150.0, 800.0, 500.0)
        );

        let moved = Rect::new(200.0, 240.0, 640.0, 480.0);
        window.set_frame(moved).expect("set frame");
        assert_eq!(window.frame().expect("frame"), moved);

        window.destroy_own().expect("destroy");
    }

    #[test]
    fn targets_are_never_taken_from_our_own_process() {
        let window = Window::create_own("Zeta test", Rect::new(0.0, 0.0, 400.0, 300.0), false)
            .expect("own window");
        assert!(window.is_own_process());
        assert!(window.still_exists());
        window.destroy_own().expect("destroy");
        assert!(!window.still_exists());
    }
}
