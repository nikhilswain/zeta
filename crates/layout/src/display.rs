// SPDX-License-Identifier: GPL-3.0-or-later
//! Display selection and transfer between displays.

use crate::rect::Rect;

/// Points a settle check allows a window to miss its target by; the same value
/// decides whether a window counts as filling its display.
pub const FRAME_TOLERANCE: f64 = 8.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Left,
    Right,
    Up,
    Down,
}

/// The display physically adjacent in `direction`, ordered by distance and then
/// by proximity on the other axis. `None` when nothing lies that way.
pub fn neighbour_index(current: usize, frames: &[Rect], direction: Direction) -> Option<usize> {
    let here = *frames.get(current)?;
    frames
        .iter()
        .enumerate()
        .filter(|(_, f)| match direction {
            Direction::Left => f.min_x() < here.min_x(),
            Direction::Right => f.min_x() > here.min_x(),
            Direction::Up => f.min_y() >= here.max_y(),
            Direction::Down => f.max_y() <= here.min_y(),
        })
        .min_by(|(a_index, a), (b_index, b)| {
            let (a_pos, b_pos) = match direction {
                Direction::Left | Direction::Right => (a.min_x(), b.min_x()),
                Direction::Up => (a.min_y(), b.min_y()),
                // Moving down, the facing edge is the far one.
                Direction::Down => (a.max_y(), b.max_y()),
            };
            let (a_mid, b_mid) = match direction {
                Direction::Left | Direction::Right => (
                    (a.mid_y() - here.mid_y()).abs(),
                    (b.mid_y() - here.mid_y()).abs(),
                ),
                Direction::Up | Direction::Down => (
                    (a.mid_x() - here.mid_x()).abs(),
                    (b.mid_x() - here.mid_x()).abs(),
                ),
            };
            let order = match direction {
                Direction::Right | Direction::Up => a_pos.total_cmp(&b_pos),
                Direction::Left | Direction::Down => b_pos.total_cmp(&a_pos),
            };
            order
                .then(a_mid.total_cmp(&b_mid))
                .then(a_index.cmp(b_index))
        })
        .map(|(index, _)| index)
}

/// Next/previous display in a stable left-to-right, top-to-bottom order, which
/// wraps around.
pub fn adjacent_display_index(
    current: usize,
    frames: &[Rect],
    moving_forward: bool,
) -> Option<usize> {
    if frames.len() < 2 {
        return None;
    }
    let here = *frames.get(current)?;
    let mut ordered: Vec<usize> = (0..frames.len()).collect();
    ordered.sort_by(|&a, &b| {
        let (a, b) = (frames[a], frames[b]);
        (a.min_x(), a.min_y(), a.w, a.h)
            .partial_cmp(&(b.min_x(), b.min_y(), b.w, b.h))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let position = ordered.iter().position(|&index| frames[index] == here)?;
    let step = if moving_forward { 1 } else { ordered.len() - 1 };
    Some(ordered[(position + step) % ordered.len()])
}

/// Move a window to another display without scaling it: keep its size (shrunk
/// only to fit) and its edge insets, so a right half stays on the right.
pub fn rect_for_display(current: Rect, source: Rect, destination: Rect) -> Rect {
    if source.w <= 0.0 || source.h <= 0.0 || destination.w <= 0.0 || destination.h <= 0.0 {
        return current.integral();
    }

    // A window that already fills the source still fills the destination.
    if current.w >= source.w - FRAME_TOLERANCE && current.h >= source.h - FRAME_TOLERANCE {
        return destination.integral();
    }

    let w = destination.w.min(current.w.max(1.0));
    let h = destination.h.min(current.h.max(1.0));
    let x = inset_origin(
        (source.min_x(), source.max_x()),
        (current.min_x(), current.max_x()),
        (destination.min_x(), destination.max_x()),
        w,
        false,
    );
    let y = inset_origin(
        (source.min_y(), source.max_y()),
        (current.min_y(), current.max_y()),
        (destination.min_y(), destination.max_y()),
        h,
        true,
    );

    Rect::new(
        x.clamp(destination.min_x(), destination.max_x() - w),
        y.clamp(destination.min_y(), destination.max_y() - h),
        w,
        h,
    )
    .integral()
}

/// Keep the inset from the leading edge, unless the window is already flush
/// with the trailing one. Near-zero slack keeps the preferred edge instead of
/// letting a one-point jitter fling the window across an ultrawide.
/// `(source, current, destination)` extents on one axis.
fn inset_origin(
    source: (f64, f64),
    current: (f64, f64),
    destination: (f64, f64),
    size: f64,
    prefer_max: bool,
) -> f64 {
    let (source_min, source_max) = source;
    let (current_min, current_max) = current;
    let (destination_min, destination_max) = destination;
    let min_inset = current_min - source_min;
    let max_inset = source_max - current_max;
    let slack = (source_max - source_min) - (current_max - current_min);

    if slack <= FRAME_TOLERANCE {
        return if prefer_max {
            destination_max - max_inset - size
        } else {
            destination_min + min_inset
        };
    }

    if prefer_max {
        if min_inset <= FRAME_TOLERANCE && min_inset < max_inset {
            return destination_min + min_inset;
        }
        return destination_max - max_inset - size;
    }

    if max_inset <= FRAME_TOLERANCE && max_inset < min_inset {
        return destination_max - max_inset - size;
    }
    destination_min + min_inset
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(x: f64, y: f64, w: f64, h: f64) -> Rect {
        Rect::new(x, y, w, h)
    }

    #[test]
    fn neighbour_picks_the_nearest_display_in_each_direction() {
        // Left portrait, main, right ultrawide.
        let frames = [
            r(0.0, 0.0, 1440.0, 900.0),
            r(-1200.0, -200.0, 1200.0, 1920.0),
            r(1440.0, 300.0, 2560.0, 1440.0),
        ];
        assert_eq!(neighbour_index(0, &frames, Direction::Left), Some(1));
        assert_eq!(neighbour_index(0, &frames, Direction::Right), Some(2));
        assert_eq!(neighbour_index(1, &frames, Direction::Right), Some(0));
        assert_eq!(neighbour_index(1, &frames, Direction::Left), None);
        assert_eq!(neighbour_index(2, &frames, Direction::Left), Some(0));
        assert_eq!(neighbour_index(9, &frames, Direction::Left), None);
    }

    #[test]
    fn vertical_neighbours_require_a_display_fully_beyond_the_edge() {
        let frames = [
            r(0.0, 0.0, 1440.0, 900.0),
            r(0.0, 900.0, 900.0, 1440.0),    // directly above
            r(0.0, -1200.0, 1920.0, 1200.0), // directly below
        ];
        assert_eq!(neighbour_index(0, &frames, Direction::Up), Some(1));
        assert_eq!(neighbour_index(0, &frames, Direction::Down), Some(2));
        assert_eq!(neighbour_index(1, &frames, Direction::Down), Some(0));
        assert_eq!(neighbour_index(2, &frames, Direction::Up), Some(0));
    }

    #[test]
    fn neighbour_ties_break_on_the_other_axis_then_index() {
        // Two displays to the right: the one closer to our vertical centre wins.
        let frames = [
            r(0.0, 0.0, 1000.0, 1000.0),
            r(1000.0, 2000.0, 800.0, 800.0),
            r(1000.0, -50.0, 800.0, 400.0),
        ];
        assert_eq!(neighbour_index(0, &frames, Direction::Right), Some(2));
    }

    #[test]
    fn next_and_previous_display_follow_a_stable_order_and_wrap() {
        let horizontal = [
            r(0.0, 0.0, 1440.0, 900.0),
            r(-1200.0, -200.0, 1200.0, 1920.0),
            r(1440.0, 300.0, 2560.0, 1440.0),
        ];
        assert_eq!(adjacent_display_index(0, &horizontal, false), Some(1));
        assert_eq!(adjacent_display_index(2, &horizontal, true), Some(1));

        let stacked = [
            r(0.0, 0.0, 1440.0, 900.0),
            r(0.0, 900.0, 900.0, 1440.0),
            r(0.0, -1200.0, 1920.0, 1200.0),
        ];
        assert_eq!(adjacent_display_index(0, &stacked, false), Some(2));
        assert_eq!(adjacent_display_index(0, &stacked, true), Some(1));

        assert_eq!(
            adjacent_display_index(0, &[r(0.0, 0.0, 10.0, 10.0)], true),
            None
        );
        assert_eq!(adjacent_display_index(3, &horizontal, true), None);
    }

    #[test]
    fn transfer_keeps_a_half_on_its_own_side() {
        let source = r(0.0, 40.0, 1440.0, 860.0);
        let next = r(1440.0, 80.0, 1920.0, 1000.0);
        assert_eq!(
            rect_for_display(r(720.0, 40.0, 720.0, 860.0), source, next),
            r(2640.0, 220.0, 720.0, 860.0)
        );
        assert_eq!(
            rect_for_display(r(0.0, 40.0, 720.0, 860.0), source, next),
            r(1440.0, 220.0, 720.0, 860.0)
        );
    }

    #[test]
    fn transfer_fills_the_destination_when_the_window_fills_the_source() {
        let source = r(0.0, 40.0, 1440.0, 860.0);
        let next = r(1440.0, 80.0, 1920.0, 1000.0);
        assert_eq!(rect_for_display(source, source, next), next);
        let almost = r(4.0, 44.0, 1432.0, 852.0);
        assert_eq!(rect_for_display(almost, source, next), next);
    }

    #[test]
    fn transfer_keeps_a_laptop_window_inside_an_ultrawide() {
        let source = r(0.0, 40.0, 1440.0, 860.0);
        let ultrawide = r(1440.0, 0.0, 3440.0, 1400.0);
        let current = r(200.0, 200.0, 800.0, 500.0);
        assert_eq!(
            rect_for_display(current, source, ultrawide),
            r(1640.0, 700.0, 800.0, 500.0)
        );
    }

    #[test]
    fn transfer_does_not_mistake_a_few_points_of_slack_for_a_right_edge() {
        let source = r(0.0, 40.0, 1440.0, 860.0);
        let ultrawide = r(1440.0, 0.0, 3440.0, 1400.0);
        assert_eq!(
            rect_for_display(r(2.0, 200.0, 1436.0, 500.0), source, ultrawide),
            r(1442.0, 700.0, 1436.0, 500.0)
        );
        assert_eq!(
            rect_for_display(r(6.0, 200.0, 1432.0, 500.0), source, ultrawide),
            r(1446.0, 700.0, 1432.0, 500.0)
        );
    }

    #[test]
    fn transfer_shrinks_to_fit_and_does_not_grow_back() {
        let source = r(0.0, 40.0, 1440.0, 860.0);
        let short = r(1440.0, 80.0, 1920.0, 400.0);
        let current = r(200.0, 200.0, 800.0, 500.0);
        let shrunk = rect_for_display(current, source, short);
        assert_eq!(shrunk, r(1640.0, 80.0, 800.0, 400.0));
        assert_eq!(
            rect_for_display(shrunk, short, source),
            r(200.0, 500.0, 800.0, 400.0)
        );
    }

    #[test]
    fn transfer_clamps_oversizeta_windows() {
        let source = r(0.0, 40.0, 1440.0, 860.0);
        let next = r(1440.0, 80.0, 1920.0, 1000.0);
        assert_eq!(
            rect_for_display(r(-40.0, 0.0, 2000.0, 1200.0), source, next),
            next
        );
    }
}
