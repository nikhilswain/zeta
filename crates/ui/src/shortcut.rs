// SPDX-License-Identifier: GPL-3.0-or-later
//! A key pressed in a shortcut box, as the text the hotkey parser reads.

/// "Ctrl+Alt+K" for K pressed with Ctrl and Alt held. `None` for a key that
/// cannot be a shortcut, or without Ctrl, Alt or Win: Shift alone would take
/// a capital letter away from typing everywhere.
pub fn chord(text: &str, ctrl: bool, alt: bool, shift: bool, win: bool) -> Option<String> {
    let key = key_name(text)?;
    if !(ctrl || alt || win) {
        return None;
    }
    let mut parts: Vec<&str> = Vec::new();
    for (held, name) in [(ctrl, "Ctrl"), (alt, "Alt"), (shift, "Shift"), (win, "Win")] {
        if held {
            parts.push(name);
        }
    }
    parts.push(&key);
    Some(parts.join("+"))
}

fn key_name(text: &str) -> Option<String> {
    let mut chars = text.chars();
    let c = chars.next()?;
    if chars.next().is_some() {
        return None;
    }
    match c {
        ' ' => Some("Space".into()),
        '\u{F700}' => Some("Up".into()),
        '\u{F701}' => Some("Down".into()),
        '\u{F702}' => Some("Left".into()),
        '\u{F703}' => Some("Right".into()),
        // Ctrl+letter can arrive as its control character.
        '\u{1}'..='\u{1a}' => Some(char::from(b'A' + c as u8 - 1).to_string()),
        c if c.is_ascii_alphanumeric() => Some(c.to_ascii_uppercase().to_string()),
        // Shift+digit arrives as the symbol above it (US layout).
        ')' | '!' | '@' | '#' | '$' | '%' | '^' | '&' | '*' | '(' => {
            let digit = ")!@#$%^&*(".find(c)?;
            Some(digit.to_string())
        }
        // Slint's function keys: F1 is U+F704, F24 is U+F71B.
        '\u{F704}'..='\u{F71B}' => Some(format!("F{}", c as u32 - 0xF703)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    slint::slint! {
        import { ShortcutField, Shortcuts } from "ui/controls.slint";
        export { Shortcuts }
        export component Probe inherits Window {
            width: 320px;
            height: 48px;
            in property <string> keys: "Alt+Space";
            callback picked(string);
            ShortcutField {
                space-arrows: true;
                x: 10px;
                y: 8px;
                keys: root.keys;
                picked(chord) => { root.picked(chord); }
            }
        }
    }

    #[test]
    fn a_shortcut_box_records_the_keys_pressed_and_pauses_shortcuts_meanwhile() {
        use slint::ComponentHandle;
        use slint::platform::{Key, PointerEventButton, WindowEvent};
        i_slint_backend_testing::init_no_event_loop();
        let probe = Probe::new().expect("probe");
        let shortcuts = probe.global::<Shortcuts>();
        shortcuts.on_chord(|text, ctrl, alt, shift, win| {
            chord(&text, ctrl, alt, shift, win)
                .unwrap_or_default()
                .into()
        });
        let paused = Rc::new(RefCell::new(Vec::<bool>::new()));
        let seen = paused.clone();
        shortcuts.on_recording(move |on| seen.borrow_mut().push(on));
        let keys = Rc::new(RefCell::new(Vec::<String>::new()));
        let seen = keys.clone();
        probe.on_picked(move |chord| seen.borrow_mut().push(chord.into()));

        let w = probe.window();
        let click = || {
            let at = slint::LogicalPosition::new(100.0, 24.0);
            let button = PointerEventButton::Left;
            w.dispatch_event(WindowEvent::PointerPressed {
                position: at,
                button,
            });
            w.dispatch_event(WindowEvent::PointerReleased {
                position: at,
                button,
            });
        };
        let down = |text: slint::SharedString| w.dispatch_event(WindowEvent::KeyPressed { text });
        let up = |text: slint::SharedString| w.dispatch_event(WindowEvent::KeyReleased { text });

        click();
        assert_eq!(
            *paused.borrow(),
            [true],
            "Zeta's shortcuts pause while it listens"
        );
        // Shift+C alone is refused, and the box keeps listening.
        down(Key::Shift.into());
        down("C".into());
        up("C".into());
        up(Key::Shift.into());
        assert!(keys.borrow().is_empty());
        down(Key::Control.into());
        down(Key::Alt.into());
        down("k".into());
        up("k".into());
        up(Key::Alt.into());
        up(Key::Control.into());
        assert_eq!(*keys.borrow(), ["Ctrl+Alt+K"]);
        assert_eq!(*paused.borrow(), [true, false]);

        // Esc stops listening without a change.
        click();
        down(Key::Escape.into());
        up(Key::Escape.into());
        assert_eq!(keys.borrow().len(), 1);
        assert_eq!(*paused.borrow(), [true, false, true, false]);

        click();
        down(Key::Control.into());
        down(Key::Shift.into());
        down(Key::LeftArrow.into());
        up(Key::LeftArrow.into());
        up(Key::Shift.into());
        up(Key::Control.into());
        assert_eq!(keys.borrow().last().unwrap(), "Ctrl+Shift+Left");

        click();
        down(Key::Control.into());
        down(" ".into());
        down(Key::RightArrow.into());
        up(Key::RightArrow.into());
        up(" ".into());
        up(Key::Control.into());
        assert_eq!(keys.borrow().last().unwrap(), "Ctrl+Space+Right");
        click();
        down(Key::Control.into());
        down(" ".into());
        up(" ".into());
        up(Key::Control.into());
        assert_eq!(keys.borrow().last().unwrap(), "Ctrl+Space");
    }

    #[test]
    fn keys_with_modifiers_become_chords() {
        assert_eq!(
            chord("k", true, true, false, false).as_deref(),
            Some("Ctrl+Alt+K")
        );
        assert_eq!(
            chord("K", true, false, true, false).as_deref(),
            Some("Ctrl+Shift+K")
        );
        assert_eq!(
            chord(" ", false, true, false, false).as_deref(),
            Some("Alt+Space")
        );
        assert_eq!(
            chord("\u{b}", true, false, false, false).as_deref(),
            Some("Ctrl+K")
        );
        assert_eq!(
            chord("@", true, true, true, false).as_deref(),
            Some("Ctrl+Alt+Shift+2")
        );
        assert_eq!(
            chord("\u{F70F}", true, false, false, false).as_deref(),
            Some("Ctrl+F12")
        );
        assert_eq!(
            chord("r", true, true, true, true).as_deref(),
            Some("Ctrl+Alt+Shift+Win+R")
        );
    }

    #[test]
    fn shift_alone_and_odd_keys_are_refused() {
        assert_eq!(
            chord("C", false, false, true, false),
            None,
            "Shift+C types a capital C"
        );
        assert_eq!(chord("c", false, false, false, false), None);
        assert_eq!(chord("\u{1b}", true, false, false, false), None, "Escape");
        assert_eq!(chord("ab", true, false, false, false), None);
        assert_eq!(chord("", true, false, false, false), None);
    }
}
