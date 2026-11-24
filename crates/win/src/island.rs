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

/// Move our own window at once, keeping its size, order and focus.
pub fn move_now(hwnd: HWND, x: i32, y: i32) {
    use windows::Win32::UI::WindowsAndMessaging::SWP_NOZORDER;
    // SAFETY: a move of our own window.
    let _ = unsafe {
        SetWindowPos(
            hwnd,
            None,
            x,
            y,
            0,
            0,
            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        )
    };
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

/// A drag of files, pictures or links is under way somewhere: the shell
/// shows its drag image in a window of this class while one is.
pub fn shell_drag_active() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, IsWindowVisible};
    // SAFETY: a lookup by class name; nothing is changed.
    unsafe {
        FindWindowW(windows::core::w!("SysDragImage"), None)
            .is_ok_and(|hwnd| IsWindowVisible(hwnd).as_bool())
    }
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
    pub maximised: bool,
}

/// The window that has the keyboard now.
pub fn foreground_window() -> Option<HWND> {
    // SAFETY: a plain query.
    let hwnd = unsafe { GetForegroundWindow() };
    (!hwnd.is_invalid()).then_some(hwnd)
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
            maximised: windows::Win32::UI::WindowsAndMessaging::IsZoomed(hwnd).as_bool(),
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
/// A shell data object carrying `paths` as CF_HDROP.
pub fn files_data_object(paths: &[PathBuf]) -> windows::core::Result<IDataObject> {
    hglobal_data_object(CF_HDROP.0, &hdrop_bytes(paths))
}

/// A data object carrying `text` as CF_UNICODETEXT.
pub fn text_data_object(text: &str) -> windows::core::Result<IDataObject> {
    let bytes: Vec<u8> = text
        .encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect();
    hglobal_data_object(windows::Win32::System::Ole::CF_UNICODETEXT.0, &bytes)
}

/// A shell data object holding `bytes` in one clipboard format.
fn hglobal_data_object(format_id: u16, bytes: &[u8]) -> windows::core::Result<IDataObject> {
    // SAFETY: an empty shell data object; it is filled below.
    let data: IDataObject = unsafe { SHCreateDataObject(None, None, None::<&IDataObject>)? };
    set_hglobal(&data, format_id, -1, bytes)?;
    Ok(data)
}

/// A data object shaped like a browser's picture drag: a name list plus the
/// file's contents, and no real file. Self-check only.
pub fn virtual_data_object(name: &str, bytes: &[u8]) -> windows::core::Result<IDataObject> {
    use windows::Win32::System::DataExchange::RegisterClipboardFormatW;
    let descriptor = crate::drop::group_descriptor(&[(name, Some(bytes.len() as u64))]);
    // SAFETY: format registration is a lookup; the data object is filled below.
    unsafe {
        let group = RegisterClipboardFormatW(windows::core::w!("FileGroupDescriptorW")) as u16;
        let contents = RegisterClipboardFormatW(windows::core::w!("FileContents")) as u16;
        let data: IDataObject = SHCreateDataObject(None, None, None::<&IDataObject>)?;
        set_hglobal(&data, group, -1, &descriptor)?;
        set_hglobal(&data, contents, 0, bytes)?;
        Ok(data)
    }
}

/// What a Chromium browser hands over for a picture inside a link: the
/// link's shortcut file, its address and the page HTML, but no picture bytes.
pub fn linked_picture_data_object(link: &str, src: &str) -> windows::core::Result<IDataObject> {
    use windows::Win32::System::DataExchange::RegisterClipboardFormatW;
    let (name, shortcut) = zeta_shelf::keep::link_file(link, None);
    let descriptor = crate::drop::group_descriptor(&[(&name, Some(shortcut.len() as u64))]);
    let mut url: Vec<u8> = link.encode_utf16().flat_map(u16::to_le_bytes).collect();
    url.extend([0, 0]);
    let fragment = format!(r#"<a href="{link}"><img src="{src}" alt=""></a>"#);
    let header = "Version:0.9\r\nStartHTML:0000000000\r\nEndHTML:0000000000\r\nStartFragment:0000000000\r\nEndFragment:0000000000\r\n";
    let before = "<html><body><!--StartFragment-->";
    let after = "<!--EndFragment--></body></html>";
    let start = header.len() + before.len();
    let end = start + fragment.len();
    let total = end + after.len();
    let html = format!(
        "Version:0.9\r\nStartHTML:{:010}\r\nEndHTML:{total:010}\r\nStartFragment:{start:010}\r\nEndFragment:{end:010}\r\n{before}{fragment}{after}",
        header.len()
    );
    // SAFETY: format registration is a lookup; the data object is filled below.
    unsafe {
        let group = RegisterClipboardFormatW(windows::core::w!("FileGroupDescriptorW")) as u16;
        let contents = RegisterClipboardFormatW(windows::core::w!("FileContents")) as u16;
        let address = RegisterClipboardFormatW(windows::core::w!("UniformResourceLocatorW")) as u16;
        let page = RegisterClipboardFormatW(windows::core::w!("HTML Format")) as u16;
        let data: IDataObject = SHCreateDataObject(None, None, None::<&IDataObject>)?;
        set_hglobal(&data, group, -1, &descriptor)?;
        set_hglobal(&data, contents, 0, &shortcut)?;
        set_hglobal(&data, address, -1, &url)?;
        set_hglobal(&data, page, -1, html.as_bytes())?;
        Ok(data)
    }
}

/// Copy `bytes` into a global block and give it to `data` under one format.
fn set_hglobal(
    data: &IDataObject,
    format_id: u16,
    index: i32,
    bytes: &[u8],
) -> windows::core::Result<()> {
    // SAFETY: the global block is sized for `bytes`; on success the data
    // object owns and frees it (fRelease = true), on failure we free it.
    unsafe {
        let global: HGLOBAL = GlobalAlloc(GMEM_MOVEABLE, bytes.len().max(1))?;
        let target = GlobalLock(global) as *mut u8;
        if target.is_null() {
            let _ = windows::Win32::Foundation::GlobalFree(global);
            return Err(windows::core::Error::from_win32());
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), target, bytes.len());
        let _ = GlobalUnlock(global);
        let format = FORMATETC {
            cfFormat: format_id,
            ptd: std::ptr::null_mut(),
            dwAspect: DVASPECT_CONTENT.0,
            lindex: index,
            tymed: TYMED_HGLOBAL.0 as u32,
        };
        let medium = STGMEDIUM {
            tymed: TYMED_HGLOBAL.0 as u32,
            u: windows::Win32::System::Com::STGMEDIUM_0 { hGlobal: global },
            pUnkForRelease: std::mem::ManuallyDrop::new(None),
        };
        if let Err(err) = data.SetData(&format, &medium, true) {
            let _ = windows::Win32::Foundation::GlobalFree(global);
            return Err(err);
        }
        Ok(())
    }
}

pub fn drag_files(hwnd: HWND, paths: &[PathBuf]) -> windows::core::Result<bool> {
    if paths.is_empty() {
        return Ok(false);
    }
    drag_data(hwnd, &files_data_object(paths)?)
}

/// Start an OLE copy drag of `data` from our window; blocks until it ends.
/// True when something accepted the drop.
pub fn drag_data(hwnd: HWND, data: &IDataObject) -> windows::core::Result<bool> {
    // SAFETY: a modal drag from our own window with a live data object.
    unsafe {
        // No drop source of our own: the shell's default handles the buttons.
        let effect = SHDoDragDrop(hwnd, data, None::<&IDropSource>, DROPEFFECT_COPY)?;
        Ok(effect.0 != 0)
    }
}

/// Hand a data object to the drop target registered on our own window, the
/// way a drag from Explorer or a browser would. Self-check only.
pub fn deliver_drop(hwnd: HWND, data: &IDataObject) -> windows::core::Result<()> {
    use windows::Win32::Foundation::POINTL;
    use windows::Win32::System::Ole::IDropTarget;
    use windows::Win32::System::SystemServices::{MK_LBUTTON, MODIFIERKEYS_FLAGS};
    use windows::Win32::UI::WindowsAndMessaging::GetPropW;
    use windows::core::Interface;
    // SAFETY: OLE keeps the registered IDropTarget for a window in this prop;
    // it is only borrowed here, on the thread that registered it.
    unsafe {
        let raw = GetPropW(hwnd, windows::core::w!("OleDropTargetInterface"));
        if raw.is_invalid() {
            return Err(windows::core::Error::new(
                windows::Win32::Foundation::E_FAIL,
                "the window has no drop target",
            ));
        }
        let target = IDropTarget::from_raw_borrowed(&raw.0)
            .cloned()
            .ok_or_else(|| {
                windows::core::Error::new(windows::Win32::Foundation::E_POINTER, "no target")
            })?;
        let point = POINTL::default();
        let mut effect = DROPEFFECT_COPY;
        target.DragEnter(data, MK_LBUTTON, point, &mut effect)?;
        target.DragOver(MK_LBUTTON, point, &mut effect)?;
        target.Drop(data, MODIFIERKEYS_FLAGS(0), point, &mut effect)?;
    }
    Ok(())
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
