// SPDX-License-Identifier: GPL-3.0-or-later
//! Paste as plain text: put the clipboard's text, stripped of fonts, colours
//! and links, on the clipboard, press Ctrl+V for the user, then put what was
//! there back so later pastes keep their formatting.
//!
//! Scope notes (safety): runs only on the user's own shortcut. The stand-in
//! text is marked so clipboard history (Windows' and Zeta's) does not keep
//! it; the original is put back only if nothing new was copied meanwhile.
//! The one key press sent is Ctrl+V, into the window the user is typing in.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData,
    GetClipboardSequenceNumber, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{
    GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT,
    KEYEVENTF_KEYUP, SendInput, VIRTUAL_KEY, VK_CONTROL, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN,
    VK_RCONTROL, VK_RMENU, VK_RSHIFT, VK_RWIN,
};

use crate::{Error, Result};

const CF_UNICODETEXT: u32 = 13;
/// Clipboard content larger than this is not copied aside; the paste still
/// happens, the formatting is just not put back.
const KEEP_AT_MOST: usize = 64 << 20;
/// How long the app being pasted into gets to read the plain text.
const READ_TIME: Duration = Duration::from_millis(500);
/// How long to wait for the shortcut's keys to be let go.
const RELEASE_TIME: Duration = Duration::from_millis(2000);
/// One paste at a time: a second one started while the first's stand-in is
/// on the clipboard would take the stand-in for the original.
static BUSY: AtomicBool = AtomicBool::new(false);

/// What happened, for the log.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pasted {
    /// Pasted, and the original put back (its memory-block formats; a
    /// metafile or other drawing handle that came with it is not).
    Restored,
    /// Pasted; the original was too big to keep, or something new was
    /// copied before it could go back.
    Plain,
    /// The clipboard holds no text.
    NoText,
    /// The shortcut's keys were still held, or a paste was already running;
    /// nothing was done.
    Skipped,
}

/// The clipboard's text as plain text: invisible characters out, no-break
/// spaces as spaces, Windows line ends. `None` when nothing is left.
pub fn plain_text(text: &str) -> Option<String> {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\u{00A0}' | '\u{202F}' | '\u{2007}' => out.push(' '),
            '\u{200B}' | '\u{200C}' | '\u{200D}' | '\u{2060}' | '\u{FEFF}' | '\u{00AD}' => {}
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                out.push_str("\r\n");
            }
            '\n' => out.push_str("\r\n"),
            '\0' => break,
            c => out.push(c),
        }
    }
    (!out.trim().is_empty()).then_some(out)
}

/// Formats Windows makes up from others, or that are not memory blocks
/// (bitmaps, metafiles, palettes, owner-drawn): never copied aside.
pub fn kept_aside(format: u32) -> bool {
    const SKIPPED: [u32; 11] = [
        1,    // CF_TEXT, made from CF_UNICODETEXT
        2,    // CF_BITMAP, made from CF_DIB
        3,    // CF_METAFILEPICT
        7,    // CF_OEMTEXT
        9,    // CF_PALETTE
        14,   // CF_ENHMETAFILE
        16,   // CF_LOCALE, made with the text
        0x80, // CF_OWNERDISPLAY
        0x82, // CF_DSPBITMAP
        0x83, // CF_DSPMETAFILEPICT
        0x8E, // CF_DSPENHMETAFILE
    ];
    !SKIPPED.contains(&format) && format != 17 // CF_DIBV5, made from CF_DIB
}

/// Paste the clipboard as plain text into the window in front. Blocks for
/// about a second: call it off the UI thread.
pub fn paste_plain() -> Result<Pasted> {
    if BUSY.swap(true, Ordering::AcqRel) {
        return Ok(Pasted::Skipped);
    }
    let done = paste_once();
    BUSY.store(false, Ordering::Release);
    done
}

fn paste_once() -> Result<Pasted> {
    // Ctrl+V sent while the user still holds keys would mix with them.
    if !wait_for_release() {
        return Ok(Pasted::Skipped);
    }
    let original = copy_aside()?;
    let Some(text) = original
        .iter()
        .find(|(format, _)| *format == CF_UNICODETEXT)
        .and_then(|(_, bytes)| plain_text(&utf16(bytes)))
    else {
        return Ok(Pasted::NoText);
    };
    let keep = original.iter().map(|(_, bytes)| bytes.len()).sum::<usize>() <= KEEP_AT_MOST;
    put(&[(CF_UNICODETEXT, utf16_bytes(&text))], true)?;
    // SAFETY: plain query.
    let ours = unsafe { GetClipboardSequenceNumber() };
    press_ctrl_v();
    std::thread::sleep(READ_TIME);
    // SAFETY: plain query.
    let untouched = unsafe { GetClipboardSequenceNumber() } == ours;
    if keep && untouched && !original.is_empty() {
        // Private too: clipboard history already has it.
        put(&original, true)?;
        return Ok(Pasted::Restored);
    }
    Ok(Pasted::Plain)
}

/// Every memory-block format on the clipboard, with its bytes.
fn copy_aside() -> Result<Vec<(u32, Vec<u8>)>> {
    open()?;
    let mut formats = Vec::new();
    let mut total = 0usize;
    // SAFETY: the clipboard is open until the close below; each handle is
    // borrowed and its bytes copied before unlocking.
    unsafe {
        let mut format = EnumClipboardFormats(0);
        while format != 0 {
            if kept_aside(format)
                && let Ok(handle) = GetClipboardData(format)
            {
                let global = HGLOBAL(handle.0);
                let size = GlobalSize(global);
                let pointer = GlobalLock(global) as *const u8;
                if !pointer.is_null() {
                    total += size;
                    // Past the cap only the text is kept, to paste.
                    if size > 0 && (total <= KEEP_AT_MOST || format == CF_UNICODETEXT) {
                        formats.push((format, std::slice::from_raw_parts(pointer, size).to_vec()));
                    }
                    let _ = GlobalUnlock(global);
                }
            }
            format = EnumClipboardFormats(format);
        }
        let _ = CloseClipboard();
    }
    Ok(formats)
}

/// Replace the clipboard with `formats`; `private` marks it so clipboard
/// history leaves it out.
fn put(formats: &[(u32, Vec<u8>)], private: bool) -> Result<()> {
    open()?;
    // SAFETY: the clipboard is open until the close below; each block is
    // handed to it, or freed when it is not taken.
    let done = unsafe {
        (|| {
            EmptyClipboard().map_err(Error::Win)?;
            for (format, bytes) in formats {
                set(*format, bytes)?;
            }
            if private {
                let exclude = RegisterClipboardFormatW(windows::core::w!(
                    "ExcludeClipboardContentFromMonitorProcessing"
                ));
                let history =
                    RegisterClipboardFormatW(windows::core::w!("CanIncludeInClipboardHistory"));
                set(exclude, &[0])?;
                set(history, &[0, 0, 0, 0])?;
            }
            Ok::<_, Error>(())
        })()
    };
    // SAFETY: pairs the open above.
    let _ = unsafe { CloseClipboard() };
    done
}

/// SAFETY: the clipboard must be open and emptied by this process.
unsafe fn set(format: u32, bytes: &[u8]) -> Result<()> {
    // SAFETY: a fresh block sized for `bytes`; the clipboard owns it once
    // taken, otherwise it is freed here.
    unsafe {
        let global = GlobalAlloc(GMEM_MOVEABLE, bytes.len().max(1)).map_err(Error::Win)?;
        let pointer = GlobalLock(global) as *mut u8;
        if pointer.is_null() {
            let _ = GlobalFree(global);
            return Err(Error::Unavailable("clipboard buffer"));
        }
        pointer.copy_from_nonoverlapping(bytes.as_ptr(), bytes.len());
        let _ = GlobalUnlock(global);
        if let Err(err) = SetClipboardData(format, HANDLE(global.0)) {
            let _ = GlobalFree(global);
            return Err(Error::Win(err));
        }
        Ok(())
    }
}

fn open() -> Result<()> {
    // Another clipboard tool can hold it for a moment after each change.
    for _ in 0..25 {
        // SAFETY: no owner window; paired with a close by the caller.
        if unsafe { OpenClipboard(None) }.is_ok() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    Err(Error::Unavailable("clipboard"))
}

fn utf16(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes(*pair))
        .take_while(|unit| *unit != 0)
        .collect();
    String::from_utf16_lossy(&units)
}

fn utf16_bytes(text: &str) -> Vec<u8> {
    text.encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect()
}

const SHORTCUT_KEYS: [VIRTUAL_KEY; 9] = [
    VIRTUAL_KEY(0x56), // V
    VK_LSHIFT,
    VK_RSHIFT,
    VK_LCONTROL,
    VK_RCONTROL,
    VK_LMENU,
    VK_RMENU,
    VK_LWIN,
    VK_RWIN,
];

fn held(key: VIRTUAL_KEY) -> bool {
    // SAFETY: plain query.
    let state = unsafe { GetAsyncKeyState(i32::from(key.0)) };
    state < 0
}

/// The shortcut's keys are still down when it fires; Ctrl+V pressed then
/// would arrive as Ctrl+Alt+V, and a held V would repeat into the app.
/// Wait for them all to be let go; false if they are still held.
fn wait_for_release() -> bool {
    let start = Instant::now();
    while SHORTCUT_KEYS.iter().any(|key| held(*key)) {
        if start.elapsed() >= RELEASE_TIME {
            return false;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    true
}

/// Press Ctrl+V in the window in front once no modifier is held; the
/// island's Clipboard tab pastes an entry with it. False if keys stayed down.
pub fn paste_now() -> bool {
    let free = wait_for_release();
    if free {
        press_ctrl_v();
    }
    free
}

fn press_ctrl_v() {
    const V: VIRTUAL_KEY = VIRTUAL_KEY(0x56);
    send(&[
        key(VK_CONTROL, false),
        key(V, false),
        key(V, true),
        key(VK_CONTROL, true),
    ]);
}

fn key(code: VIRTUAL_KEY, up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: code,
                wScan: 0,
                dwFlags: if up {
                    KEYEVENTF_KEYUP
                } else {
                    KEYBD_EVENT_FLAGS(0)
                },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn send(keys: &[INPUT]) {
    // SAFETY: a slice of fully built keyboard inputs.
    unsafe {
        SendInput(keys, size_of::<INPUT>() as i32);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_text_drops_what_cannot_be_seen() {
        assert_eq!(
            plain_text("Price:\u{00A0}10\u{200B} €\u{00AD}\nnext").as_deref(),
            Some("Price: 10 €\r\nnext")
        );
        assert_eq!(plain_text("a\r\nb\rc").as_deref(), Some("a\r\nb\r\nc"));
        assert_eq!(plain_text("\u{200B} \n"), None);
        assert_eq!(plain_text("cut\0junk").as_deref(), Some("cut"));
    }

    #[test]
    fn made_up_and_handle_formats_stay_out() {
        assert!(kept_aside(13), "unicode text");
        assert!(kept_aside(8), "device-independent bitmap");
        assert!(kept_aside(15), "dropped files");
        assert!(kept_aside(0xC0F0), "a registered format such as HTML");
        for skipped in [1, 2, 3, 7, 9, 14, 16, 17, 0x80] {
            assert!(!kept_aside(skipped), "{skipped}");
        }
    }

    #[test]
    fn text_survives_the_round_trip() {
        assert_eq!(utf16(&utf16_bytes("héllo")), "héllo");
    }
}
