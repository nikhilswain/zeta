// SPDX-License-Identifier: GPL-3.0-or-later
//! The only crate that talks to Win32 directly.
//!
//! Everything here is user-scope: no elevation, no service control, no writes
//! outside the app's own data directory, no access to system files.
//!
//! Safety rule for this crate: every `unsafe` block is small, wrapped in a safe
//! API, and must not unwind (release builds use `panic = "abort"`).

pub mod app_icon;
pub mod apps;
pub mod clipboard;
pub mod devices;
pub mod displays;
pub mod dragscroll;
pub mod drop;
mod execution_state;
pub mod fluent;
pub mod folders;
pub mod front;
pub mod hotkeys;
pub mod icons;
pub mod install;
pub mod island;
pub mod keys;
mod layout;
pub mod media;
pub mod mic;
pub mod mixer;
pub mod monitor_focus;
mod monitors;
pub mod ocr;
pub mod open_windows;
pub mod outputs;
pub mod paste;
pub mod pick;
pub mod ports;
pub mod processes;
pub mod recorder;
pub mod screen;
pub mod scroll;
pub mod sidebuttons;
pub mod sound;
pub mod start_apps;
pub mod stats;
mod sys;
mod tray;
pub mod volume;
pub mod web;
mod window;

pub use execution_state::{AwakeMode, KeepAwake, battery_discharging};
pub use layout::{LayoutService, Outcome};
pub use monitors::{Flip, Monitor, init_process, monitor_handle_for, monitors, work_area_for};
pub use scroll::ScrollHook;
pub use sys::{ScreenInfo, idle_ms, screen_info};
pub use tray::{Tray, TrayEvent, request_quit, request_ui};
pub use window::{Window, pump_once};
/// Window handles cross into the app (Slint gives us the raw value).
pub use windows::Win32::Foundation::{HWND, RECT};

/// The registry subkey that holds the touchpad settings.
fn touchpad_key() -> windows::core::PCWSTR {
    // The subkey lives under HKCU; this is a registry path, not a file path, so
    // the audit's filesystem rule must not fire on it.
    windows::core::w!("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\PrecisionTouchpad") // safety-allow: registry subkey name
}

// Windows 11 24H2 added these actions after the windows-rs metadata version
// pinned by this project. Keep the small ABI definition here until the crate can
// be upgraded without requiring a different GNU linker toolchain.
const SPI_GETTOUCHPADPARAMETERS: u32 = 0x00AE;
const SPI_SETTOUCHPADPARAMETERS: u32 = 0x00AF;
const TOUCHPAD_PARAMETERS_VERSION_1: u32 = 1;
const TOUCHPAD_PARAMETERS_MIN_BUILD: u32 = 26027;
const TOUCHPAD_PRESENT: u32 = 1 << 0;
const SCROLL_DIRECTION_REVERSED: u32 = 1 << 9;

/// ABI layout of `TOUCHPAD_PARAMETERS_V1` from WinUser.h. The two bit-field
/// groups occupy one 32-bit word each.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
struct TouchpadParametersV1 {
    version_number: u32,
    max_supported_contacts: u32,
    legacy_touchpad_features: u32,
    device_flags: u32,
    setting_flags: u32,
    sensitivity_level: u32,
    cursor_speed: u32,
    feedback_intensity: u32,
    click_force_sensitivity: u32,
    right_click_zone_width: u32,
    right_click_zone_height: u32,
}

impl TouchpadParametersV1 {
    fn touchpad_present(self) -> bool {
        self.device_flags & TOUCHPAD_PRESENT != 0
    }

    fn scroll_direction(self) -> u32 {
        u32::from(self.setting_flags & SCROLL_DIRECTION_REVERSED != 0)
    }

    fn set_scroll_direction(&mut self, direction: u32) {
        if direction == 0 {
            self.setting_flags &= !SCROLL_DIRECTION_REVERSED;
        } else {
            self.setting_flags |= SCROLL_DIRECTION_REVERSED;
        }
    }
}

pub fn windows_build_number() -> Option<u32> {
    use windows::Wdk::System::SystemServices::RtlGetVersion;
    use windows::Win32::System::SystemInformation::OSVERSIONINFOW;

    let mut version = OSVERSIONINFOW {
        dwOSVersionInfoSize: std::mem::size_of::<OSVERSIONINFOW>() as u32,
        ..Default::default()
    };
    // SAFETY: RtlGetVersion fills the correctly sized local structure and is
    // used here because GetVersionEx can report a compatibility version.
    let status = unsafe { RtlGetVersion(&raw mut version) };
    (status.0 >= 0).then_some(version.dwBuildNumber)
}

fn dynamic_touchpad_parameters_supported() -> bool {
    windows_build_number().is_some_and(|build| build >= TOUCHPAD_PARAMETERS_MIN_BUILD)
}

/// Query the live Precision Touchpad state on Windows 11 24H2 and newer.
/// `None` means Windows could not provide a parameter block.
fn touchpad_parameters() -> Option<TouchpadParametersV1> {
    use windows::Win32::UI::WindowsAndMessaging::{
        SYSTEM_PARAMETERS_INFO_ACTION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
    };

    let mut parameters = TouchpadParametersV1 {
        version_number: TOUCHPAD_PARAMETERS_VERSION_1,
        ..Default::default()
    };
    // SAFETY: the buffer uses the documented WinUser.h ABI and remains live for
    // the call. Failure is the expected answer on pre-24H2 Windows.
    unsafe {
        SystemParametersInfoW(
            SYSTEM_PARAMETERS_INFO_ACTION(SPI_GETTOUCHPADPARAMETERS),
            std::mem::size_of::<TouchpadParametersV1>() as u32,
            Some((&raw mut parameters).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    }
    .ok()
    .map(|()| parameters)
}

fn registry_touchpad_scroll_direction() -> Option<u32> {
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

/// Set touchpad scroll direction: `0` standard, `1` reversed. New Windows
/// builds use the supported dynamic API; older builds retain the per-user
/// setting fallback used by the original prototype.
pub fn set_touchpad_scroll_direction(direction: u32) -> Result<()> {
    if direction > 1 {
        return Err(Error::Unavailable("touchpad scroll direction"));
    }

    if dynamic_touchpad_parameters_supported() {
        use windows::Win32::UI::WindowsAndMessaging::{
            SPIF_SENDCHANGE, SPIF_UPDATEINIFILE, SYSTEM_PARAMETERS_INFO_ACTION,
            SystemParametersInfoW,
        };

        let Some(mut parameters) = touchpad_parameters() else {
            return Err(Error::Unavailable("precision touchpad"));
        };
        if !parameters.touchpad_present() {
            return Err(Error::Unavailable("precision touchpad"));
        }
        parameters.set_scroll_direction(direction);
        // SAFETY: the buffer uses the documented WinUser.h ABI. UPDATEINIFILE
        // persists the user's choice and SENDCHANGE applies it immediately.
        unsafe {
            SystemParametersInfoW(
                SYSTEM_PARAMETERS_INFO_ACTION(SPI_SETTOUCHPADPARAMETERS),
                std::mem::size_of::<TouchpadParametersV1>() as u32,
                Some((&raw mut parameters).cast()),
                SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
            )
        }
        .map_err(Error::Win)?;

        let applied = touchpad_parameters().is_some_and(|current| {
            current.touchpad_present() && current.scroll_direction() == direction
        });
        return if applied {
            Ok(())
        } else {
            Err(Error::Unavailable("touchpad setting did not apply"))
        };
    }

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
    if status.0 != 0 {
        return Err(Error::Unavailable("touchpad setting"));
    }
    (registry_touchpad_scroll_direction() == Some(direction))
        .then_some(())
        .ok_or(Error::Unavailable("touchpad setting did not persist"))
}

/// The effective touchpad scroll direction: `0` standard, `1` reversed.
/// `None` means the dynamic API is available and reports no Precision Touchpad.
pub fn touchpad_scroll_direction() -> Option<u32> {
    if dynamic_touchpad_parameters_supported() {
        let parameters = touchpad_parameters()?;
        return parameters
            .touchpad_present()
            .then(|| parameters.scroll_direction());
    }

    // Before 24H2 Windows exposes no reliable presence query. A missing value
    // is nevertheless the documented default direction, not an error.
    Some(registry_touchpad_scroll_direction().unwrap_or(0))
}

/// The name of the app writing to a file, as Windows' Restart Manager
/// reports it ("Microsoft Edge"); `None` when no app has it open.
pub fn file_writer(path: &std::path::Path) -> Option<String> {
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::RestartManager::{
        CCH_RM_SESSION_KEY, RM_PROCESS_INFO, RmEndSession, RmGetList, RmRegisterResources,
        RmStartSession,
    };

    let wide = windows::core::HSTRING::from(path.as_os_str());
    let mut key = [0u16; CCH_RM_SESSION_KEY as usize + 1];
    let mut session = 0u32;
    // SAFETY: the key buffer is the documented size; the session is ended
    // on every path after it starts; the list is read into a local array.
    unsafe {
        if RmStartSession(&mut session, 0, windows::core::PWSTR(key.as_mut_ptr())) != ERROR_SUCCESS
        {
            return None;
        }
        let files = [windows::core::PCWSTR(wide.as_ptr())];
        let mut found = None;
        if RmRegisterResources(session, Some(&files), None, None) == ERROR_SUCCESS {
            let mut list = [RM_PROCESS_INFO::default(); 4];
            let (mut needed, mut count, mut reasons) = (0u32, list.len() as u32, 0u32);
            let listed = RmGetList(
                session,
                &mut needed,
                &mut count,
                Some(list.as_mut_ptr()),
                &mut reasons,
            );
            if listed == ERROR_SUCCESS && count > 0 {
                let name = &list[0].strAppName;
                let end = name.iter().position(|c| *c == 0).unwrap_or(name.len());
                found = Some(String::from_utf16_lossy(&name[..end])).filter(|n| !n.is_empty());
            }
        }
        let _ = RmEndSession(session);
        found
    }
}

/// How far local time is ahead of UTC right now, in seconds (daylight
/// saving included), to the nearest quarter hour.
pub fn utc_offset() -> i32 {
    use windows::Win32::Foundation::SYSTEMTIME;
    use windows::Win32::System::SystemInformation::{GetLocalTime, GetSystemTime};

    fn seconds(t: SYSTEMTIME) -> i64 {
        // Days from a fixed epoch are enough: only the difference counts.
        let (y, m) = if t.wMonth <= 2 {
            (i64::from(t.wYear) - 1, i64::from(t.wMonth) + 12)
        } else {
            (i64::from(t.wYear), i64::from(t.wMonth))
        };
        let days =
            365 * y + y / 4 - y / 100 + y / 400 + (153 * (m - 3) + 2) / 5 + i64::from(t.wDay);
        days * 86_400 + i64::from(t.wHour) * 3600 + i64::from(t.wMinute) * 60 + i64::from(t.wSecond)
    }
    // SAFETY: plain queries.
    let (local, utc) = unsafe { (GetLocalTime(), GetSystemTime()) };
    let raw = seconds(local) - seconds(utc);
    ((raw as f64 / 900.0).round() * 900.0) as i32
}

fn known_folder(id: &windows::core::GUID) -> Option<std::path::PathBuf> {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{KF_FLAG_DEFAULT, SHGetKnownFolderPath};

    // SAFETY: the shell allocates the string; it is copied, then freed once.
    unsafe {
        let path = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let folder = path.to_string().ok().map(std::path::PathBuf::from);
        CoTaskMemFree(Some(path.0 as *const _));
        folder.filter(|folder| folder.is_dir())
    }
}

/// The user's Downloads folder, wherever they moved it.
pub fn downloads_folder() -> Option<std::path::PathBuf> {
    known_folder(&windows::Win32::UI::Shell::FOLDERID_Downloads)
}

/// Videos\Captures, where Windows' own recordings go (it may not exist yet).
pub fn captures_folder() -> Option<std::path::PathBuf> {
    Some(known_folder(&windows::Win32::UI::Shell::FOLDERID_Videos)?.join("Captures"))
}

/// Pictures\Screenshots (where Win+Print Screen saves), or Pictures until
/// that exists.
pub fn screenshots_folder() -> Option<std::path::PathBuf> {
    use windows::Win32::UI::Shell::{FOLDERID_Pictures, FOLDERID_Screenshots};
    known_folder(&FOLDERID_Screenshots).or_else(|| known_folder(&FOLDERID_Pictures))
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
            windows::core::w!("Local\\zeta-single-instance"),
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
    already_running_named(windows::core::w!("Local\\zeta-single-instance"))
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
    /// Read-only look at the real Downloads folder: which app writes each
    /// download in progress. `cargo test -p zeta-win -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn print_download_writers() {
        let Some(folder) = super::downloads_folder() else {
            return;
        };
        println!("folder: {}", folder.display());
        for item in std::fs::read_dir(folder).unwrap().flatten() {
            let name = item.file_name().to_string_lossy().into_owned();
            if name.ends_with(".crdownload") || name.ends_with(".part") {
                println!("{name}: {:?}", super::file_writer(&item.path()));
            }
        }
    }

    use super::*;

    #[test]
    fn a_second_instance_sees_the_first_one() {
        // A unique name so the test cannot collide with a running app.
        let name = windows::core::w!("Local\\zeta-instance-test");
        assert!(!already_running_named(name), "first owner");
        assert!(
            already_running_named(name),
            "second caller sees the name taken"
        );
    }

    #[test]
    fn touchpad_parameters_match_the_documented_abi_and_bits() {
        assert_eq!(std::mem::size_of::<TouchpadParametersV1>(), 44);
        let mut parameters = TouchpadParametersV1 {
            device_flags: TOUCHPAD_PRESENT,
            ..Default::default()
        };
        assert!(parameters.touchpad_present());
        assert_eq!(parameters.scroll_direction(), 0);
        parameters.set_scroll_direction(1);
        assert_eq!(parameters.scroll_direction(), 1);
        parameters.set_scroll_direction(0);
        assert_eq!(parameters.scroll_direction(), 0);
    }

    #[test]
    fn real_windows_build_is_available() {
        assert!(windows_build_number().is_some_and(|build| build >= 10_000));
    }
}
