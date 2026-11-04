// SPDX-License-Identifier: GPL-3.0-or-later
//! Read-only system queries. Nothing here changes state.

use windows::Win32::Foundation::RECT;
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, SM_CMONITORS, SPI_GETWORKAREA, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
    SystemParametersInfoW,
};

use crate::{Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScreenInfo {
    pub monitors: i32,
    /// Work area of the primary monitor, excluding taskbar and docked bars.
    pub work_area: (i32, i32, i32, i32),
    pub uptime_ms: u64,
}

/// Snapshot used by `--selftest`: it proves the user32/kernel32 calls work
/// without asking for any privilege.
pub fn screen_info() -> Result<ScreenInfo> {
    let mut rect = RECT::default();
    // SAFETY: `rect` is a live local; SPI_GETWORKAREA only reads.
    unsafe {
        SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some((&raw mut rect).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )?
    };

    // SAFETY: both calls are pure queries.
    let monitors = unsafe { GetSystemMetrics(SM_CMONITORS) };
    let uptime_ms = unsafe { GetTickCount64() };

    if monitors == 0 {
        return Err(Error::Unavailable("monitor count"));
    }

    Ok(ScreenInfo {
        monitors,
        work_area: (
            rect.left,
            rect.top,
            rect.right - rect.left,
            rect.bottom - rect.top,
        ),
        uptime_ms,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_at_least_one_monitor_and_a_sane_work_area() {
        let info = screen_info().expect("screen info");
        assert!(info.monitors >= 1);
        assert!(info.work_area.2 > 0, "work area width");
        assert!(info.work_area.3 > 0, "work area height");
        assert!(info.uptime_ms > 0);
    }
}
