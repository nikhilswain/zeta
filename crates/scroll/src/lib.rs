// SPDX-License-Identifier: GPL-3.0-or-later
//! What to do with one wheel event, decided without touching the OS.
//!
//! The Win32 layer feeds a [`WheelEvent`] and applies the [`Action`]. Everything
//! that can be got wrong — inversion per axis, linear scrolling, exclusions,
//! our own synthetic events — is decided here and tested.

#![forbid(unsafe_code)]

/// One wheel notch, the unit Windows uses for `WHEEL_DELTA`.
pub const NOTCH: i32 = 120;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Preferences {
    pub invert_vertical: bool,
    pub invert_horizontal: bool,
    /// Every notch scrolls the same amount, however fast the wheel spins.
    pub linear: bool,
    /// Executable names (with or without `.exe`) left untouched.
    pub excluded: Vec<String>,
}

impl Preferences {
    /// True when this feature would change nothing.
    pub fn is_neutral(&self) -> bool {
        !self.invert_vertical && !self.invert_horizontal && !self.linear
    }

    pub fn excludes(&self, app: &str) -> bool {
        if self.excluded.is_empty() {
            return false;
        }
        let app = app.to_ascii_lowercase();
        let bare = app.strip_suffix(".exe").unwrap_or(&app);
        self.excluded.iter().any(|name| {
            let name = name.trim().to_ascii_lowercase();
            let name = name.strip_suffix(".exe").unwrap_or(&name);
            !name.is_empty() && (name == app || name == bare)
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WheelEvent {
    /// Wheel distance in `WHEEL_DELTA` units; positive is away from the user.
    pub delta: i32,
    pub horizontal: bool,
    /// Executable that owns the foreground window, if it could be read.
    pub app: String,
    /// True only for events this app synthesised itself (tagged in
    /// `dwExtraInfo`), which must never be processed twice. Events synthesised
    /// by other tools are ordinary input and are handled normally.
    pub own_event: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Leave the event exactly as it arrived.
    Pass,
    /// Replace the wheel distance; everything else is untouched.
    Replace { delta: i32 },
}

pub fn decide(event: &WheelEvent, prefs: &Preferences) -> Action {
    // Never touch our own synthetic input, or a hook could feed itself.
    if event.own_event || event.delta == 0 {
        return Action::Pass;
    }
    if prefs.excludes(&event.app) {
        return Action::Pass;
    }

    let mut delta = event.delta;
    let invert = if event.horizontal {
        prefs.invert_horizontal
    } else {
        prefs.invert_vertical
    };
    if invert {
        delta = -delta;
    }
    if prefs.linear {
        // One notch per event, keeping the direction.
        delta = delta.signum() * NOTCH;
    }

    if delta == event.delta {
        Action::Pass
    } else {
        Action::Replace { delta }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(delta: i32, horizontal: bool) -> WheelEvent {
        WheelEvent {
            delta,
            horizontal,
            app: "notepad.exe".into(),
            own_event: false,
        }
    }

    #[test]
    fn nothing_happens_with_neutral_preferences() {
        let prefs = Preferences::default();
        assert!(prefs.is_neutral());
        assert_eq!(decide(&event(-120, false), &prefs), Action::Pass);
    }

    #[test]
    fn each_axis_inverts_independently() {
        let prefs = Preferences {
            invert_vertical: true,
            ..Preferences::default()
        };
        assert_eq!(
            decide(&event(-120, false), &prefs),
            Action::Replace { delta: 120 }
        );
        assert_eq!(decide(&event(-120, true), &prefs), Action::Pass);

        let prefs = Preferences {
            invert_horizontal: true,
            ..Preferences::default()
        };
        assert_eq!(
            decide(&event(120, true), &prefs),
            Action::Replace { delta: -120 }
        );
        assert_eq!(decide(&event(120, false), &prefs), Action::Pass);
    }

    #[test]
    fn linear_collapses_a_fast_spin_to_one_notch() {
        let prefs = Preferences {
            linear: true,
            ..Preferences::default()
        };
        assert_eq!(
            decide(&event(360, false), &prefs),
            Action::Replace { delta: 120 }
        );
        assert_eq!(
            decide(&event(-480, false), &prefs),
            Action::Replace { delta: -120 }
        );
        // Already one notch: nothing to change.
        assert_eq!(decide(&event(120, false), &prefs), Action::Pass);
    }

    #[test]
    fn inversion_and_linear_combine() {
        let prefs = Preferences {
            invert_vertical: true,
            linear: true,
            ..Preferences::default()
        };
        assert_eq!(
            decide(&event(240, false), &prefs),
            Action::Replace { delta: -120 }
        );
    }

    #[test]
    fn our_own_events_and_zeros_are_left_alone() {
        let prefs = Preferences {
            invert_vertical: true,
            ..Preferences::default()
        };
        let mut ours = event(120, false);
        ours.own_event = true;
        assert_eq!(decide(&ours, &prefs), Action::Pass);
        assert_eq!(decide(&event(0, false), &prefs), Action::Pass);
        // Input synthesised by another tool is not ours to skip.
        assert_eq!(
            decide(&event(120, false), &prefs),
            Action::Replace { delta: -120 }
        );
    }

    #[test]
    fn exclusions_match_with_or_without_the_extension() {
        let prefs = Preferences {
            invert_vertical: true,
            excluded: vec!["Code".into(), "chrome.exe".into()],
            ..Preferences::default()
        };
        let mut code = event(-120, false);
        code.app = "code.exe".into();
        assert_eq!(decide(&code, &prefs), Action::Pass);
        let mut chrome = event(-120, false);
        chrome.app = "Chrome".into();
        assert_eq!(decide(&chrome, &prefs), Action::Pass);
        assert!(prefs.excludes("CODE.EXE"));

        let mut notepad = event(-120, false);
        notepad.app = "notepad.exe".into();
        assert_eq!(decide(&notepad, &prefs), Action::Replace { delta: 120 });
    }
}
