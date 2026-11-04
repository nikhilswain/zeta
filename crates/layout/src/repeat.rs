// SPDX-License-Identifier: GPL-3.0-or-later
//! Repeat-key behaviour: side resizing cycles, edge crossing between displays.

use crate::action::LayoutAction;
use crate::display::Direction;

/// What a repeated key actually asks for.
pub fn effective_action(
    action: LayoutAction,
    previous: Option<LayoutAction>,
    side_repeat_cycles_thirds: bool,
) -> LayoutAction {
    if action == LayoutAction::TopHalf && previous == Some(LayoutAction::TopHalf) {
        return LayoutAction::Maximize;
    }
    if side_repeat_cycles_thirds && let Some(next) = side_cycle_action(action, previous) {
        return next;
    }
    action
}

/// Half, two thirds, one third, then back to the half — only for the same side.
pub fn side_cycle_action(
    action: LayoutAction,
    previous: Option<LayoutAction>,
) -> Option<LayoutAction> {
    let cycle: &[LayoutAction] = match action {
        LayoutAction::LeftHalf => &[
            LayoutAction::LeftHalf,
            LayoutAction::LeftTwoThirds,
            LayoutAction::LeftThird,
        ],
        LayoutAction::RightHalf => &[
            LayoutAction::RightHalf,
            LayoutAction::RightTwoThirds,
            LayoutAction::RightThird,
        ],
        _ => return None,
    };
    let index = cycle.iter().position(|&a| Some(a) == previous)?;
    Some(cycle[(index + 1) % cycle.len()])
}

/// Pushing a repeated half against the same edge moves the window to the
/// neighbouring display instead of re-applying the half.
pub fn display_crossing(
    action: LayoutAction,
    previous: Option<LayoutAction>,
    side_repeat_cycles_thirds: bool,
) -> Option<(LayoutAction, Direction)> {
    if previous != Some(action) {
        return None;
    }
    if side_repeat_cycles_thirds
        && matches!(action, LayoutAction::LeftHalf | LayoutAction::RightHalf)
    {
        return None;
    }
    Some(match action {
        LayoutAction::LeftHalf => (LayoutAction::RightHalf, Direction::Left),
        LayoutAction::RightHalf => (LayoutAction::LeftHalf, Direction::Right),
        LayoutAction::TopHalf => (LayoutAction::BottomHalf, Direction::Up),
        LayoutAction::BottomHalf => (LayoutAction::TopHalf, Direction::Down),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use LayoutAction as L;

    #[test]
    fn repeating_top_half_maximizes() {
        assert_eq!(
            effective_action(L::TopHalf, Some(L::TopHalf), false),
            L::Maximize
        );
        assert_eq!(
            effective_action(L::TopHalf, Some(L::BottomHalf), false),
            L::TopHalf
        );
        assert_eq!(effective_action(L::TopHalf, None, false), L::TopHalf);
    }

    #[test]
    fn side_cycle_walks_half_two_thirds_third() {
        assert_eq!(
            side_cycle_action(L::LeftHalf, Some(L::LeftHalf)),
            Some(L::LeftTwoThirds)
        );
        assert_eq!(
            side_cycle_action(L::LeftHalf, Some(L::LeftTwoThirds)),
            Some(L::LeftThird)
        );
        assert_eq!(
            side_cycle_action(L::LeftHalf, Some(L::LeftThird)),
            Some(L::LeftHalf)
        );
        // A right press after a left third starts the right cycle from the half.
        assert_eq!(side_cycle_action(L::RightHalf, Some(L::LeftThird)), None);
        assert_eq!(side_cycle_action(L::TopHalf, Some(L::TopHalf)), None);
    }

    #[test]
    fn cycling_thirds_spends_a_repeated_side_on_the_same_display() {
        assert_eq!(
            effective_action(L::LeftHalf, Some(L::LeftHalf), true),
            L::LeftTwoThirds
        );
        assert_eq!(display_crossing(L::LeftHalf, Some(L::LeftHalf), true), None);
        assert_eq!(
            display_crossing(L::LeftHalf, Some(L::LeftHalf), false),
            Some((L::RightHalf, Direction::Left))
        );
    }

    #[test]
    fn crossing_only_happens_on_the_same_action() {
        assert_eq!(display_crossing(L::TopHalf, None, false), None);
        assert_eq!(
            display_crossing(L::TopHalf, Some(L::BottomHalf), false),
            None
        );
        assert_eq!(
            display_crossing(L::TopHalf, Some(L::TopHalf), false),
            Some((L::BottomHalf, Direction::Up))
        );
        assert_eq!(
            display_crossing(L::BottomHalf, Some(L::BottomHalf), false),
            Some((L::TopHalf, Direction::Down))
        );
        assert_eq!(
            display_crossing(L::LeftThird, Some(L::LeftThird), false),
            None
        );
    }
}
