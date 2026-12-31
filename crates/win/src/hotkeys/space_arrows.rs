// SPDX-License-Identifier: GPL-3.0-or-later
use crate::keys::{HookThread, held, key_input};
use std::cell::RefCell;
use windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    UI::{
        Input::KeyboardAndMouse::{
            INPUT, SendInput, VK_CONTROL, VK_DOWN, VK_LCONTROL, VK_LEFT, VK_LWIN, VK_MENU,
            VK_RCONTROL, VK_RIGHT, VK_RWIN, VK_SHIFT, VK_SPACE, VK_UP,
        },
        WindowsAndMessaging::{
            CallNextHookEx, GetForegroundWindow, KBDLLHOOKSTRUCT, LLKHF_INJECTED, LLKHF_UP,
            PostMessageW, WM_HOTKEY,
        },
    },
};

const ARROWS: [u16; 4] = [VK_LEFT.0, VK_RIGHT.0, VK_UP.0, VK_DOWN.0];

#[derive(Default)]
struct Chord {
    origin: Option<isize>,
    used: bool,
    consumed: [bool; 4],
}

#[derive(Debug, PartialEq)]
enum Action {
    Pass,
    Block,
    Tap,
    Switch(u32),
}

impl Chord {
    fn event(
        &mut self,
        key: u16,
        down: bool,
        ctrl: bool,
        extra: bool,
        window: isize,
        ids: &[Option<u32>; 4],
    ) -> Action {
        let arrow = ARROWS.iter().position(|k| *k == key);
        if let Some(i) = arrow
            && self.consumed[i]
        {
            self.consumed[i] = down;
            return Action::Block;
        }
        let Some(origin) = self.origin else {
            if key == VK_SPACE.0 && down && ctrl && !extra && window != 0 {
                self.origin = Some(window);
                self.used = false;
                return Action::Block;
            }
            return Action::Pass;
        };
        if key == VK_SPACE.0 {
            if !down {
                self.origin = None;
                if !self.used && !extra && origin == window {
                    return Action::Tap;
                }
            }
            return Action::Block;
        }
        if !down || [VK_CONTROL.0, VK_LCONTROL.0, VK_RCONTROL.0].contains(&key) {
            return Action::Pass;
        }
        let allowed = self.used || origin == window;
        self.used = true;
        if allowed
            && ctrl
            && !extra
            && let Some(i) = arrow
            && let Some(id) = ids[i]
        {
            self.consumed[i] = true;
            return Action::Switch(id);
        }
        Action::Pass
    }
}

struct State {
    target: isize,
    ids: [Option<u32>; 4],
    chord: Chord,
}

thread_local! { static STATE: RefCell<Option<State>> = const { RefCell::new(None) }; }

pub(super) fn start(window: HWND, ids: [Option<u32>; 4]) -> crate::Result<HookThread> {
    let target = window.0 as isize;
    HookThread::start(Some(handle), move || {
        STATE.set(Some(State {
            target,
            ids,
            chord: Chord::default(),
        }));
    })
}

fn replay(ctrl: bool) {
    let keys = [
        key_input(VK_LCONTROL, 0, false),
        key_input(VK_SPACE, 0, false),
        key_input(VK_SPACE, 0, true),
        key_input(VK_LCONTROL, 0, true),
    ];
    // Ctrl may have been released before Space.
    let inputs = if ctrl { &keys[1..3] } else { &keys[..] };
    unsafe {
        SendInput(inputs, size_of::<INPUT>() as i32);
    }
}

unsafe extern "system" fn handle(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code >= 0 {
        // SAFETY: Windows supplies a valid keyboard event for the callback.
        let event = unsafe { &*(l.0 as *const KBDLLHOOKSTRUCT) };
        if event.flags.0 & LLKHF_INJECTED.0 == 0 {
            let result = STATE.with_borrow_mut(|state| {
                let s = state.as_mut()?;
                let key = event.vkCode as u16;
                if s.chord.origin.is_none()
                    && key != VK_SPACE.0
                    && !s.chord.consumed.contains(&true)
                {
                    return None;
                }
                let ctrl = held(VK_CONTROL);
                let extra = [VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN].into_iter().any(held);
                let window = unsafe { GetForegroundWindow() }.0 as isize;
                let down = event.flags.0 & LLKHF_UP.0 == 0;
                Some((
                    s.chord.event(key, down, ctrl, extra, window, &s.ids),
                    s.target,
                    ctrl,
                ))
            });
            if let Some((action, target, ctrl)) = result {
                match action {
                    Action::Pass => (),
                    Action::Block => return LRESULT(1),
                    Action::Tap => {
                        replay(ctrl);
                        return LRESULT(1);
                    }
                    Action::Switch(id) => {
                        unsafe {
                            let _ = PostMessageW(
                                HWND(target as _),
                                WM_HOTKEY,
                                WPARAM(id as usize),
                                LPARAM(0),
                            );
                        }
                        return LRESULT(1);
                    }
                }
            }
        }
    }
    unsafe { CallNextHookEx(None, code, w, l) }
}

#[cfg(test)]
mod tests {
    use super::*;
    const IDS: [Option<u32>; 4] = [Some(27), Some(28), None, None];

    #[test]
    fn either_release_order_replays_a_tap_once_in_its_original_window() {
        for ctrl in [false, true] {
            let mut c = Chord::default();
            assert_eq!(c.event(32, true, true, false, 7, &IDS), Action::Block);
            assert_eq!(c.event(32, true, true, false, 7, &IDS), Action::Block);
            assert_eq!(c.event(32, false, ctrl, false, 7, &IDS), Action::Tap);
            assert_eq!(c.event(32, false, ctrl, false, 7, &IDS), Action::Pass);
        }
        let mut c = Chord::default();
        c.event(32, true, true, false, 7, &IDS);
        assert_eq!(c.event(32, false, true, false, 8, &IDS), Action::Block);
    }

    #[test]
    fn arrows_switch_once_per_press_and_release_in_any_order() {
        let mut c = Chord::default();
        assert_eq!(c.event(32, true, false, false, 7, &IDS), Action::Pass);
        assert_eq!(c.event(32, true, true, true, 7, &IDS), Action::Pass);
        assert_eq!(c.event(VK_LEFT.0, true, true, false, 7, &IDS), Action::Pass);
        c.event(32, true, true, false, 7, &IDS);
        for (key, id) in [(VK_LEFT.0, 27), (VK_RIGHT.0, 28)] {
            assert_eq!(c.event(key, true, true, false, 7, &IDS), Action::Switch(id));
            assert_eq!(c.event(key, true, true, false, 8, &IDS), Action::Block);
            assert_eq!(c.event(key, false, true, false, 8, &IDS), Action::Block);
        }
        assert_eq!(c.event(VK_UP.0, true, true, false, 7, &IDS), Action::Pass);
        assert_eq!(c.event(32, false, true, false, 8, &IDS), Action::Block);
    }
}
