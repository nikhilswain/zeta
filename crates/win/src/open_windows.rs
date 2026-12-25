// SPDX-License-Identifier: GPL-3.0-or-later
//! The windows Alt+Tab would offer, front to back, and bringing one forward.

use windows::Win32::Foundation::{BOOL, HWND, LPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GW_OWNER, GWL_EXSTYLE, GetClassNameW, GetWindow, GetWindowLongW, GetWindowTextW,
    GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, SW_RESTORE, SetForegroundWindow,
    ShowWindow, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
};

use crate::{Error, Result};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenWindow {
    /// The window handle as a number, so the list can cross threads.
    pub handle: isize,
    pub title: String,
    pub pid: u32,
    /// One-based, in Monitor focus order, on multi-display desktops.
    pub display: Option<usize>,
    /// The program behind it, when Windows will say.
    pub path: Option<String>,
}

/// Desktop and taskbar windows, never switched to.
const SHELL_CLASSES: [&str; 3] = ["Progman", "WorkerW", "Shell_TrayWnd"];

/// # Safety
/// `hwnd` must be a window handle Windows just gave us.
unsafe fn switchable(hwnd: HWND) -> Option<OpenWindow> {
    // SAFETY: plain queries on the handle; every buffer is local.
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() || GetWindow(hwnd, GW_OWNER).is_ok() {
            return None;
        }
        let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        let tool = ex & WS_EX_TOOLWINDOW.0 != 0 && ex & WS_EX_APPWINDOW.0 == 0;
        if tool || ex & WS_EX_NOACTIVATE.0 != 0 {
            return None;
        }
        // Store apps' hidden frames and windows on other desktops.
        let mut cloaked = 0u32;
        let read = DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            (&raw mut cloaked).cast(),
            size_of::<u32>() as u32,
        );
        if read.is_ok() && cloaked != 0 {
            return None;
        }
        let mut class = [0u16; 64];
        let len = GetClassNameW(hwnd, &mut class);
        let class = String::from_utf16_lossy(&class[..len.max(0) as usize]);
        if SHELL_CLASSES.contains(&class.as_str()) {
            return None;
        }
        let mut title = [0u16; 512];
        let len = GetWindowTextW(hwnd, &mut title);
        let title = String::from_utf16_lossy(&title[..len.max(0) as usize])
            .trim()
            .to_string();
        if title.is_empty() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        Some(OpenWindow {
            handle: hwnd.0 as isize,
            title,
            pid,
            display: None,
            path: None,
        })
    }
}

/// Every window worth switching to, front to back, Zeta's own left out.
pub fn list() -> Vec<OpenWindow> {
    let ids = crate::monitor_focus::display_ids().unwrap_or_default();
    list_without_paths()
        .into_iter()
        .map(|mut w| {
            w.path = crate::processes::path_of(w.pid);
            if ids.len() > 1 {
                let display = crate::monitor_focus::monitor(HWND(w.handle as _));
                w.display = ids.iter().position(|id| *id == display).map(|n| n + 1);
            }
            w
        })
        .collect()
}

pub(super) fn list_without_paths() -> Vec<OpenWindow> {
    unsafe extern "system" fn each(hwnd: HWND, data: LPARAM) -> BOOL {
        // SAFETY: `data` is the Vec below, alive for the whole walk.
        let found = unsafe { &mut *(data.0 as *mut Vec<HWND>) };
        found.push(hwnd);
        BOOL(1)
    }
    let mut handles: Vec<HWND> = Vec::new();
    // SAFETY: the callback only pushes into `handles`.
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut handles as *mut Vec<HWND> as isize));
    }
    let own = std::process::id();
    handles
        .into_iter()
        // SAFETY: each handle came from EnumWindows just now.
        .filter_map(|hwnd| unsafe { switchable(hwnd) })
        .filter(|w| w.pid != own)
        .collect()
}

/// Bring a window to the front, restoring it first when it is minimised.
/// Works while one of Zeta's windows has the keyboard.
pub fn activate(handle: isize) -> Result<()> {
    let hwnd = HWND(handle as *mut _);
    // SAFETY: the handle is checked before use; these only ask Windows to
    // show and activate it.
    unsafe {
        if !IsWindow(hwnd).as_bool() {
            return Err(Error::Unavailable("that window has closed"));
        }
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        if !SetForegroundWindow(hwnd).as_bool() {
            return Err(Error::Unavailable("bringing that window forward"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn listing_windows_leaves_out_zeta_and_untitled_ones() {
        let own = std::process::id();
        for w in super::list() {
            assert_ne!(w.pid, own);
            assert!(!w.title.is_empty());
        }
    }
}
