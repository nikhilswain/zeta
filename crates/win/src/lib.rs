// SPDX-License-Identifier: GPL-3.0-or-later
//! The only crate that talks to Win32 directly.
//!
//! Everything here is user-scope: no elevation, no service control, no writes
//! outside the app's own data directory, no access to system files.
//!
//! Safety rule for this crate: every `unsafe` block is small, wrapped in a safe
//! API, and must not unwind (release builds use `panic = "abort"`).

pub mod clipboard;
mod execution_state;
pub mod hotkeys;
mod layout;
mod monitors;
pub mod panel;
pub mod scroll;
mod sys;
mod tray;
mod window;

pub use execution_state::{AwakeMode, KeepAwake};
pub use layout::{LayoutService, Outcome};
pub use monitors::{Flip, Monitor, init_process, monitor_handle_for, monitors, work_area_for};
pub use panel::{PanelModel, focus_existing as focus_panel, run as run_panel};
pub use scroll::ScrollHook;
pub use sys::{ScreenInfo, screen_info};
pub use tray::{Tray, TrayEvent};
pub use window::{Window, pump_once, show_text};

/// The registry subkey that holds the touchpad settings.
fn touchpad_key() -> windows::core::PCWSTR {
    // The subkey lives under HKCU; this is a registry path, not a file path, so
    // the audit's filesystem rule must not fire on it.
    windows::core::w!("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\PrecisionTouchpad") // safety-allow: registry subkey name
}

/// Write the touchpad scroll direction Windows stores: `0` standard, `1`
/// reversed. The Settings app writes this same value, so the two agree.
pub fn set_touchpad_scroll_direction(direction: u32) -> Result<()> {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RegSetKeyValueW};

    let bytes = direction.to_le_bytes();
    // SAFETY: the buffer and its length describe the same u32; only this value
    // in this one key is touched.
    let status = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            touchpad_key(),
            windows::core::w!("ScrollDirection"),
            4, // REG_DWORD
            Some(bytes.as_ptr().cast()),
            bytes.len() as u32,
        )
    };
    if status.0 == 0 {
        Ok(())
    } else {
        Err(Error::Unavailable("touchpad setting"))
    }
}

/// The touchpad scroll direction Windows has stored, as the raw registry value:
/// `0` standard, `1` reversed. `None` when the value is missing (no precision
/// touchpad, or a build that stores it elsewhere).
pub fn touchpad_scroll_direction() -> Option<u32> {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};

    let mut value: u32 = 0;
    let mut size = std::mem::size_of::<u32>() as u32;
    // SAFETY: the buffer and its size describe the same u32; the call only reads.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            touchpad_key(),
            windows::core::w!("ScrollDirection"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut value).cast()),
            Some(&raw mut size),
        )
    };
    (status.0 == 0).then_some(value)
}

/// Open a Windows settings page (or any URI) with the default handler.
pub fn open_settings(uri: &str) -> Result<()> {
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let uri = windows::core::HSTRING::from(uri);
    let operation = windows::core::w!("open");
    // SAFETY: strings live for the call; the shell opens the URI for the user.
    let result = unsafe {
        ShellExecuteW(
            None,
            operation,
            &uri,
            windows::core::PCWSTR::null(),
            windows::core::PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    // ShellExecuteW returns a value above 32 on success.
    if result.0 as usize <= 32 {
        Err(Error::Unavailable("settings page"))
    } else {
        Ok(())
    }
}

/// True when a tray instance is running. Unlike [`already_running`] this does
/// not create or take the mutex, so a panel can ask without blocking a later
/// tray from starting.
pub fn tray_running() -> bool {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::OpenMutexW;

    // SAFETY: opening an existing named mutex; absent is a normal answer.
    let Ok(handle) = (unsafe {
        OpenMutexW(
            // SYNCHRONIZE; the named constant is not exported in this feature set.
            windows::Win32::System::Threading::SYNCHRONIZATION_ACCESS_RIGHTS(0x0010_0000),
            false,
            windows::core::w!("Local\\zed-single-instance"),
        )
    }) else {
        return false;
    };
    // SAFETY: closing the handle we just opened.
    let _ = unsafe { CloseHandle(handle) };
    true
}

/// True when another copy of this app already owns the per-user mutex. A second
/// instance would fight the first one for the same global hotkeys.
pub fn already_running() -> bool {
    already_running_named(windows::core::w!("Local\\zed-single-instance"))
}

fn already_running_named(name: windows::core::PCWSTR) -> bool {
    use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError};
    use windows::Win32::System::Threading::CreateMutexW;

    // SAFETY: a named per-user mutex; the handle is kept for the process
    // lifetime so the name stays taken.
    match unsafe { CreateMutexW(None, false, name) } {
        Ok(handle) => {
            // SAFETY: creating the mutex may set the last-error value.
            let exists = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
            if exists {
                // SAFETY: closing a handle we just opened.
                let _ = unsafe { CloseHandle(handle) };
            } else {
                // Deliberately never closed: the name must stay taken until this
                // process exits, and the kernel owns the object, not the number.
            }
            exists
        }
        Err(_) => false,
    }
}

/// Errors from the Win32 layer.
#[derive(Debug)]
pub enum Error {
    /// A Win32 call reported a failure.
    Win(windows::core::Error),
    /// A Win32 call returned a null/invalid handle without setting an error.
    Unavailable(&'static str),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Win(err) => write!(f, "win32: {err}"),
            Error::Unavailable(what) => write!(f, "{what} is unavailable"),
        }
    }
}

impl std::error::Error for Error {}

impl From<windows::core::Error> for Error {
    fn from(err: windows::core::Error) -> Self {
        Error::Win(err)
    }
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_instance_sees_the_first_one() {
        // A unique name so the test cannot collide with a running app.
        let name = windows::core::w!("Local\\zed-instance-test");
        assert!(!already_running_named(name), "first owner");
        assert!(
            already_running_named(name),
            "second caller sees the name taken"
        );
    }
}
