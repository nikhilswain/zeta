// SPDX-License-Identifier: GPL-3.0-or-later
//! A copy of the whole desktop (every monitor), for the color picker. Read
//! only: nothing is saved and nothing on screen changes.

use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CAPTUREBLT, CreateCompatibleBitmap,
    CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits, ReleaseDC,
    SRCCOPY, SelectObject,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
};

use crate::{Error, Result};

/// The desktop's pixels, top-down BGRA rows, and where its top-left corner is.
pub struct Shot {
    pub left: i32,
    pub top: i32,
    pub width: usize,
    pub height: usize,
    pub bgra: Vec<u8>,
}

pub fn capture() -> Result<Shot> {
    // SAFETY: pure queries.
    let (left, top, width, height) = unsafe {
        (
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN),
            GetSystemMetrics(SM_CYVIRTUALSCREEN),
        )
    };
    capture_rect(left, top, width, height, true)
}

/// The pixel at a screen point, as (r, g, b). Leaves out layered windows
/// (CAPTUREBLT makes the pointer flicker when asked many times a second).
pub fn pixel(x: i32, y: i32) -> Option<(u8, u8, u8)> {
    let shot = capture_rect(x, y, 1, 1, false).ok()?;
    let [b, g, r, _] = shot.bgra.get(..4)?.try_into().ok()?;
    Some((r, g, b))
}

/// A rectangle of the screen; `layered` includes layered windows.
pub fn capture_rect(left: i32, top: i32, width: i32, height: i32, layered: bool) -> Result<Shot> {
    if width <= 0 || height <= 0 {
        return Err(Error::Unavailable("screen size"));
    }
    let mut bgra = vec![0u8; width as usize * height as usize * 4];
    // SAFETY: every GDI object made here is released before returning; the
    // buffer is sized for the 32-bit top-down rows GetDIBits writes.
    unsafe {
        let screen = GetDC(None);
        if screen.is_invalid() {
            return Err(Error::Unavailable("screen"));
        }
        let memory = CreateCompatibleDC(screen);
        let bitmap = CreateCompatibleBitmap(screen, width, height);
        let old = SelectObject(memory, bitmap);
        let copied = BitBlt(
            memory,
            0,
            0,
            width,
            height,
            screen,
            left,
            top,
            if layered {
                SRCCOPY | CAPTUREBLT
            } else {
                SRCCOPY
            },
        );
        SelectObject(memory, old);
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
        let rows = GetDIBits(
            memory,
            bitmap,
            0,
            height as u32,
            Some(bgra.as_mut_ptr().cast()),
            &mut info,
            DIB_RGB_COLORS,
        );
        let _ = DeleteObject(bitmap);
        let _ = DeleteDC(memory);
        ReleaseDC(None, screen);
        copied.map_err(Error::Win)?;
        if rows != height {
            return Err(Error::Unavailable("screen pixels"));
        }
    }
    Ok(Shot {
        left,
        top,
        width: width as usize,
        height: height as usize,
        bgra,
    })
}
