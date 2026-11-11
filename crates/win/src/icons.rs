// SPDX-License-Identifier: GPL-3.0-or-later
//! The shell's icon for a file, folder or app, as pixels, for the launcher.

use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC, GetDIBits,
    GetObjectW, HBITMAP, HGDIOBJ, ReleaseDC,
};
use windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES;
use windows::Win32::UI::Shell::{SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGetFileInfoW};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, ICONINFO};

/// Width, height and top-down RGBA pixels (not premultiplied).
pub struct Icon {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

pub fn file_icon(path: &std::path::Path) -> Option<Icon> {
    let wide = windows::core::HSTRING::from(path.as_os_str());
    let mut info = SHFILEINFOW::default();
    // SAFETY: the out-struct is ours and sized; the icon it returns is
    // destroyed below, and the bitmaps GetIconInfo makes are deleted.
    unsafe {
        let found = SHGetFileInfoW(
            &wide,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            Some(&mut info),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON,
        );
        if found == 0 || info.hIcon.is_invalid() {
            return None;
        }
        let mut parts = ICONINFO::default();
        let got = GetIconInfo(info.hIcon, &mut parts).is_ok();
        let icon = if got && !parts.hbmColor.is_invalid() {
            read_bitmap(parts.hbmColor)
        } else {
            None
        };
        if !parts.hbmColor.is_invalid() {
            let _ = DeleteObject(parts.hbmColor);
        }
        if !parts.hbmMask.is_invalid() {
            let _ = DeleteObject(parts.hbmMask);
        }
        let _ = DestroyIcon(info.hIcon);
        icon
    }
}

/// # Safety
/// `bitmap_handle` must be a valid bitmap not selected into a DC.
pub(crate) unsafe fn read_bitmap(bitmap_handle: HBITMAP) -> Option<Icon> {
    let mut bitmap = BITMAP::default();
    // SAFETY: reading the bitmap's header into a struct of its size.
    let size = unsafe {
        GetObjectW(
            HGDIOBJ(bitmap_handle.0),
            std::mem::size_of::<BITMAP>() as i32,
            Some((&mut bitmap as *mut BITMAP).cast()),
        )
    };
    let (width, height) = (bitmap.bmWidth, bitmap.bmHeight);
    if size == 0 || width <= 0 || height <= 0 || width > 256 || height > 256 {
        return None;
    }
    let mut bgra = vec![0u8; (width * height * 4) as usize];
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: a screen DC for the conversion, released after; the buffer
    // holds the 32-bit rows asked for.
    let rows = unsafe {
        let screen = GetDC(None);
        let rows = GetDIBits(
            screen,
            bitmap_handle,
            0,
            height as u32,
            Some(bgra.as_mut_ptr().cast()),
            &mut info,
            DIB_RGB_COLORS,
        );
        ReleaseDC(None, screen);
        rows
    };
    if rows != height {
        return None;
    }
    // Old icons carry no alpha; show them opaque.
    let (pixels, _) = bgra.as_chunks::<4>();
    let opaque = pixels.iter().all(|p| p[3] == 0);
    let rgba = pixels
        .iter()
        .flat_map(|p| [p[2], p[1], p[0], if opaque { 255 } else { p[3] }])
        .collect();
    Some(Icon {
        width: width as u32,
        height: height as u32,
        rgba,
    })
}
