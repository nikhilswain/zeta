// SPDX-License-Identifier: GPL-3.0-or-later
//! Zeta's own icons, read from the running exe's resources.
//!
//! The ids are set in `apps/zeta/build.rs`. A program without them (a test
//! binary) gets Windows' generic icon instead.

use std::sync::OnceLock;

use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyIcon, GetSystemMetrics, HICON, ICON_BIG, ICON_SMALL, IDI_APPLICATION, IMAGE_ICON,
    LR_DEFAULTCOLOR, LoadIconW, LoadImageW, SM_CXICON, SM_CXSMICON, SYSTEM_METRICS_INDEX,
    SendMessageW, WM_SETICON,
};
use windows::core::PCWSTR;

const APP: u16 = 1;
const TRAY_WHITE: u16 = 2;
const TRAY_BLACK: u16 = 3;

fn own(id: u16, metric: SYSTEM_METRICS_INDEX) -> Option<isize> {
    // SAFETY: reads a resource of this exe; the handle is kept for the
    // process's life in the callers' statics.
    unsafe {
        let size = GetSystemMetrics(metric);
        let module = HINSTANCE(GetModuleHandleW(None).ok()?.0);
        let handle = LoadImageW(
            module,
            PCWSTR(id as usize as *const u16),
            IMAGE_ICON,
            size,
            size,
            LR_DEFAULTCOLOR,
        )
        .ok()?;
        (!handle.is_invalid()).then_some(handle.0 as isize)
    }
}

fn load(id: u16, metric: SYSTEM_METRICS_INDEX) -> isize {
    own(id, metric).unwrap_or_else(|| {
        // SAFETY: a standard system icon; LoadIconW only reads.
        unsafe { LoadIconW(None, IDI_APPLICATION) }.map_or(0, |icon| icon.0 as isize)
    })
}

/// Whether this exe carries all three icons (the selftest checks it).
pub fn embedded() -> bool {
    [APP, TRAY_WHITE, TRAY_BLACK].iter().all(|id| {
        own(*id, SM_CXSMICON).is_some_and(|handle| {
            // SAFETY: destroying the icon loaded just above.
            let _ = unsafe { DestroyIcon(HICON(handle as *mut _)) };
            true
        })
    })
}

/// The icon for the notification area: the white shape on a dark taskbar,
/// the black one on a light taskbar.
pub fn tray() -> HICON {
    static WHITE: OnceLock<isize> = OnceLock::new();
    static BLACK: OnceLock<isize> = OnceLock::new();
    let handle = if crate::fluent::taskbar_light() {
        *BLACK.get_or_init(|| load(TRAY_BLACK, SM_CXSMICON))
    } else {
        *WHITE.get_or_init(|| load(TRAY_WHITE, SM_CXSMICON))
    };
    HICON(handle as *mut _)
}

/// Give one of our windows the app icon in its title bar and on the taskbar.
pub fn apply(hwnd: HWND) {
    static BIG: OnceLock<isize> = OnceLock::new();
    static SMALL: OnceLock<isize> = OnceLock::new();
    let big = *BIG.get_or_init(|| load(APP, SM_CXICON));
    let small = *SMALL.get_or_init(|| load(APP, SM_CXSMICON));
    // SAFETY: WM_SETICON to a window of this process with icons that live as
    // long as the process.
    unsafe {
        SendMessageW(hwnd, WM_SETICON, WPARAM(ICON_BIG as usize), LPARAM(big));
        SendMessageW(hwnd, WM_SETICON, WPARAM(ICON_SMALL as usize), LPARAM(small));
    }
}
