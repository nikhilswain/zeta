// SPDX-License-Identifier: GPL-3.0-or-later
//! What to do with one wheel event, decided without touching the OS.
//!
//! The Win32 layer feeds a [`WheelEvent`] and applies the [`Action`]. Everything
//! that can be got wrong — inversion per axis, linear scrolling, exclusions,
//! our own synthetic events — is decided here and tested.

#![forbid(unsafe_code)]

/// One wheel notch, the unit Windows uses for `WHEEL_DELTA`.
pub const NOTCH: i32 = 120;

/// Frames a smooth tick is spread over, capped so one spin cannot flood input.
pub const DEFAULT_FRAMES_PER_NOTCH: u32 = 8;
pub const MAX_FRAMES: u32 = 30;

/// Which key turns a vertical wheel into horizontal scrolling.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModifierKey {
    Ctrl,
    Alt,
    Shift,
    Win,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Modifiers {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
}

impl Modifiers {
    pub fn has(self, key: ModifierKey) -> bool {
        match key {
            ModifierKey::Ctrl => self.ctrl,
            ModifierKey::Alt => self.alt,
            ModifierKey::Shift => self.shift,
            ModifierKey::Win => self.win,
        }
    }

    /// True only when `key` is the sole held modifier. Horizontal conversion
    /// must not steal shortcuts such as Ctrl+Shift+wheel from another app.
    pub fn only(self, key: ModifierKey) -> bool {
        self.has(key)
            && [self.ctrl, self.alt, self.shift, self.win]
                .into_iter()
                .filter(|held| *held)
                .count()
                == 1
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Preferences {
    pub invert_vertical: bool,
    pub invert_horizontal: bool,
    /// Every notch scrolls the same amount, however fast the wheel spins.
    pub linear: bool,
    /// Spread one notch over several injected frames.
    pub smooth: bool,
    /// Frames per notch when smoothing; clamped by [`MAX_FRAMES`].
    pub frames_per_notch: u32,
    /// Held key that turns a vertical wheel into horizontal scrolling.
    pub horizontal_modifier: Option<ModifierKey>,
    /// Executable names (with or without `.exe`) left untouched.
    pub excluded: Vec<String>,
}

impl Preferences {
    /// True when this feature would change nothing.
    pub fn is_neutral(&self) -> bool {
        !self.invert_vertical
            && !self.invert_horizontal
            && !self.linear
            && !self.smooth
            && self.horizontal_modifier.is_none()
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
    /// Modifiers held at the moment of the event.
    pub modifiers: Modifiers,
    /// True only for events this app synthesised itself (tagged in
    /// `dwExtraInfo`), which must never be processed twice. Events synthesised
    /// by other tools are ordinary input and are handled normally.
    pub own_event: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Leave the event exactly as it arrived.
    Pass,
    /// Swallow the event and inject `frames` tagged replacements. Windows does
    /// not promise that mutating the low-level hook's input structure changes
    /// the message eventually delivered to the target window.
    Emit {
        horizontal: bool,
        delta: i32,
        frames: u32,
    },
}

pub fn decide(event: &WheelEvent, prefs: &Preferences) -> Action {
    // Never touch our own synthetic input, or a hook could feed itself.
    if event.own_event || event.delta == 0 {
        return Action::Pass;
    }
    if prefs.excludes(&event.app) {
        return Action::Pass;
    }

    // A held key turns the vertical wheel into horizontal scrolling.
    let wants_horizontal = prefs
        .horizontal_modifier
        .is_some_and(|key| event.modifiers.only(key));
    let horizontal = event.horizontal || wants_horizontal;

    let mut delta = event.delta;
    let invert = if horizontal {
        prefs.invert_horizontal
    } else {
        prefs.invert_vertical
    };
    if invert {
        delta = -delta;
    }
    if prefs.linear && delta.abs() >= NOTCH {
        // One notch per event, keeping the direction. Precision touchpads send
        // many small deltas already; scaling those up would make them jump.
        delta = delta.signum() * NOTCH;
    }

    if prefs.smooth && delta.abs() >= NOTCH {
        return Action::Emit {
            horizontal,
            delta,
            frames: frame_count(delta, prefs.frames_per_notch),
        };
    }

    if horizontal == event.horizontal && delta == event.delta {
        Action::Pass
    } else {
        Action::Emit {
            horizontal,
            delta,
            frames: 1,
        }
    }
}

/// How many frames one event is spread over.
pub fn frame_count(delta: i32, frames_per_notch: u32) -> u32 {
    let per_notch = u64::from(frames_per_notch.max(1));
    let scaled = per_notch * u64::from(delta.unsigned_abs()) / NOTCH as u64;
    (scaled as u32).clamp(1, MAX_FRAMES)
}

/// Split `delta` into `frames` pieces that sum back to it, largest first so the
/// motion starts at full speed.
pub fn frame_deltas(delta: i32, frames: u32) -> Vec<i32> {
    let frames = frames.max(1) as i32;
    let base = delta / frames;
    let remainder = delta - base * frames;
    let mut out = vec![base; frames as usize];
    let step = remainder.signum();
    let mut left = remainder;
    let mut index = 0;
    while left != 0 {
        out[index] += step;
        left -= step;
        index += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(delta: i32, horizontal: bool) -> WheelEvent {
        WheelEvent {
            delta,
            horizontal,
            app: "notepad.exe".into(),
            modifiers: Modifiers::default(),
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
            Action::Emit {
                horizontal: false,
                delta: 120,
                frames: 1
            }
        );
        assert_eq!(decide(&event(-120, true), &prefs), Action::Pass);

        let prefs = Preferences {
            invert_horizontal: true,
            ..Preferences::default()
        };
        assert_eq!(
            decide(&event(120, true), &prefs),
            Action::Emit {
                horizontal: true,
                delta: -120,
                frames: 1
            }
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
            Action::Emit {
                horizontal: false,
                delta: 120,
                frames: 1
            }
        );
        assert_eq!(
            decide(&event(-480, false), &prefs),
            Action::Emit {
                horizontal: false,
                delta: -120,
                frames: 1
            }
        );
        // Already one notch: nothing to change.
        assert_eq!(decide(&event(120, false), &prefs), Action::Pass);
    }

    #[test]
    fn linear_leaves_touchpad_deltas_alone() {
        let prefs = Preferences {
            linear: true,
            ..Preferences::default()
        };
        // A precision touchpad sends small deltas; they must pass untouched.
        for delta in [1, 3, 40, 60, -60] {
            assert_eq!(decide(&event(delta, false), &prefs), Action::Pass);
        }
        // A notched wheel is normalised.
        assert_eq!(
            decide(&event(240, false), &prefs),
            Action::Emit {
                horizontal: false,
                delta: NOTCH,
                frames: 1
            }
        );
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
            Action::Emit {
                horizontal: false,
                delta: -120,
                frames: 1
            }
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
            Action::Emit {
                horizontal: false,
                delta: -120,
                frames: 1
            }
        );
    }

    #[test]
    fn a_held_key_converts_the_axis_by_emitting() {
        let prefs = Preferences {
            horizontal_modifier: Some(ModifierKey::Ctrl),
            ..Preferences::default()
        };
        let mut with_ctrl = event(120, false);
        with_ctrl.modifiers.ctrl = true;
        assert_eq!(
            decide(&with_ctrl, &prefs),
            Action::Emit {
                horizontal: true,
                delta: 120,
                frames: 1
            }
        );
        // Without the key the vertical wheel is untouched.
        assert_eq!(decide(&event(120, false), &prefs), Action::Pass);
        // A horizontal wheel is already horizontal.
        assert_eq!(decide(&event(120, true), &prefs), Action::Pass);
    }

    #[test]
    fn smooth_spreads_a_notch_over_frames() {
        let prefs = Preferences {
            smooth: true,
            frames_per_notch: 8,
            ..Preferences::default()
        };
        assert_eq!(
            decide(&event(-120, false), &prefs),
            Action::Emit {
                horizontal: false,
                delta: -120,
                frames: 8
            }
        );
        // Below one notch there is nothing to spread.
        assert_eq!(decide(&event(-60, false), &prefs), Action::Pass);
        // Linear caps the distance first, then smoothing splits it.
        let prefs = Preferences {
            smooth: true,
            linear: true,
            frames_per_notch: 4,
            ..Preferences::default()
        };
        assert_eq!(
            decide(&event(480, false), &prefs),
            Action::Emit {
                horizontal: false,
                delta: 120,
                frames: 4
            }
        );
    }

    #[test]
    fn horizontal_conversion_requires_the_modifier_by_itself() {
        let prefs = Preferences {
            horizontal_modifier: Some(ModifierKey::Ctrl),
            ..Preferences::default()
        };
        let mut event = event(120, false);
        event.modifiers.ctrl = true;
        event.modifiers.shift = true;
        assert_eq!(decide(&event, &prefs), Action::Pass);

        event.modifiers.shift = false;
        assert!(event.modifiers.only(ModifierKey::Ctrl));
        assert!(!event.modifiers.only(ModifierKey::Shift));
    }

    #[test]
    fn frames_sum_to_the_delta_and_stay_bounded() {
        for delta in [120, -120, 240, -480, 60, -1] {
            for frames in [1u32, 3, 8, 30] {
                let pieces = frame_deltas(delta, frames);
                assert_eq!(pieces.len(), frames as usize);
                assert_eq!(
                    pieces.iter().sum::<i32>(),
                    delta,
                    "delta {delta} frames {frames}"
                );
            }
        }
        assert_eq!(frame_count(120, 8), 8);
        assert_eq!(frame_count(-240, 8), 16);
        assert_eq!(frame_count(240, 8), 16);
        assert_eq!(frame_count(1200, 8), MAX_FRAMES);
        // Half a notch scales down; `decide` only smooths whole notches.
        assert_eq!(frame_count(60, 8), 4);
        assert_eq!(frame_count(0, 8), 1);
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
        assert_eq!(
            decide(&notepad, &prefs),
            Action::Emit {
                horizontal: false,
                delta: 120,
                frames: 1
            }
        );
    }
}
