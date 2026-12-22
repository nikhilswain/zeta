// SPDX-License-Identifier: GPL-3.0-or-later
//! Windows 11 look: Mica/Acrylic backdrops, theme and accessibility reads,
//! tray-relative placement, and overlay window styles.
//!
//! Scope notes (safety): every call targets our own windows or reads
//! per-user (HKCU) settings. Nothing is written outside our process.

use windows::Win32::Foundation::{BOOL, HWND, RECT};
use windows::Win32::Graphics::Dwm::{
    DWMWINDOWATTRIBUTE, DwmExtendFrameIntoClientArea, DwmSetWindowAttribute,
};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::Shell::{NOTIFYICONIDENTIFIER, Shell_NotifyIconGetRect};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GWL_STYLE, GetWindowLongPtrW, HWND_TOPMOST, IsIconic, SPI_GETCLIENTAREAANIMATION,
    SPI_GETHIGHCONTRAST, SPI_GETWORKAREA, SW_SHOWNOACTIVATE, SWP_FRAMECHANGED, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SetWindowLongPtrW, SetWindowPos,
    ShowWindow, SystemParametersInfoW, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_SYSMENU,
};
use windows::core::{PCWSTR, w};

use crate::{Error, Result, Tray};

/// First build with `DWMWA_SYSTEMBACKDROP_TYPE` (Windows 11 22H2).
const BACKDROP_MIN_BUILD: u32 = 22621;
const DWMWA_USE_IMMERSIVE_DARK_MODE: DWMWINDOWATTRIBUTE = DWMWINDOWATTRIBUTE(20);
const DWMWA_SYSTEMBACKDROP_TYPE: DWMWINDOWATTRIBUTE = DWMWINDOWATTRIBUTE(38);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backdrop {
    Mica,
    Acrylic,
    Opaque,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Material {
    /// The settings window.
    Window,
    /// Transient surfaces: the tray flyout.
    Flyout,
}

pub fn backdrop_for(
    material: Material,
    build: Option<u32>,
    transparency: bool,
    high_contrast: bool,
) -> Backdrop {
    let capable = build.is_some_and(|b| b >= BACKDROP_MIN_BUILD);
    if !capable || !transparency || high_contrast {
        return Backdrop::Opaque;
    }
    match material {
        Material::Window => Backdrop::Mica,
        Material::Flyout => Backdrop::Acrylic,
    }
}

/// The window must paint a transparent background for Mica/Acrylic to show.
pub fn apply_backdrop(hwnd: HWND, backdrop: Backdrop, dark: bool) -> Result<()> {
    let (kind, extend): (u32, i32) = match backdrop {
        Backdrop::Mica => (2, -1),
        Backdrop::Acrylic => (3, -1),
        Backdrop::Opaque => (1, 0),
    };
    let dark = BOOL::from(dark);
    let margins = MARGINS {
        cxLeftWidth: extend,
        cxRightWidth: extend,
        cyTopHeight: extend,
        cyBottomHeight: extend,
    };
    // SAFETY: attribute values are live locals of the documented sizes; the
    // window is ours.
    unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&raw const dark).cast(),
            size_of::<BOOL>() as u32,
        )
        .map_err(Error::Win)?;
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            (&raw const kind).cast(),
            size_of::<u32>() as u32,
        )
        .map_err(Error::Win)?;
        DwmExtendFrameIntoClientArea(hwnd, &margins).map_err(Error::Win)?;
    }
    Ok(())
}

fn personalize_dword(name: PCWSTR) -> Option<u32> {
    let mut value: u32 = 0;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: the buffer and its size describe the same u32; read only.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            name,
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut value).cast()),
            Some(&raw mut size),
        )
    };
    (status.0 == 0).then_some(value)
}

pub fn system_dark() -> bool {
    personalize_dword(w!("AppsUseLightTheme")) == Some(0)
}

/// Whether the taskbar is light ("Choose your default Windows mode").
pub fn taskbar_light() -> bool {
    personalize_dword(w!("SystemUsesLightTheme")) == Some(1)
}

/// Settings > Personalization > Colors > Transparency effects. Absent means on.
pub fn transparency_enabled() -> bool {
    personalize_dword(w!("EnableTransparency")) != Some(0)
}

pub fn high_contrast() -> bool {
    let mut info = HIGHCONTRASTW {
        cbSize: size_of::<HIGHCONTRASTW>() as u32,
        ..Default::default()
    };
    // SAFETY: `info` is sized as SPI_GETHIGHCONTRAST expects.
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            info.cbSize,
            Some((&raw mut info).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    ok.is_ok() && info.dwFlags.contains(HCF_HIGHCONTRASTON)
}

/// Settings > Accessibility > Visual effects > Animation effects.
pub fn animations_enabled() -> bool {
    let mut on = BOOL(1);
    // SAFETY: SPI_GETCLIENTAREAANIMATION writes one BOOL.
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&raw mut on).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    ok.is_err() || on.as_bool()
}

/// Screen rectangle of our notification icon, for anchoring the flyout.
pub fn tray_icon_rect(tray: &Tray) -> Option<RECT> {
    let id = NOTIFYICONIDENTIFIER {
        cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32,
        hWnd: tray.hwnd(),
        uID: crate::tray::TRAY_UID,
        ..Default::default()
    };
    // SAFETY: `id` is fully initialized; the call only reads it.
    unsafe { Shell_NotifyIconGetRect(&id) }.ok()
}

/// Bottom-right corner of the primary work area (above the taskbar).
pub fn work_area_bottom_right() -> (i32, i32) {
    let mut area = RECT::default();
    // SAFETY: SPI_GETWORKAREA writes one RECT.
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some((&raw mut area).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    if ok.is_err() {
        return (0, 0);
    }
    (area.right, area.bottom)
}

/// True when the point lies on a connected monitor; saved window positions
/// from an unplugged screen fail this.
pub fn on_screen(x: i32, y: i32) -> bool {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONULL, MonitorFromPoint};
    // SAFETY: a pure query.
    !unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONULL) }.is_invalid()
}

/// Show a folder of ours in Explorer (the settings "Open folder" button).
pub fn open_folder(path: &std::path::Path) -> Result<()> {
    if !path.is_dir() {
        return Err(Error::Unavailable("folder"));
    }
    shell_open(&windows::core::HSTRING::from(path.as_os_str()), "Explorer")
}

/// Show a file selected in its folder in Explorer.
pub fn reveal(path: &std::path::Path) -> Result<()> {
    use windows::Win32::UI::Shell::{ILCreateFromPathW, ILFree, SHOpenFolderAndSelectItems};

    let wide = windows::core::HSTRING::from(path.as_os_str());
    // SAFETY: the item list is made from a string that outlives the call and
    // freed once after it.
    unsafe {
        let item = ILCreateFromPathW(&wide);
        if item.is_null() {
            return Err(Error::Unavailable("file"));
        }
        let shown = SHOpenFolderAndSelectItems(item, None, 0);
        ILFree(Some(item));
        shown.map_err(Error::Win)
    }
}

/// Open a file with its default app.
pub fn open_path(path: &std::path::Path) -> Result<()> {
    shell_open(&windows::core::HSTRING::from(path.as_os_str()), "file")
}

/// Open a web address in the default browser; anything but http(s) is refused.
pub fn open_link(url: &str) -> Result<()> {
    let lower = url.to_ascii_lowercase();
    if !(lower.starts_with("https://") || lower.starts_with("http://")) {
        return Err(Error::Unavailable("browser"));
    }
    shell_open(&windows::core::HSTRING::from(url), "browser")
}

/// Open a Windows Settings page such as `ms-settings:devices-touchpad`.
pub fn open_uri(uri: &str) -> Result<()> {
    shell_open(&windows::core::HSTRING::from(uri), "Settings")
}

fn shell_open(target: &windows::core::HSTRING, what: &'static str) -> Result<()> {
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    // SAFETY: both strings outlive the call; ShellExecuteW only reads them.
    let result = unsafe { ShellExecuteW(None, w!("open"), target, None, None, SW_SHOWNORMAL) };
    // ShellExecute reports success as a value above 32.
    if result.0 as isize > 32 {
        Ok(())
    } else {
        Err(Error::Unavailable(what))
    }
}

/// The standard Open dialog for one program (`.exe`); `None` when cancelled.
/// Blocks, so call it off the UI thread; `owner` is the raw HWND to sit over.
pub fn pick_program(owner: isize, title: &str) -> Option<std::path::PathBuf> {
    pick_file(owner, title, "Programs (*.exe)\0*.exe\0\0")
}

/// The standard Save dialog, starting in `folder` with `name` filled in;
/// `extension` is added when the person types none. `None` when cancelled.
/// Blocks, so call it off the UI thread.
pub fn save_file(
    owner: isize,
    title: &str,
    filter: &str,
    folder: Option<&std::path::Path>,
    name: &str,
    extension: &str,
) -> Option<std::path::PathBuf> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
    use windows::Win32::UI::Controls::Dialogs::{
        GetSaveFileNameW, OFN_NOCHANGEDIR, OFN_OVERWRITEPROMPT, OFN_PATHMUSTEXIST, OPENFILENAMEW,
    };
    use windows::core::PWSTR;

    let filter: Vec<u16> = filter.encode_utf16().collect();
    let title: Vec<u16> = title.encode_utf16().chain(Some(0)).collect();
    let extension: Vec<u16> = extension.encode_utf16().chain(Some(0)).collect();
    let folder: Option<Vec<u16>> =
        folder.map(|f| f.as_os_str().encode_wide().chain(Some(0)).collect());
    let mut path = vec![0u16; 1024];
    for (slot, unit) in path.iter_mut().zip(name.encode_utf16().take(1000)) {
        *slot = unit;
    }
    let mut dialog = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: HWND(owner as *mut _),
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: PWSTR(path.as_mut_ptr()),
        nMaxFile: path.len() as u32,
        lpstrInitialDir: folder
            .as_ref()
            .map_or(PCWSTR::null(), |f| PCWSTR(f.as_ptr())),
        lpstrTitle: PCWSTR(title.as_ptr()),
        lpstrDefExt: PCWSTR(extension.as_ptr()),
        Flags: OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    // SAFETY: the dialog's shell views need COM on this thread; every buffer
    // in `dialog` outlives the modal call.
    let picked = unsafe {
        let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let picked = GetSaveFileNameW(&mut dialog).as_bool();
        if com {
            CoUninitialize();
        }
        picked
    };
    if !picked {
        return None;
    }
    let len = path.iter().position(|&c| c == 0).unwrap_or(path.len());
    Some(std::path::PathBuf::from(String::from_utf16_lossy(
        &path[..len],
    )))
}

/// The standard Open dialog for one file of `filter` (pairs of name and
/// pattern, each ending in NUL, then a final NUL); `None` when cancelled.
/// Blocks, so call it off the UI thread.
pub fn pick_file(owner: isize, title: &str, filter: &str) -> Option<std::path::PathBuf> {
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
    use windows::Win32::UI::Controls::Dialogs::{
        GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW,
    };
    use windows::core::PWSTR;

    let filter: Vec<u16> = filter.encode_utf16().collect();
    let title: Vec<u16> = title.encode_utf16().chain(Some(0)).collect();
    let mut path = vec![0u16; 1024];
    let mut dialog = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: HWND(owner as *mut _),
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: PWSTR(path.as_mut_ptr()),
        nMaxFile: path.len() as u32,
        lpstrTitle: PCWSTR(title.as_ptr()),
        Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    // SAFETY: the dialog's shell views need COM on this thread; every buffer
    // in `dialog` outlives the modal call.
    let picked = unsafe {
        let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let picked = GetOpenFileNameW(&mut dialog).as_bool();
        if com {
            CoUninitialize();
        }
        picked
    };
    if !picked {
        return None;
    }
    let len = path.iter().position(|&c| c == 0).unwrap_or(path.len());
    Some(std::path::PathBuf::from(String::from_utf16_lossy(
        &path[..len],
    )))
}

/// Suppress DWM's app-window transitions on transient surfaces. Full-monitor
/// pickers must still cover the corners of the screen.
pub fn transient(hwnd: HWND, rounded: bool) {
    use windows::Win32::Graphics::Dwm::{
        DWMWA_TRANSITIONS_FORCEDISABLED, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
        DWMWCP_ROUND,
    };
    let disable = BOOL(1);
    let corner = if rounded {
        DWMWCP_ROUND
    } else {
        DWMWCP_DONOTROUND
    };
    // SAFETY: both values live through these synchronous calls to our HWND.
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_TRANSITIONS_FORCEDISABLED,
            (&raw const disable).cast(),
            size_of_val(&disable) as u32,
        );
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&raw const corner).cast(),
            size_of_val(&corner) as u32,
        );
    }
}

/// For the tray flyout: no taskbar or Alt+Tab entry, but unlike an overlay it
/// may take focus, so Esc and clicking elsewhere reach it. It has no system
/// menu either: with the backdrop behind the whole window, Windows would
/// draw a close button in the corner that nothing answers.
pub fn make_popup(hwnd: HWND) {
    // SAFETY: style reads and writes on our own window.
    unsafe {
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        let want = (ex | WS_EX_TOOLWINDOW.0) & !(WS_EX_APPWINDOW.0 | WS_EX_NOACTIVATE.0);
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        let plain = style & !WS_SYSMENU.0;
        if want != ex || plain != style {
            SetWindowLongPtrW(hwnd, GWL_STYLE, plain as isize);
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, want as isize);
            let _ = SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_FRAMECHANGED,
            );
        }
    }
}

/// Activate one of our own windows (the flyout right after a tray click).
pub fn bring_forward(hwnd: HWND) {
    use windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow;
    // SAFETY: activation request for our own window.
    let _ = unsafe { SetForegroundWindow(hwnd) };
}

/// Left/top/right/bottom of the primary work area.
pub fn work_area() -> RECT {
    let mut area = RECT::default();
    // SAFETY: SPI_GETWORKAREA writes one RECT.
    let _ = unsafe {
        SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some((&raw mut area).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    area
}

const OVERLAY_EX: u32 = WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0 | WS_EX_TOPMOST.0;

/// Leave the window out of screen copies and recordings (Windows 10 2004
/// and later); false when Windows refused.
pub fn exclude_from_capture(hwnd: HWND) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{
        SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE,
    };
    // SAFETY: a display flag on our own window.
    unsafe { SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE).is_ok() }
}

/// No taskbar or Alt+Tab entry, never takes focus, always on top. Styles are
/// set directly: winit's own style calls would rewrite GWL_EXSTYLE.
pub fn make_overlay(hwnd: HWND) {
    guard_overlay(hwnd);
}

/// Re-assert the overlay styles after winit rewrote them, and undo a Show
/// Desktop minimize. A hidden window stays hidden: hiding is the owner's call.
/// Returns true when anything changed.
pub fn guard_overlay(hwnd: HWND) -> bool {
    // SAFETY: style reads and writes on our own window.
    unsafe {
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        let want = (ex | OVERLAY_EX) & !WS_EX_APPWINDOW.0;
        let mut changed = want != ex;
        if changed {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, want as isize);
        }
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            changed = true;
        }
        if changed {
            let _ = SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
        changed
    }
}

/// The window that has the keyboard now.
pub fn foreground_window() -> Option<HWND> {
    // SAFETY: plain query.
    let hwnd = unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() };
    (!hwnd.is_invalid()).then_some(hwnd)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backdrop_for_win11_window_is_mica() {
        assert_eq!(
            backdrop_for(Material::Window, Some(22631), true, false),
            Backdrop::Mica
        );
    }

    #[test]
    fn backdrop_for_flyout_is_acrylic() {
        assert_eq!(
            backdrop_for(Material::Flyout, Some(26200), true, false),
            Backdrop::Acrylic
        );
    }

    #[test]
    fn backdrop_for_transparency_off_is_opaque() {
        assert_eq!(
            backdrop_for(Material::Window, Some(22631), false, false),
            Backdrop::Opaque
        );
    }

    #[test]
    fn backdrop_for_high_contrast_is_opaque() {
        assert_eq!(
            backdrop_for(Material::Flyout, Some(22631), true, true),
            Backdrop::Opaque
        );
    }

    #[test]
    fn backdrop_for_win10_is_opaque() {
        assert_eq!(
            backdrop_for(Material::Window, Some(19045), true, false),
            Backdrop::Opaque
        );
    }

    #[test]
    fn far_away_point_is_off_screen() {
        assert!(!on_screen(-1_000_000, -1_000_000));
    }

    #[test]
    fn backdrop_for_unknown_build_is_opaque() {
        assert_eq!(
            backdrop_for(Material::Window, None, true, false),
            Backdrop::Opaque
        );
    }
}
