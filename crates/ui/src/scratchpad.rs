// SPDX-License-Identifier: GPL-3.0-or-later
//! The scratchpad window, and when its notes are old enough to clear.

use std::time::Duration;

use slint::ComponentHandle;

/// The choices on the Scratchpad page for clearing old notes, in days; 0 keeps
/// them.
pub const RETENTION_DAYS: [u32; 4] = [0, 1, 7, 30];

/// Notes last changed `age` ago are cleared when `days` (above 0) have passed.
pub fn expired(age: Duration, days: u32) -> bool {
    days > 0 && age >= Duration::from_secs(u64::from(days) * 24 * 60 * 60)
}

pub struct ScratchpadUi {
    window: crate::Scratchpad,
}

impl ScratchpadUi {
    pub fn new() -> Result<Self, slint::PlatformError> {
        Ok(Self {
            window: crate::Scratchpad::new()?,
        })
    }

    pub fn window(&self) -> &slint::Window {
        self.window.window()
    }

    /// Show it with the cursor in the text.
    pub fn show(&self) -> Result<(), slint::PlatformError> {
        self.window.show()?;
        self.window.invoke_focus_text();
        Ok(())
    }

    pub fn hide(&self) {
        let _ = self.window.hide();
    }

    pub fn is_visible(&self) -> bool {
        self.window.window().is_visible()
    }

    /// Showing, not minimized, and the window being typed in.
    pub fn is_active(&self) -> bool {
        use slint::winit_030::WinitWindowAccessor;
        self.is_visible()
            && self
                .window
                .window()
                .with_winit_window(|w| w.has_focus() && w.is_minimized() != Some(true))
                .unwrap_or(false)
    }

    /// Restore it if minimized and give it the keyboard.
    pub fn bring_forward(&self) {
        use slint::winit_030::WinitWindowAccessor;
        self.window.window().with_winit_window(|w| {
            w.set_minimized(false);
            w.focus_window();
        });
        self.window.invoke_focus_text();
    }

    pub fn set_dark(&self, dark: bool) {
        self.window.set_dark(dark);
    }

    pub fn text(&self) -> String {
        self.window.get_text().to_string()
    }

    pub fn set_text(&self, text: &str) {
        self.window.set_text(text.into());
    }

    pub fn set_status(&self, status: &str, warning: bool) {
        self.window.set_status(status.into());
        self.window.set_warning(warning);
    }

    pub fn on_edited(&self, f: impl Fn(String) + 'static) {
        self.window.on_edited(move |text| f(text.to_string()));
    }

    pub fn on_copy_all(&self, f: impl Fn() + 'static) {
        self.window.on_copy_all(f);
    }

    pub fn on_clear(&self, f: impl Fn() + 'static) {
        self.window.on_clear(f);
    }

    pub fn on_dismiss(&self, f: impl Fn() + 'static) {
        self.window.on_dismiss(f);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: Duration = Duration::from_secs(24 * 60 * 60);

    #[test]
    fn notes_clear_only_once_old_enough() {
        assert!(!expired(DAY * 400, 0));
        assert!(!expired(DAY - Duration::from_secs(1), 1));
        assert!(expired(DAY, 1));
        assert!(!expired(DAY * 6, 7));
        assert!(expired(DAY * 31, 30));
    }

    #[test]
    fn the_window_holds_its_text() {
        i_slint_backend_testing::init_no_event_loop();
        let pad = ScratchpadUi::new().expect("window");
        pad.set_text("milk, eggs");
        assert_eq!(pad.text(), "milk, eggs");
    }
}
