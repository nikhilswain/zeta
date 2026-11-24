// SPDX-License-Identifier: GPL-3.0-or-later
//! When the island opens and closes, from where the pointer is.

use super::goo::Pose;

/// Hovering this long opens the panel; a brush past only grows the pill.
pub const OPEN_AFTER_MS: u64 = 120;
/// Leaving the open panel for this long closes it.
pub const CLOSE_AFTER_MS: u64 = 160;
/// Scrolling on the closed island keeps it closed this long after.
pub const SCROLL_HOLD_MS: u64 = 900;

#[derive(Debug, Default)]
pub struct Presence {
    open: bool,
    /// Opens on a click and closes on a press outside, not on hover.
    click: bool,
    /// Just put down under the pointer: stay closed until it moves away.
    hold: bool,
    inside_since: Option<u64>,
    left_at: Option<u64>,
    /// Hovering does not open it before this: it is being scrolled on.
    quiet_until: u64,
}

impl Presence {
    /// `inside`: the pointer is over the shape; `file_over`: files are being
    /// dragged over the window; `wide`: the resting pill has something to
    /// show; `size`: the open panel's width and height.
    pub fn update(
        &mut self,
        t_ms: u64,
        inside: bool,
        file_over: bool,
        wide: bool,
        size: (f32, f32),
    ) -> Pose {
        if file_over {
            self.inside_since = None;
            return Pose::Drop;
        }
        if self.hold {
            self.hold = inside;
            self.inside_since = None;
            if inside {
                return Pose::Rest { wide };
            }
        }
        if self.click {
            self.inside_since = None;
            self.left_at = None;
        } else if inside {
            self.left_at = None;
            if t_ms < self.quiet_until {
                self.inside_since = None;
            } else if !self.open {
                let since = *self.inside_since.get_or_insert(t_ms);
                self.open = t_ms.saturating_sub(since) >= OPEN_AFTER_MS;
            }
        } else {
            self.inside_since = None;
            if self.open {
                let left = *self.left_at.get_or_insert(t_ms);
                if t_ms.saturating_sub(left) >= CLOSE_AFTER_MS {
                    self.open = false;
                    self.left_at = None;
                }
            }
        }
        if self.open {
            Pose::Open {
                width: size.0,
                height: size.1,
            }
        } else if inside {
            Pose::Hover
        } else {
            Pose::Rest { wide }
        }
    }

    /// Open now and stay open until the pointer leaves (after a drop, or for
    /// the shelf shaken open at the cursor).
    pub fn open_now(&mut self, t_ms: u64) {
        self.open = true;
        self.left_at = Some(t_ms);
    }

    /// Stay closed until the pointer has left.
    pub fn rest_until_left(&mut self) {
        self.close_now();
        self.hold = true;
    }

    /// The closed island was scrolled on: hovering waits a moment longer
    /// before it opens.
    pub fn scrolled(&mut self, t_ms: u64) {
        self.quiet_until = t_ms + SCROLL_HOLD_MS;
    }

    pub fn click_mode(&mut self, on: bool) {
        self.click = on;
    }

    /// The closed island was clicked.
    pub fn clicked(&mut self) {
        self.open = true;
        self.left_at = None;
    }

    /// The mouse was pressed somewhere off the island.
    pub fn pressed_outside(&mut self) {
        if self.click {
            self.close_now();
        }
    }

    /// Close now, whatever the pointer does.
    pub fn close_now(&mut self) {
        self.open = false;
        self.left_at = None;
    }

    pub fn is_open(&self) -> bool {
        self.open
    }
}

/// The shaken-open shelf lingers this long after the pointer and the drag
/// have left it.
pub const POPUP_GRACE_MS: u64 = 700;

/// When the shelf shaken open at the pointer goes away.
#[derive(Debug, Default)]
pub struct PopupLife {
    /// None until the first beat: a popup opened mid-drag starts pressed.
    was_down: Option<bool>,
    idle_since: Option<u64>,
}

impl PopupLife {
    /// True when the popup should close. `dragging`: files are being dragged
    /// (anywhere, or over the popup).
    pub fn update(&mut self, t_ms: u64, inside: bool, down: bool, dragging: bool) -> bool {
        let pressed = down && self.was_down == Some(false);
        self.was_down = Some(down);
        if pressed && !inside && !dragging {
            return true;
        }
        if inside || dragging {
            self.idle_since = None;
            return false;
        }
        let idle = *self.idle_since.get_or_insert(t_ms);
        t_ms.saturating_sub(idle) >= POPUP_GRACE_MS
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::island::goo::OPEN_WIDTH;
    use crate::island::open_height;

    #[test]
    fn hovering_grows_then_opens() {
        let mut p = Presence::default();
        assert_eq!(
            p.update(0, false, false, 0 > 0, (OPEN_WIDTH, open_height(0))),
            Pose::Rest { wide: false }
        );
        assert_eq!(
            p.update(10, true, false, 2 > 0, (OPEN_WIDTH, open_height(2))),
            Pose::Hover
        );
        assert_eq!(
            p.update(100, true, false, 2 > 0, (OPEN_WIDTH, open_height(2))),
            Pose::Hover
        );
        assert_eq!(
            p.update(140, true, false, 2 > 0, (OPEN_WIDTH, open_height(2))),
            Pose::open(open_height(2))
        );
        assert!(p.is_open());
    }

    #[test]
    fn a_brush_past_does_not_open() {
        let mut p = Presence::default();
        p.update(0, true, false, 0 > 0, (OPEN_WIDTH, open_height(0)));
        assert_eq!(
            p.update(60, false, false, 3 > 0, (OPEN_WIDTH, open_height(3))),
            Pose::Rest { wide: true }
        );
        assert_eq!(
            p.update(200, true, false, 3 > 0, (OPEN_WIDTH, open_height(3))),
            Pose::Hover
        );
    }

    #[test]
    fn leaving_closes_after_a_grace_period() {
        let mut p = Presence::default();
        p.update(0, true, false, 1 > 0, (OPEN_WIDTH, open_height(1)));
        p.update(200, true, false, 1 > 0, (OPEN_WIDTH, open_height(1)));
        assert!(p.is_open());
        assert!(matches!(
            p.update(300, false, false, 1 > 0, (OPEN_WIDTH, open_height(1))),
            Pose::Open { .. }
        ));
        assert!(matches!(
            p.update(500, true, false, 1 > 0, (OPEN_WIDTH, open_height(1))),
            Pose::Open { .. }
        ));
        assert!(matches!(
            p.update(600, false, false, 1 > 0, (OPEN_WIDTH, open_height(1))),
            Pose::Open { .. }
        ));
        assert_eq!(
            p.update(1001, false, false, 1 > 0, (OPEN_WIDTH, open_height(1))),
            Pose::Rest { wide: true }
        );
        assert!(!p.is_open());
    }

    #[test]
    fn dragging_files_over_shows_the_drop() {
        let mut p = Presence::default();
        assert_eq!(
            p.update(0, false, true, 0 > 0, (OPEN_WIDTH, open_height(0))),
            Pose::Drop
        );
        p.open_now(50);
        assert!(matches!(
            p.update(60, false, false, 1 > 0, (OPEN_WIDTH, open_height(1))),
            Pose::Open { .. }
        ));
        assert_eq!(
            p.update(500, false, false, 1 > 0, (OPEN_WIDTH, open_height(1))),
            Pose::Rest { wide: true }
        );
    }

    #[test]
    fn a_click_outside_closes_the_popup_at_once() {
        let mut life = PopupLife::default();
        assert!(!life.update(0, false, false, false));
        assert!(life.update(10, false, true, false));
    }

    #[test]
    fn a_click_inside_keeps_it() {
        let mut life = PopupLife::default();
        assert!(!life.update(0, true, true, false));
        assert!(!life.update(5000, true, false, false));
    }

    #[test]
    fn it_stays_while_files_are_dragged_then_lingers_briefly() {
        let mut life = PopupLife::default();
        // Opened mid-drag: the button is already down, that is not a click.
        assert!(!life.update(0, false, true, true));
        assert!(!life.update(3000, false, true, true));
        // The drag ended elsewhere.
        assert!(!life.update(3100, false, false, false));
        assert!(!life.update(3100 + POPUP_GRACE_MS - 1, false, false, false));
        assert!(life.update(3100 + POPUP_GRACE_MS, false, false, false));
    }

    #[test]
    fn coming_back_resets_the_grace() {
        let mut life = PopupLife::default();
        life.update(0, false, false, false);
        assert!(!life.update(600, true, false, false));
        assert!(!life.update(1200, false, false, false));
        assert!(!life.update(1800, false, false, false));
        assert!(life.update(1900, false, false, false));
    }

    #[test]
    fn scrolling_on_the_closed_island_holds_off_opening() {
        let mut p = Presence::default();
        let size = (400.0, 200.0);
        assert_eq!(p.update(0, true, false, true, size), Pose::Hover);
        p.scrolled(50);
        assert_eq!(p.update(500, true, false, true, size), Pose::Hover);
        assert_eq!(p.update(960, true, false, true, size), Pose::Hover);
        assert!(matches!(
            p.update(960 + OPEN_AFTER_MS, true, false, true, size),
            Pose::Open { .. }
        ));
    }

    #[test]
    fn click_mode_opens_on_a_click_and_closes_on_a_press_outside() {
        let mut p = Presence::default();
        p.click_mode(true);
        let size = (OPEN_WIDTH, 200.0);
        assert_eq!(p.update(0, true, false, false, size), Pose::Hover);
        assert_eq!(p.update(5_000, true, false, false, size), Pose::Hover);
        p.clicked();
        assert!(matches!(
            p.update(5_010, true, false, false, size),
            Pose::Open { .. }
        ));
        // The pointer leaving does not close it.
        assert!(matches!(
            p.update(60_000, false, false, false, size),
            Pose::Open { .. }
        ));
        p.pressed_outside();
        assert_eq!(
            p.update(60_010, false, false, false, size),
            Pose::Rest { wide: false }
        );
    }

    #[test]
    fn put_down_under_the_pointer_it_stays_closed_until_the_pointer_leaves() {
        let mut p = Presence::default();
        let size = (OPEN_WIDTH, 200.0);
        p.rest_until_left();
        assert_eq!(
            p.update(0, true, false, false, size),
            Pose::Rest { wide: false }
        );
        assert_eq!(
            p.update(9_000, true, false, false, size),
            Pose::Rest { wide: false }
        );
        p.update(9_010, false, false, false, size);
        p.update(9_020, true, false, false, size);
        assert!(matches!(
            p.update(9_020 + OPEN_AFTER_MS, true, false, false, size),
            Pose::Open { .. }
        ));
    }
}
