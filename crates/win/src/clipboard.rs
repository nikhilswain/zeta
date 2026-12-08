// SPDX-License-Identifier: GPL-3.0-or-later
//! The Windows clipboard: read text, ignore sensitive formats, trigger capture.
//!
//! Scope notes: the clipboard is a shared object, but reading it on demand is
//! what every application does; nothing here writes unless the caller asks to
//! (tests and `--clipboard-smoke`). A password manager can mark the clipboard
//! with the standard `Clipboard Viewer Ignore` format, and we honour it.

use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND};
use windows::Win32::System::DataExchange::{
    AddClipboardFormatListener, CloseClipboard, EmptyClipboard, GetClipboardData,
    GetClipboardSequenceNumber, IsClipboardFormatAvailable, OpenClipboard,
    RegisterClipboardFormatW, RemoveClipboardFormatListener, SetClipboardData,
};
use windows::Win32::System::Memory::{
    GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock,
};

use crate::{Error, Result};

/// `CF_UNICODETEXT`; the constant is not in this feature set on windows 0.58.
const CF_UNICODETEXT: u32 = 13;
/// `CF_DIB`: a `BITMAPINFOHEADER` followed by the pixels.
const CF_DIB: u32 = 8;

/// A picture from the clipboard, in the two formats worth keeping.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipboardImage {
    /// Raw `CF_DIB` bytes, exactly as another application would expect them.
    pub dib: Vec<u8>,
    /// The same picture as PNG, when the source offered it.
    pub png: Option<Vec<u8>>,
    pub width: u32,
    pub height: u32,
}

fn png_format() -> u32 {
    // SAFETY: registering a format name is a pure lookup.
    unsafe { RegisterClipboardFormatW(windows::core::w!("PNG")) }
}

/// Copy every byte of one clipboard format.
fn read_format(format: u32) -> Option<Vec<u8>> {
    // SAFETY: the handle is borrowed from the clipboard, which stays open for
    // the call; the buffer is copied before unlocking.
    unsafe {
        let handle = GetClipboardData(format).ok()?;
        let global = HGLOBAL(handle.0);
        let size = GlobalSize(global);
        if size == 0 {
            return None;
        }
        let pointer = GlobalLock(global) as *const u8;
        if pointer.is_null() {
            return None;
        }
        let bytes = std::slice::from_raw_parts(pointer, size).to_vec();
        let _ = GlobalUnlock(global);
        Some(bytes)
    }
}

/// The picture on the clipboard, if there is one.
pub fn read_image() -> Option<ClipboardImage> {
    if viewer_ignored() {
        return None;
    }
    open()?;
    // SAFETY: reading formats while the clipboard is open; closed below.
    let (dib, png) = unsafe {
        let dib = read_format(CF_DIB);
        let png = read_format(png_format()).filter(|bytes| !bytes.is_empty());
        let _ = CloseClipboard();
        (dib, png)
    };
    let result = dib?;

    // BITMAPINFOHEADER: biSize, biWidth, biHeight as little-endian i32.
    if result.len() < 16 {
        return None;
    }
    let width = i32::from_le_bytes(result[4..8].try_into().ok()?) as i64;
    let height = i32::from_le_bytes(result[8..12].try_into().ok()?) as i64;
    if width <= 0 || height == 0 {
        return None;
    }
    Some(ClipboardImage {
        dib: result,
        png,
        width: width as u32,
        height: height.unsigned_abs() as u32,
    })
}

/// Put a picture on the clipboard, in `CF_DIB` and optionally as PNG.
pub fn write_image(dib: &[u8], png: Option<&[u8]>) -> Result<()> {
    let format = png_format();
    if open().is_none() {
        return Err(Error::Unavailable("clipboard"));
    }

    // SAFETY: every block is handed to the clipboard on success, or freed.
    unsafe {
        let replaced = (|| {
            EmptyClipboard().map_err(Error::Win)?;
            let dib_block = copy_block(dib)?;
            SetClipboardData(CF_DIB, HANDLE(dib_block.0)).map_err(Error::Win)?;
            if let (Some(png), true) = (png, format != 0) {
                let png_block = copy_block(png)?;
                SetClipboardData(format, HANDLE(png_block.0)).map_err(Error::Win)?;
            }
            Ok::<_, Error>(())
        })();
        let _ = CloseClipboard();
        replaced
    }
}

/// Put files on the clipboard (`CF_HDROP`), so pasting into a folder or a
/// chat hands over the files themselves.
pub fn write_files(paths: &[std::path::PathBuf]) -> Result<()> {
    use windows::Win32::System::Ole::CF_HDROP;
    let bytes = crate::island::hdrop_bytes(paths);
    if open().is_none() {
        return Err(Error::Unavailable("clipboard"));
    }
    // SAFETY: the block is handed to the clipboard on success, or freed.
    unsafe {
        let replaced = (|| {
            EmptyClipboard().map_err(Error::Win)?;
            let block = copy_block(&bytes)?;
            SetClipboardData(u32::from(CF_HDROP.0), HANDLE(block.0)).map_err(Error::Win)?;
            Ok::<_, Error>(())
        })();
        let _ = CloseClipboard();
        replaced
    }
}

/// A `GMEM_MOVEABLE` copy of `bytes`, ready for `SetClipboardData`.
unsafe fn copy_block(bytes: &[u8]) -> Result<HGLOBAL> {
    // SAFETY: as documented by the caller.
    unsafe {
        let global = GlobalAlloc(GMEM_MOVEABLE, bytes.len()).map_err(Error::Win)?;
        let pointer = GlobalLock(global) as *mut u8;
        if pointer.is_null() {
            let _ = GlobalFree(global);
            return Err(Error::Unavailable("clipboard buffer"));
        }
        pointer.copy_from_nonoverlapping(bytes.as_ptr(), bytes.len());
        let _ = GlobalUnlock(global);
        Ok(global)
    }
}

/// True when the clipboard's owner (a password manager, say) asked clipboard
/// tools not to keep this copy.
pub fn viewer_ignored() -> bool {
    let present = |name: windows::core::PCWSTR| {
        // SAFETY: registering a standard format name is a pure lookup.
        let format = unsafe { RegisterClipboardFormatW(name) };
        (format != 0 && unsafe { IsClipboardFormatAvailable(format) }.is_ok()).then_some(format)
    };
    let ignore = present(windows::core::w!("Clipboard Viewer Ignore")).is_some();
    let exclude = present(windows::core::w!(
        "ExcludeClipboardContentFromMonitorProcessing"
    ))
    .is_some();
    let can_include =
        present(windows::core::w!("CanIncludeInClipboardHistory")).and_then(|format| {
            open()?;
            let bytes = read_format(format);
            // SAFETY: pairs the successful open above.
            let _ = unsafe { CloseClipboard() };
            bytes
        });
    private_copy(ignore, exclude, can_include.as_deref())
}

/// The standard "do not record" markers: two flag formats, and
/// `CanIncludeInClipboardHistory` holding a DWORD 0.
fn private_copy(ignore: bool, exclude: bool, can_include: Option<&[u8]>) -> bool {
    ignore || exclude || can_include.is_some_and(|bytes| bytes.get(..4) == Some(&[0, 0, 0, 0]))
}

/// Another application can hold the clipboard briefly — a clipboard manager such
/// as PowerToys does this on every copy — so retry for about a second instead of
/// dropping the change.
fn open() -> Option<()> {
    for _ in 0..20 {
        // SAFETY: no owner window; every success is paired with a close below.
        if unsafe { OpenClipboard(None) }.is_ok() {
            return Some(());
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    None
}

/// Clipboard text, or `None` when it holds no text or an app is holding it open.
pub fn read_text() -> Option<String> {
    if viewer_ignored() {
        return None;
    }
    if unsafe { IsClipboardFormatAvailable(CF_UNICODETEXT) }.is_err() {
        return None;
    }

    // Another app often holds the clipboard for a moment right after a copy.
    open()?;
    // SAFETY: open/close pairs this call; the handle is borrowed, not freed.
    unsafe {
        let data = GetClipboardData(CF_UNICODETEXT).ok();
        let text = data.and_then(|handle| {
            let global = HGLOBAL(handle.0);
            let pointer = GlobalLock(global) as *const u16;
            if pointer.is_null() {
                return None;
            }
            let mut length = 0usize;
            while *pointer.add(length) != 0 {
                length += 1;
            }
            let text = String::from_utf16_lossy(std::slice::from_raw_parts(pointer, length));
            let _ = GlobalUnlock(global);
            Some(text)
        });
        let _ = CloseClipboard();
        text
    }
}

/// Replace the clipboard with `text`. Used by tests, the smoke command and the
/// future "copy" action; never called automatically.
pub fn write_text(text: &str) -> Result<()> {
    let wide: Vec<u16> = text.encode_utf16().chain([0]).collect();
    let bytes = wide.len() * std::mem::size_of::<u16>();

    // SAFETY: a GMEM_MOVEABLE block handed to the clipboard, which owns it after
    // SetClipboardData succeeds; every failure path frees it.
    unsafe {
        let global = GlobalAlloc(GMEM_MOVEABLE, bytes).map_err(Error::Win)?;
        let pointer = GlobalLock(global) as *mut u16;
        if pointer.is_null() {
            return Err(Error::Unavailable("clipboard buffer"));
        }
        pointer.copy_from_nonoverlapping(wide.as_ptr(), wide.len());
        let _ = GlobalUnlock(global);

        if open().is_none() {
            // The block was never handed over, so free it instead of leaking it.
            let _ = GlobalFree(global);
            return Err(Error::Unavailable("clipboard"));
        }
        let replaced = (|| {
            EmptyClipboard().map_err(Error::Win)?;
            SetClipboardData(CF_UNICODETEXT, HANDLE(global.0)).map_err(Error::Win)?;
            Ok::<_, Error>(())
        })();
        let _ = CloseClipboard();
        replaced
    }
}

/// Ask `hwnd` to receive `WM_CLIPBOARDUPDATE`.
pub(crate) fn listen(hwnd: HWND) -> Result<()> {
    // SAFETY: registering the caller's own window.
    if unsafe { AddClipboardFormatListener(hwnd) }.is_ok() {
        Ok(())
    } else {
        Err(Error::Unavailable("clipboard listener"))
    }
}

pub(crate) fn stop_listening(hwnd: HWND) {
    // SAFETY: the window may already be gone; failure is ignored.
    let _ = unsafe { RemoveClipboardFormatListener(hwnd) };
}

/// Changes when the clipboard content changes; used to skip redundant reads.
pub fn sequence() -> u32 {
    // SAFETY: pure query.
    unsafe { GetClipboardSequenceNumber() }
}

static REPLAYED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Call right after putting a history entry back on the clipboard, so the
/// listener can tell it from a new copy.
pub fn mark_replayed() {
    REPLAYED.store(sequence(), std::sync::atomic::Ordering::Relaxed);
}

/// Whether the clipboard still holds what `mark_replayed` saw.
pub fn is_replayed() -> bool {
    let now = sequence();
    now != 0 && now == REPLAYED.load(std::sync::atomic::Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    #[test]
    fn copies_marked_private_are_not_recorded() {
        assert!(!private_copy(false, false, None));
        assert!(private_copy(true, false, None), "Clipboard Viewer Ignore");
        assert!(
            private_copy(false, true, None),
            "ExcludeClipboardContentFromMonitorProcessing"
        );
        assert!(
            private_copy(false, false, Some(&[0, 0, 0, 0])),
            "CanIncludeInClipboardHistory = 0"
        );
        assert!(!private_copy(false, false, Some(&[1, 0, 0, 0])));
    }

    use super::*;
    use std::sync::Mutex;

    /// The clipboard is process-wide; these tests must not interleave.
    static CLIPBOARD: Mutex<()> = Mutex::new(());

    fn exclusive() -> std::sync::MutexGuard<'static, ()> {
        CLIPBOARD.lock().unwrap_or_else(|error| error.into_inner())
    }

    /// A clipboard manager can hold the clipboard for a moment on every change.
    fn write_when_free(text: &str) {
        for _ in 0..40 {
            if write_text(text).is_ok() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        panic!("clipboard stayed busy for a second (a clipboard manager is running)");
    }

    fn read_when_ready() -> String {
        for _ in 0..40 {
            if let Some(text) = read_text() {
                return text;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        panic!("clipboard never became readable");
    }

    #[test]
    #[ignore = "writes the system clipboard; run with --ignored when nobody is using it"]
    fn text_round_trips_through_the_clipboard() {
        let _guard = exclusive();
        write_when_free("Zeta clipboard test");
        assert_eq!(read_when_ready(), "Zeta clipboard test");
    }

    #[test]
    #[ignore = "writes the system clipboard; run with --ignored when nobody is using it"]
    fn unicode_survives_the_round_trip() {
        let _guard = exclusive();
        let sample = "Zeta — ünïcode ✓ 日本語";
        write_when_free(sample);
        assert_eq!(read_when_ready(), sample);
    }

    /// A 2x2 24-bit `CF_DIB`: header plus padded pixel rows.
    fn test_dib() -> Vec<u8> {
        let mut dib = Vec::new();
        dib.extend_from_slice(&40u32.to_le_bytes()); // biSize
        dib.extend_from_slice(&2i32.to_le_bytes()); // biWidth
        dib.extend_from_slice(&2i32.to_le_bytes()); // biHeight
        dib.extend_from_slice(&1u16.to_le_bytes()); // biPlanes
        dib.extend_from_slice(&24u16.to_le_bytes()); // biBitCount
        dib.extend_from_slice(&0u32.to_le_bytes()); // BI_RGB
        dib.extend_from_slice(&16u32.to_le_bytes()); // biSizeImage
        dib.resize(40 + 16, 0); // two rows of 8 bytes (4 pixels + padding)
        dib
    }

    #[test]
    #[ignore = "writes the system clipboard; run with --ignored when nobody is using it"]
    fn an_image_round_trips_with_its_size() {
        let _guard = exclusive();
        let dib = test_dib();
        write_when_free_image(&dib);

        let image = read_when_ready_image();
        assert_eq!(image.width, 2);
        assert_eq!(image.height, 2);
        assert_eq!(image.dib, dib);
    }

    fn write_when_free_image(dib: &[u8]) {
        for _ in 0..40 {
            if write_image(dib, None).is_ok() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        panic!("clipboard stayed busy for an image write");
    }

    fn read_when_ready_image() -> ClipboardImage {
        for _ in 0..40 {
            if let Some(image) = read_image() {
                return image;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        panic!("clipboard never exposed an image");
    }

    #[test]
    #[ignore = "writes the system clipboard; run with --ignored when nobody is using it"]
    fn sequence_number_moves_when_content_changes() {
        let _guard = exclusive();
        write_when_free("one");
        let first = sequence();
        write_when_free("two");
        assert_ne!(first, sequence());
    }
}
