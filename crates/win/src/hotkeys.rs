// SPDX-License-Identifier: GPL-3.0-or-later
//! Global hotkeys, registered on the calling thread.
//!
//! `RegisterHotKey` with no window posts `WM_HOTKEY` to the thread's message
//! queue, so the tray message pump delivers them. `MOD_NOREPEAT` is always set:
//! holding a key must not machine-gun placements.

mod space_arrows;

use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, RegisterHotKey,
    UnregisterHotKey, VK_C, VK_DOWN, VK_F13, VK_I, VK_J, VK_K, VK_LEFT, VK_M, VK_R, VK_RETURN,
    VK_RIGHT, VK_U, VK_UP,
};

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{PostThreadMessageW, WM_HOTKEY};

use crate::{Error, Result};

/// Post a `WM_HOTKEY` for `id` to this thread, exactly as the OS would when the
/// chord fires. Used by `zeta --hotkey-pump` and by tests: it proves the message
/// path without synthesising input.
pub fn post_hotkey(id: u32) -> Result<()> {
    // SAFETY: posts to our own thread queue.
    unsafe {
        PostThreadMessageW(
            GetCurrentThreadId(),
            WM_HOTKEY,
            WPARAM(id as usize),
            LPARAM(0),
        )
    }
    .map_err(Error::Win)
}

pub const CTRL: u32 = MOD_CONTROL.0;
pub const ALT: u32 = MOD_ALT.0;
pub const SHIFT: u32 = MOD_SHIFT.0;
pub const WIN: u32 = MOD_WIN.0;

pub const KEY_LEFT: u32 = VK_LEFT.0 as u32;
pub const KEY_RIGHT: u32 = VK_RIGHT.0 as u32;
pub const KEY_UP: u32 = VK_UP.0 as u32;
pub const KEY_DOWN: u32 = VK_DOWN.0 as u32;
pub const KEY_U: u32 = VK_U.0 as u32;
pub const KEY_I: u32 = VK_I.0 as u32;
pub const KEY_J: u32 = VK_J.0 as u32;
pub const KEY_K: u32 = VK_K.0 as u32;
pub const KEY_L: u32 = 0x4C; // 'L' (no VK_L constant in windows 0.58)
pub const KEY_V: u32 = 0x56;
pub const KEY_N: u32 = 0x4E;
pub const KEY_C: u32 = VK_C.0 as u32;
pub const KEY_M: u32 = VK_M.0 as u32;
pub const KEY_R: u32 = VK_R.0 as u32;
pub const KEY_ENTER: u32 = VK_RETURN.0 as u32;
pub const KEY_F13: u32 = VK_F13.0 as u32;
pub const KEY_SPACE: u32 = 0x20;
pub const KEY_P: u32 = 0x50;
pub const KEY_O: u32 = 0x4F;
pub const KEY_T: u32 = 0x54;

/// "Ctrl+Alt+Space" as (modifiers, virtual key). An arrow, letter, digit, Space or
/// F1..F24 with at least one modifier; anything else is `None`.
pub fn parse_chord(text: &str) -> Option<(u32, u32)> {
    let mut modifiers = 0;
    let mut key = None;
    for part in text.split('+').map(str::trim) {
        let lower = part.to_ascii_lowercase();
        match lower.as_str() {
            "ctrl" | "control" => modifiers |= CTRL,
            "alt" => modifiers |= ALT,
            "shift" => modifiers |= SHIFT,
            "win" => modifiers |= WIN,
            _ if key.is_some() => return None,
            "space" => key = Some(KEY_SPACE),
            "left" => key = Some(KEY_LEFT),
            "right" => key = Some(KEY_RIGHT),
            "up" => key = Some(KEY_UP),
            "down" => key = Some(KEY_DOWN),
            _ => {
                let chars: Vec<char> = part.chars().collect();
                key = Some(match chars.as_slice() {
                    [c] if c.is_ascii_alphanumeric() => c.to_ascii_uppercase() as u32,
                    ['F' | 'f', rest @ ..] => {
                        let n: u32 = rest.iter().collect::<String>().parse().ok()?;
                        if !(1..=24).contains(&n) {
                            return None;
                        }
                        0x6F + n
                    }
                    _ => return None,
                });
            }
        }
    }
    (modifiers != 0).then_some(())?;
    key.map(|k| (modifiers, k))
}

/// Registered chords; unregisters everything on drop.
#[derive(Debug, Default)]
pub struct Hotkeys {
    registered: Vec<u32>,
    window: Option<HWND>,
    arrows: Option<(crate::keys::HookThread, usize)>,
}

impl Hotkeys {
    pub fn new() -> Self {
        Self::default()
    }

    /// Deliver `WM_HOTKEY` to `window` instead of the thread queue. Needed when
    /// another event loop (winit) pumps the thread: it drops window-less
    /// thread messages.
    pub fn for_window(window: HWND) -> Self {
        Self {
            registered: Vec::new(),
            window: Some(window),
            arrows: None,
        }
    }

    /// Register one chord. Failure is expected when another app owns it; the
    /// caller decides whether that is fatal (it is not).
    pub fn register(&mut self, id: u32, modifiers: u32, key: u32) -> Result<()> {
        let id = id as i32;
        let modifiers = HOT_KEY_MODIFIERS(modifiers | MOD_NOREPEAT.0);
        // SAFETY: thread-level registration on the thread that pumps messages.
        unsafe { RegisterHotKey(self.window.unwrap_or_default(), id, modifiers, key) }
            .map_err(Error::Win)?;
        self.registered.push(id as u32);
        Ok(())
    }

    pub fn register_space_arrows(&mut self, ids: [Option<u32>; 4]) -> Result<()> {
        let window = self
            .window
            .ok_or(Error::Unavailable("monitor shortcut window"))?;
        self.arrows = Some((
            space_arrows::start(window, ids)?,
            ids.iter().flatten().count(),
        ));
        Ok(())
    }

    pub fn len(&self) -> usize {
        self.registered.len() + self.arrows.as_ref().map_or(0, |(_, count)| *count)
    }

    pub fn is_empty(&self) -> bool {
        self.registered.is_empty() && self.arrows.is_none()
    }

    /// Release every chord now, allowing feature availability to be applied
    /// without restarting the tray host.
    pub fn unregister_all(&mut self) {
        self.arrows = None;
        for id in self.registered.drain(..) {
            // SAFETY: unregistering ids this object registered.
            unsafe {
                let _ = UnregisterHotKey(self.window.unwrap_or_default(), id as i32);
            }
        }
    }
}

impl Drop for Hotkeys {
    fn drop(&mut self) {
        self.unregister_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chords_parse() {
        assert_eq!(parse_chord("Ctrl+Alt+Space"), Some((CTRL | ALT, KEY_SPACE)));
        assert_eq!(parse_chord("shift + ctrl + k"), Some((CTRL | SHIFT, 0x4B)));
        assert_eq!(parse_chord("Alt+F9"), Some((ALT, 0x78)));
        assert_eq!(parse_chord("Ctrl+7"), Some((CTRL, 0x37)));
        assert_eq!(
            parse_chord("Ctrl+Shift+Left"),
            Some((CTRL | SHIFT, KEY_LEFT))
        );
        assert_eq!(parse_chord("Alt+Right"), Some((ALT, KEY_RIGHT)));
        assert_eq!(parse_chord("Left"), None);
        assert_eq!(parse_chord("Space"), None);
        assert_eq!(parse_chord("Ctrl+"), None);
        assert_eq!(parse_chord("Ctrl+A+B"), None);
        assert_eq!(parse_chord("Ctrl+F30"), None);
    }

    #[test]
    fn duplicate_registration_is_rejected_and_released_on_drop() {
        // An obscure chord so the test does not steal a shortcut anyone uses.
        let chord = (CTRL | ALT | SHIFT, KEY_F13);

        let mut first = Hotkeys::new();
        first
            .register(9_001, chord.0, chord.1)
            .expect("obscure chord is free");
        assert_eq!(first.len(), 1);

        let mut second = Hotkeys::new();
        assert!(
            second.register(9_002, chord.0, chord.1).is_err(),
            "a chord cannot be registered twice"
        );

        drop(first);
        let mut third = Hotkeys::new();
        third
            .register(9_003, chord.0, chord.1)
            .expect("drop released the chord");
    }
}
