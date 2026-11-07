// SPDX-License-Identifier: GPL-3.0-or-later
//! When the island opens and closes, from where the pointer is.

use super::goo::Pose;
use super::open_height;

/// Hovering this long opens the panel; a brush past only grows the pill.
pub const OPEN_AFTER_MS: u64 = 120;
/// Leaving the open panel for this long closes it.
pub const CLOSE_AFTER_MS: u64 = 400;

#[derive(Debug, Default)]
pub struct Presence {
    open: bool,
    inside_since: Option<u64>,
    left_at: Option<u64>,
}

impl Presence {
    /// `inside`: the pointer is over the shape; `file_over`: files are being
    /// dragged over the window; `count`: items on the shelf.
    pub fn update(&mut self, t_ms: u64, inside: bool, file_over: bool, count: usize) -> Pose {
        if file_over {
            self.inside_since = None;
            return Pose::Drop;
        }
        if inside {
            self.left_at = None;
            if !self.open {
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
                height: open_height(count),
            }
        } else if inside {
            Pose::Hover
        } else {
            Pose::Rest { wide: count > 0 }
        }
    }

    /// Open now and stay open until the pointer leaves (after a drop, or for
    /// the shelf shaken open at the cursor).
    pub fn open_now(&mut self, t_ms: u64) {
        self.open = true;
        self.left_at = Some(t_ms);
    }

    pub fn is_open(&self) -> bool {
        self.open
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hovering_grows_then_opens() {
        let mut p = Presence::default();
        assert_eq!(p.update(0, false, false, 0), Pose::Rest { wide: false });
        assert_eq!(p.update(10, true, false, 2), Pose::Hover);
        assert_eq!(p.update(100, true, false, 2), Pose::Hover);
        assert_eq!(
            p.update(140, true, false, 2),
            Pose::Open {
                height: open_height(2)
            }
        );
        assert!(p.is_open());
    }

    #[test]
    fn a_brush_past_does_not_open() {
        let mut p = Presence::default();
        p.update(0, true, false, 0);
        assert_eq!(p.update(60, false, false, 3), Pose::Rest { wide: true });
        assert_eq!(p.update(200, true, false, 3), Pose::Hover);
    }

    #[test]
    fn leaving_closes_after_a_grace_period() {
        let mut p = Presence::default();
        p.update(0, true, false, 1);
        p.update(200, true, false, 1);
        assert!(p.is_open());
        assert!(matches!(p.update(300, false, false, 1), Pose::Open { .. }));
        assert!(matches!(p.update(500, true, false, 1), Pose::Open { .. }));
        assert!(matches!(p.update(600, false, false, 1), Pose::Open { .. }));
        assert_eq!(p.update(1001, false, false, 1), Pose::Rest { wide: true });
        assert!(!p.is_open());
    }

    #[test]
    fn dragging_files_over_shows_the_drop() {
        let mut p = Presence::default();
        assert_eq!(p.update(0, false, true, 0), Pose::Drop);
        p.open_now(50);
        assert!(matches!(p.update(60, false, false, 1), Pose::Open { .. }));
        assert_eq!(p.update(500, false, false, 1), Pose::Rest { wide: true });
    }
}
