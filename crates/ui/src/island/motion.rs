// SPDX-License-Identifier: GPL-3.0-or-later
//! Where the island sits, when it hides, and the shake that opens the shelf
//! at the cursor. Screen units are physical pixels.

use crate::flyout::Rect;

/// Cursor travel before a press counts as a drag.
pub const DRAG_START: i32 = 10;
/// Smallest swing that counts as one shake.
pub const SWING: i32 = 24;
/// Direction changes needed, all inside [`WINDOW_MS`].
pub const REVERSALS: usize = 4;
pub const WINDOW_MS: u64 = 700;

/// Watches cursor samples while the left button is held and fires once per
/// press when the cursor is shaken left and right.
#[derive(Debug, Default)]
pub struct Shake {
    /// Where the press started, until the cursor has moved far enough to drag.
    start: Option<(i32, i32)>,
    dragging: bool,
    /// Current swing direction (-1, 0, 1) and its furthest x.
    direction: i32,
    extreme: i32,
    reversals: Vec<u64>,
    fired: bool,
}

impl Shake {
    pub fn sample(&mut self, t_ms: u64, x: i32, y: i32, down: bool) -> bool {
        if !down {
            *self = Shake::default();
            return false;
        }
        let Some(start) = self.start else {
            self.start = Some((x, y));
            self.extreme = x;
            return false;
        };
        if !self.dragging {
            if (x - start.0).abs().max((y - start.1).abs()) < DRAG_START {
                return false;
            }
            self.dragging = true;
        }
        let travel = x - self.extreme;
        if self.direction == 0 {
            if travel.abs() >= SWING {
                self.direction = travel.signum();
                self.extreme = x;
            }
        } else if travel.signum() == self.direction {
            self.extreme = x;
        } else if travel.abs() >= SWING {
            self.direction = -self.direction;
            self.extreme = x;
            self.reversals.push(t_ms);
            self.reversals
                .retain(|&at| t_ms.saturating_sub(at) <= WINDOW_MS);
        }
        if !self.fired && self.reversals.len() >= REVERSALS {
            self.fired = true;
            return true;
        }
        false
    }
}

/// Top-left of an island window `width` physical pixels wide: top centre.
pub fn island_origin(monitor: Rect, width: i32) -> (i32, i32) {
    let span = monitor.right - monitor.left;
    (monitor.left + (span - width) / 2, monitor.top)
}

/// Top-left of the island window for `anchor`: the top centre hugs the
/// monitor's top like a notch; the other spots keep clear of the taskbar.
pub fn anchored_origin(
    monitor: Rect,
    work: Rect,
    size: (i32, i32),
    anchor: super::goo::Anchor,
) -> (i32, i32) {
    let (ax, ay) = anchor.align();
    if (ax, ay) == (0, -1) {
        return island_origin(monitor, size.0);
    }
    let place = |a: i8, lo: i32, hi: i32, size: i32| match a {
        -1 => lo,
        0 => lo + (hi - lo - size) / 2,
        _ => hi - size,
    };
    (
        place(ax, work.left, work.right, size.0),
        place(ay, work.top, work.bottom, size.1),
    )
}

/// The spot nearest to where the island was let go: the screen in thirds,
/// and from the middle, whichever edge is closest.
pub fn nearest_anchor(at: (i32, i32), area: Rect) -> super::goo::Anchor {
    use super::goo::Anchor;
    let w = (area.right - area.left).max(1) as f32;
    let h = (area.bottom - area.top).max(1) as f32;
    let fx = ((at.0 - area.left) as f32 / w).clamp(0.0, 1.0);
    let fy = ((at.1 - area.top) as f32 / h).clamp(0.0, 1.0);
    let third = |f: f32| {
        if f < 1.0 / 3.0 {
            -1
        } else if f > 2.0 / 3.0 {
            1
        } else {
            0
        }
    };
    match (third(fx), third(fy)) {
        (0, -1) => Anchor::Top,
        (-1, -1) => Anchor::TopLeft,
        (1, -1) => Anchor::TopRight,
        (-1, 0) => Anchor::Left,
        (1, 0) => Anchor::Right,
        (0, 1) => Anchor::Bottom,
        (-1, 1) => Anchor::BottomLeft,
        (1, 1) => Anchor::BottomRight,
        _ => {
            let edges = [
                (fy * h, Anchor::Top),
                ((1.0 - fy) * h, Anchor::Bottom),
                (fx * w, Anchor::Left),
                ((1.0 - fx) * w, Anchor::Right),
            ];
            edges
                .into_iter()
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .map_or(Anchor::Top, |e| e.1)
        }
    }
}

/// Top-left for the shelf popped up at the cursor: the window's horizontal
/// centre on the cursor, its top `lift` above it, kept inside the work area.
pub fn popup_origin(cursor: (i32, i32), work: Rect, size: (i32, i32), lift: i32) -> (i32, i32) {
    let x = (cursor.0 - size.0 / 2).clamp(work.left, (work.right - size.0).max(work.left));
    let y = (cursor.1 - lift).clamp(work.top, (work.bottom - size.1).max(work.top));
    (x, y)
}

/// A window that covers its whole monitor and is not the desktop or taskbar.
/// A maximised window never counts: with the taskbar set to auto-hide it
/// covers the whole monitor too.
pub fn is_fullscreen(window: Rect, monitor: Rect, class: &str, maximised: bool) -> bool {
    const SHELL: [&str; 3] = ["Progman", "WorkerW", "Shell_TrayWnd"];
    !maximised
        && !SHELL.contains(&class)
        && window.left <= monitor.left
        && window.top <= monitor.top
        && window.right >= monitor.right
        && window.bottom >= monitor.bottom
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(shake: &mut Shake, samples: &[(u64, i32)]) -> usize {
        samples
            .iter()
            .filter(|&&(t, x)| shake.sample(t, x, 500, true))
            .count()
    }

    fn zigzag(start: u64, step_ms: u64, amplitude: i32, swings: usize) -> Vec<(u64, i32)> {
        let mut out = vec![(start, 500)];
        let mut t = start;
        for i in 0..swings {
            t += step_ms;
            let x = if i % 2 == 0 {
                500 + amplitude
            } else {
                500 - amplitude
            };
            out.push((t, x));
        }
        out
    }

    #[test]
    fn a_quick_shake_fires_once_per_press() {
        let mut shake = Shake::default();
        assert_eq!(run(&mut shake, &zigzag(0, 60, 40, 10)), 1);
        assert!(!shake.sample(2000, 500, 500, false));
        assert_eq!(run(&mut shake, &zigzag(3000, 60, 40, 10)), 1);
    }

    #[test]
    fn slow_or_small_swings_do_not_fire() {
        let mut shake = Shake::default();
        assert_eq!(run(&mut shake, &zigzag(0, 400, 40, 10)), 0);
        let mut shake = Shake::default();
        assert_eq!(run(&mut shake, &zigzag(0, 60, 8, 10)), 0);
    }

    #[test]
    fn a_straight_drag_does_not_fire() {
        let mut shake = Shake::default();
        let line: Vec<(u64, i32)> = (0..30).map(|i| (i * 16, 500 + i as i32 * 30)).collect();
        assert_eq!(run(&mut shake, &line), 0);
    }

    #[test]
    fn releasing_the_button_resets_the_count() {
        let mut shake = Shake::default();
        assert_eq!(run(&mut shake, &zigzag(0, 60, 40, 3)), 0);
        shake.sample(300, 500, 500, false);
        assert_eq!(run(&mut shake, &zigzag(400, 60, 40, 3)), 0);
    }

    const MON: Rect = Rect {
        left: 1920,
        top: 0,
        right: 1920 + 2560,
        bottom: 1440,
    };

    #[test]
    fn the_island_sits_top_centre_of_its_monitor() {
        assert_eq!(island_origin(MON, 900), (1920 + (2560 - 900) / 2, 0));
    }

    #[test]
    fn the_popup_centres_on_the_cursor_and_stays_on_screen() {
        assert_eq!(popup_origin((3000, 700), MON, (900, 390), 40), (2550, 660));
        assert_eq!(popup_origin((1930, 5), MON, (900, 390), 40), (1920, 0));
        assert_eq!(
            popup_origin((4470, 1430), MON, (900, 390), 40),
            (4480 - 900, 1440 - 390)
        );
    }

    #[test]
    fn fullscreen_means_covering_the_monitor_and_not_being_the_desktop() {
        assert!(is_fullscreen(MON, MON, "UnrealWindow", false));
        let bigger = Rect {
            left: MON.left - 8,
            top: -8,
            right: MON.right + 8,
            bottom: MON.bottom + 8,
        };
        assert!(is_fullscreen(bigger, MON, "Chrome_WidgetWin_1", false));
        assert!(!is_fullscreen(MON, MON, "Progman", false));
        assert!(!is_fullscreen(MON, MON, "WorkerW", false));
        let maximised = Rect {
            bottom: MON.bottom - 48,
            ..MON
        };
        assert!(!is_fullscreen(maximised, MON, "Notepad", true));
    }

    #[test]
    fn a_maximised_window_over_an_auto_hidden_taskbar_is_not_fullscreen() {
        let maximised = Rect {
            left: MON.left - 7,
            top: -7,
            right: MON.right + 7,
            bottom: MON.bottom + 7,
        };
        assert!(!is_fullscreen(
            maximised,
            MON,
            "WinUIDesktopWin32WindowClass",
            true
        ));
        assert!(is_fullscreen(
            maximised,
            MON,
            "WinUIDesktopWin32WindowClass",
            false
        ));
    }

    #[test]
    fn a_dropped_island_goes_to_the_nearest_spot() {
        use crate::island::goo::Anchor;
        let area = Rect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        assert_eq!(nearest_anchor((960, 10), area), Anchor::Top);
        assert_eq!(nearest_anchor((100, 100), area), Anchor::TopLeft);
        assert_eq!(nearest_anchor((1900, 540), area), Anchor::Right);
        assert_eq!(nearest_anchor((960, 1000), area), Anchor::Bottom);
        assert_eq!(nearest_anchor((1800, 1000), area), Anchor::BottomRight);
        // From the middle: the closest edge.
        assert_eq!(nearest_anchor((960, 500), area), Anchor::Top);
        assert_eq!(nearest_anchor((700, 560), area), Anchor::Bottom);
        assert_eq!(nearest_anchor((-50, 540), area), Anchor::Left);
    }
}
