// SPDX-License-Identifier: GPL-3.0-or-later
//! The Windows clipboard: read text, ignore sensitive formats, trigger capture.
//!
//! Scope notes: the clipboard is a shared object, but reading it on demand is
//! what every application does; nothing here writes unless the caller asks to
//! (tests and `--clipboard-smoke`). A password manager can mark the clipboard
//! with the standard `Clipboard Viewer Ignore` format, and we honour it.

use windows::Win32::Foundation::{HANDLE, HGLOBAL, HWND};
use windows::Win32::System::DataExchange::{
    AddClipboardFormatListener, CloseClipboard, EmptyClipboard, GetClipboardData,
    GetClipboardSequenceNumber, IsClipboardFormatAvailable, OpenClipboard,
    RegisterClipboardFormatW, RemoveClipboardFormatListener, SetClipboardData,
};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};

use crate::{Error, Result};

/// `CF_UNICODETEXT`; the constant is not in this feature set on windows 0.58.
const CF_UNICODETEXT: u32 = 13;

/// True when the clipboard is marked as not-for-history by its owner.
pub fn viewer_ignored() -> bool {
    // SAFETY: registering a standard format name is a pure lookup.
    let format = unsafe { RegisterClipboardFormatW(windows::core::w!("Clipboard Viewer Ignore")) };
    format != 0 && unsafe { IsClipboardFormatAvailable(format) }.is_ok()
}

/// Another application can hold the clipboard briefly; retry instead of failing.
fn open() -> Option<()> {
    for attempt in 0..5 {
        // SAFETY: no owner window; every success is paired with a close below.
        if unsafe { OpenClipboard(None) }.is_ok() {
            return Some(());
        }
        std::thread::sleep(std::time::Duration::from_millis(10 * (attempt + 1)));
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

    // SAFETY: open/close pairs this call; the handle is borrowed, not freed.
    unsafe {
        OpenClipboard(None).ok()?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// The clipboard is process-wide; these tests must not interleave.
    static CLIPBOARD: Mutex<()> = Mutex::new(());

    fn exclusive() -> std::sync::MutexGuard<'static, ()> {
        CLIPBOARD.lock().unwrap_or_else(|error| error.into_inner())
    }

    #[test]
    fn text_round_trips_through_the_clipboard() {
        let _guard = exclusive();
        write_text("zed clipboard test").expect("write");
        let text = read_text().expect("read");
        assert_eq!(text, "zed clipboard test");
    }

    #[test]
    fn unicode_survives_the_round_trip() {
        let _guard = exclusive();
        let sample = "zed — ünïcode ✓ 日本語";
        write_text(sample).expect("write");
        assert_eq!(read_text().as_deref(), Some(sample));
    }

    #[test]
    fn sequence_number_moves_when_content_changes() {
        let _guard = exclusive();
        write_text("one").expect("write");
        let first = sequence();
        write_text("two").expect("write");
        assert_ne!(first, sequence());
    }
}
