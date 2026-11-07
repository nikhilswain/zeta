// SPDX-License-Identifier: GPL-3.0-or-later
//! Win32 pieces of the island: click-through, cursor and monitor probes, and
//! dragging shelf files out to other apps.

use std::path::PathBuf;

use windows::Win32::Foundation::{BOOL, HGLOBAL, HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint, MonitorFromWindow,
};
use windows::Win32::System::Com::{
    DVASPECT_CONTENT, FORMATETC, IDataObject, STGMEDIUM, TYMED_HGLOBAL,
};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::Win32::System::Ole::{CF_HDROP, DROPEFFECT_COPY, IDropSource};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
use windows::Win32::UI::Shell::{DROPFILES, SHCreateDataObject, SHDoDragDrop};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GetClassNameW, GetCursorPos, GetForegroundWindow, GetSystemMetrics,
    GetWindowLongPtrW, GetWindowRect, HWND_TOPMOST, SM_SWAPBUTTON, SWP_FRAMECHANGED,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowLongPtrW, SetWindowPos, WS_EX_LAYERED,
    WS_EX_TRANSPARENT,
};

const PASS_THROUGH: u32 = WS_EX_TRANSPARENT.0 | WS_EX_LAYERED.0;

/// The extended style with click-through on or off. Layered + transparent is
/// what lets clicks fall through to the windows below.
pub fn click_through_style(ex: u32, on: bool) -> u32 {
    if on {
        ex | PASS_THROUGH
    } else {
        ex & !PASS_THROUGH
    }
}

/// Let clicks fall through the window, or catch them. True when it changed.
pub fn set_click_through(hwnd: HWND, on: bool) -> bool {
    // SAFETY: style read/write on our own window.
    unsafe {
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        let want = click_through_style(ex, on);
        if want == ex {
            return false;
        }
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, want as isize);
        let _ = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
        true
    }
}

/// Post a primary-button release at (-1, -1) to our own window, for when an
/// OLE drag consumed the real one.
pub fn release_button(hwnd: HWND) {
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_LBUTTONUP};
    // Both coordinates -1, packed as two 16-bit words.
    let outside = LPARAM(0xFFFF_FFFF);
    // SAFETY: posting to our own window; no pointers are passed.
    let _ = unsafe { PostMessageW(hwnd, WM_LBUTTONUP, WPARAM(0), outside) };
}

pub fn cursor() -> (i32, i32) {
    let mut point = POINT::default();
    // SAFETY: plain out-parameter.
    let _ = unsafe { GetCursorPos(&mut point) };
    (point.x, point.y)
}

/// The primary button (left, unless the user swapped them) is held.
pub fn primary_down() -> bool {
    // SAFETY: plain reads.
    unsafe {
        let key = if GetSystemMetrics(SM_SWAPBUTTON) != 0 {
            VK_RBUTTON
        } else {
            VK_LBUTTON
        };
        GetAsyncKeyState(key.0 as i32) as u16 & 0x8000 != 0
    }
}

/// A monitor's full and work rectangles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Monitor {
    pub full: RECT,
    pub work: RECT,
}

fn monitor_info(monitor: windows::Win32::Graphics::Gdi::HMONITOR) -> Option<Monitor> {
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: cbSize is set; out-parameter on our stack.
    unsafe { GetMonitorInfoW(monitor, &mut info) }
        .as_bool()
        .then_some(Monitor {
            full: info.rcMonitor,
            work: info.rcWork,
        })
}

pub fn monitor_at(x: i32, y: i32) -> Option<Monitor> {
    // SAFETY: plain lookup.
    monitor_info(unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST) })
}

/// The window the user is working in: its monitor, rectangle and class.
#[derive(Debug, Clone)]
pub struct Foreground {
    pub monitor: Monitor,
    pub window: RECT,
    pub class: String,
}

pub fn foreground() -> Option<Foreground> {
    // SAFETY: reads of another window's rectangle and class; nothing is changed.
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_invalid() {
            return None;
        }
        let monitor = monitor_info(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST))?;
        let mut window = RECT::default();
        GetWindowRect(hwnd, &mut window).ok()?;
        let mut class = [0u16; 128];
        let len = GetClassNameW(hwnd, &mut class).max(0) as usize;
        Some(Foreground {
            monitor,
            window,
            class: String::from_utf16_lossy(&class[..len]),
        })
    }
}

/// CF_HDROP bytes: a DROPFILES header and a double-NUL-terminated wide list.
pub fn hdrop_bytes(paths: &[PathBuf]) -> Vec<u8> {
    use std::os::windows::ffi::OsStrExt;
    let header = DROPFILES {
        pFiles: std::mem::size_of::<DROPFILES>() as u32,
        pt: POINT::default(),
        fNC: BOOL(0),
        fWide: BOOL(1),
    };
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&header.pFiles.to_le_bytes());
    bytes.extend_from_slice(&header.pt.x.to_le_bytes());
    bytes.extend_from_slice(&header.pt.y.to_le_bytes());
    bytes.extend_from_slice(&header.fNC.0.to_le_bytes());
    bytes.extend_from_slice(&header.fWide.0.to_le_bytes());
    for path in paths {
        for unit in path.as_os_str().encode_wide().chain([0]) {
            bytes.extend_from_slice(&unit.to_le_bytes());
        }
    }
    bytes.extend_from_slice(&0u16.to_le_bytes());
    bytes
}

/// Start an OLE drag of `paths` (copy only). Blocks until the drop or cancel,
/// pumping messages meanwhile. True when something accepted the drop.
pub fn drag_files(hwnd: HWND, paths: &[PathBuf]) -> windows::core::Result<bool> {
    if paths.is_empty() {
        return Ok(false);
    }
    let bytes = hdrop_bytes(paths);
    // SAFETY: the global block is sized for `bytes` and handed to the data
    // object, which owns and frees it (fRelease = true).
    unsafe {
        let data: IDataObject = SHCreateDataObject(None, None, None::<&IDataObject>)?;
        let global: HGLOBAL = GlobalAlloc(GMEM_MOVEABLE, bytes.len())?;
        let target = GlobalLock(global) as *mut u8;
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), target, bytes.len());
        let _ = GlobalUnlock(global);
        let format = FORMATETC {
            cfFormat: CF_HDROP.0,
            ptd: std::ptr::null_mut(),
            dwAspect: DVASPECT_CONTENT.0,
            lindex: -1,
            tymed: TYMED_HGLOBAL.0 as u32,
        };
        let medium = STGMEDIUM {
            tymed: TYMED_HGLOBAL.0 as u32,
            u: windows::Win32::System::Com::STGMEDIUM_0 { hGlobal: global },
            pUnkForRelease: std::mem::ManuallyDrop::new(None),
        };
        data.SetData(&format, &medium, true)?;
        // No drop source of our own: the shell's default handles the buttons.
        let effect = SHDoDragDrop(hwnd, &data, None::<&IDropSource>, DROPEFFECT_COPY)?;
        Ok(effect.0 != 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn click_through_adds_and_removes_only_its_bits() {
        let base = 0x0000_0088;
        let on = click_through_style(base, true);
        assert_eq!(on, base | WS_EX_TRANSPARENT.0 | WS_EX_LAYERED.0);
        assert_eq!(click_through_style(on, false), base);
    }

    #[test]
    fn hdrop_lists_wide_paths_after_the_header() {
        let bytes = hdrop_bytes(&[PathBuf::from(r"C:\a.txt"), PathBuf::from(r"D:\b é.png")]);
        let header = std::mem::size_of::<DROPFILES>();
        assert_eq!(
            u32::from_le_bytes(bytes[0..4].try_into().unwrap()) as usize,
            header
        );
        let wide: Vec<u16> = bytes[header..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .collect();
        let text = String::from_utf16(&wide).unwrap();
        assert_eq!(text, "C:\\a.txt\0D:\\b é.png\0\0");
        let fwide = u32::from_le_bytes(bytes[16..20].try_into().unwrap());
        assert_eq!(fwide, 1);
    }

    #[test]
    fn the_cursor_is_on_some_monitor() {
        let (x, y) = cursor();
        let monitor = monitor_at(x, y).expect("a monitor");
        assert!(monitor.full.right > monitor.full.left);
        assert!(monitor.work.bottom <= monitor.full.bottom);
    }
}
