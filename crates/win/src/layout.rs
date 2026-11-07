// SPDX-License-Identifier: GPL-3.0-or-later
//! Placement runtime: choose the window, choose the display, apply, verify,
//! remember the previous frame.

use std::collections::BTreeMap;

use zeta_layout::{
    LayoutAction, Options, Rect, adjacent_display_index, anchored, display_crossing,
    effective_action, neighbour_index, rect, rect_for_display,
};

use crate::Result;
use crate::monitors;
use crate::window::Window;

/// What a placement did, reported so a smoke test can assert it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Outcome {
    pub action: LayoutAction,
    pub requested: Rect,
    pub actual: Rect,
    /// The app clamped our frame (minimum size, aspect ratio) and the window was
    /// re-anchored inside its cell.
    pub clamped: bool,
}

/// The only windows a placement may touch.
fn eligible(window: Window) -> bool {
    !window.is_own_process() && window.is_visible() && window.is_resizable()
}

/// Applies placements and keeps the frames needed to undo them.
#[derive(Debug, Default)]
pub struct LayoutService {
    journal: BTreeMap<isize, Rect>,
    /// Last action per window: a repeat only means something on the window it
    /// was pressed on, never on whichever window happens to be next.
    previous: Option<(isize, LayoutAction)>,
    options: Options,
    side_repeat_cycles_thirds: bool,
}

impl LayoutService {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_options(options: Options) -> Self {
        Self {
            options,
            ..Self::default()
        }
    }

    pub fn set_options(&mut self, options: Options) {
        self.options = options;
    }

    /// The action the same window was last placed with, if it still exists.
    fn previous_for(&self, window: isize) -> Option<LayoutAction> {
        self.previous
            .filter(|(id, _)| *id == window)
            .map(|(_, action)| action)
    }

    /// Cycle a repeated side key through half/two thirds/third instead of
    /// crossing displays. Off by default, as upstream.
    pub fn set_side_repeat_cycles_thirds(&mut self, cycles: bool) {
        self.side_repeat_cycles_thirds = cycles;
    }

    /// Act on whatever the user is working in. `None` means "nothing suitable"
    /// rather than an error: our own windows, hidden windows and non-resizable
    /// windows are left alone.
    pub fn apply_foreground(&mut self, action: LayoutAction) -> Result<Option<Outcome>> {
        let Some(window) = Window::foreground() else {
            return Ok(None);
        };
        if !eligible(window) {
            return Ok(None);
        }
        // Restore with nothing remembered is a no-op, not an error.
        if action == LayoutAction::Restore && !self.journal.contains_key(&window.id()) {
            return Ok(None);
        }
        self.apply_to(window, action).map(Some)
    }

    /// Put the remembered frame back for whatever the user is working in.
    pub fn restore_foreground(&mut self) -> Result<Option<Outcome>> {
        let Some(window) = Window::foreground() else {
            return Ok(None);
        };
        if window.is_own_process() {
            return Ok(None);
        }
        let Some(previous) = self.journal.remove(&window.id()) else {
            return Ok(None);
        };
        window.set_frame(previous)?;
        self.previous = None;
        Ok(Some(Outcome {
            action: LayoutAction::Restore,
            requested: previous,
            actual: window.frame()?,
            clamped: false,
        }))
    }

    /// Apply a placement to a specific window. Public so tests and the smoke
    /// command can drive a window they own.
    pub fn apply_to(&mut self, window: Window, action: LayoutAction) -> Result<Outcome> {
        if action == LayoutAction::Restore {
            return self.restore_window(window);
        }

        let current = window.frame()?;
        let work = monitors::work_area_for(&window)?;
        let previous = self.previous_for(window.id());
        let resolved = effective_action(action, previous, self.side_repeat_cycles_thirds);
        let options = self.options;

        let (target_action, requested) = match self.other_display(window, resolved, work, options) {
            Some((action, target)) => (action, target),
            None => (resolved, rect(resolved, current, work, options)),
        };

        self.journal.entry(window.id()).or_insert(current);
        if self.journal.len() > 64
            && let Some(stale) = self.journal.keys().next().copied()
        {
            self.journal.remove(&stale);
        }

        window.set_frame(requested)?;
        let mut actual = window.frame()?;
        let mut clamped = false;
        if actual.w != requested.w || actual.h != requested.h {
            clamped = true;
            let retry = anchored(target_action, requested, (actual.w, actual.h), work);
            window.set_frame(retry)?;
            actual = window.frame()?;
        }

        self.previous = Some((window.id(), resolved));
        Ok(Outcome {
            action: target_action,
            requested,
            actual,
            clamped,
        })
    }

    fn restore_window(&mut self, window: Window) -> Result<Outcome> {
        let requested = self
            .journal
            .remove(&window.id())
            .ok_or(crate::Error::Unavailable("previous frame"))?;
        window.set_frame(requested)?;
        self.previous = None;
        Ok(Outcome {
            action: LayoutAction::Restore,
            requested,
            actual: window.frame()?,
            clamped: false,
        })
    }

    /// Display moves and edge crossing, when the action calls for them.
    fn other_display(
        &self,
        window: Window,
        action: LayoutAction,
        work: Rect,
        options: Options,
    ) -> Option<(LayoutAction, Rect)> {
        let crossing = display_crossing(
            action,
            self.previous_for(window.id()),
            self.side_repeat_cycles_thirds,
        );

        let destination = if let Some((_, direction)) = crossing {
            let monitors = monitors::monitors().ok()?;
            let frames: Vec<Rect> = monitors.iter().map(|m| m.work).collect();
            let here = monitors
                .iter()
                .position(|m| m.handle == monitors::monitor_handle_for(&window))?;
            frames[neighbour_index(here, &frames, direction)?]
        } else if matches!(
            action,
            LayoutAction::PreviousDisplay | LayoutAction::NextDisplay
        ) {
            let monitors = monitors::monitors().ok()?;
            let frames: Vec<Rect> = monitors.iter().map(|m| m.work).collect();
            let here = monitors
                .iter()
                .position(|m| m.handle == monitors::monitor_handle_for(&window))?;
            let forward = action == LayoutAction::NextDisplay;
            frames[adjacent_display_index(here, &frames, forward)?]
        } else {
            return None;
        };

        let current = window.frame().ok()?;
        let target = match crossing {
            // Crossing lands the opposite half on the new display.
            Some((crossed, _)) => rect(crossed, current, destination, options),
            None => rect_for_display(current, work, destination),
        };
        Some((action, target))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::monitors;

    fn own_window(frame: Rect) -> Window {
        monitors::init_process();
        Window::create_own("Zeta layout test", frame, false).expect("own window")
    }

    #[test]
    fn placements_land_where_the_pure_geometry_says() {
        let mut service = LayoutService::new();
        let window = own_window(Rect::new(120.0, 150.0, 800.0, 500.0));
        let work = monitors::work_area_for(&window).expect("work area");

        for action in [
            LayoutAction::LeftHalf,
            LayoutAction::RightHalf,
            LayoutAction::TopHalf,
            LayoutAction::TopLeft,
            LayoutAction::CenterThird,
        ] {
            let before = window.frame().expect("frame");
            let outcome = service.apply_to(window, action).expect("apply");
            assert_eq!(
                outcome.requested,
                rect(action, before, work, Options::default())
            );
            assert_eq!(
                outcome.actual,
                outcome.requested,
                "{} should be exact on our own window",
                action.id()
            );
            assert!(!outcome.clamped);
        }

        window.destroy_own().expect("destroy");
    }

    #[test]
    fn restore_returns_the_frame_from_before_the_first_placement() {
        let mut service = LayoutService::new();
        let start = Rect::new(120.0, 150.0, 800.0, 500.0);
        let window = own_window(start);

        service
            .apply_to(window, LayoutAction::LeftHalf)
            .expect("apply");
        service
            .apply_to(window, LayoutAction::RightHalf)
            .expect("apply");
        let restored = service
            .apply_to(window, LayoutAction::Restore)
            .expect("restore");

        assert_eq!(restored.actual, start);
        assert_eq!(window.frame().expect("frame"), start);
        // Restoring twice has nothing left to undo.
        assert!(service.apply_to(window, LayoutAction::Restore).is_err());

        window.destroy_own().expect("destroy");
    }

    #[test]
    fn repeating_top_half_maximizes_on_the_second_press() {
        let mut service = LayoutService::new();
        let window = own_window(Rect::new(120.0, 150.0, 800.0, 500.0));
        let work = monitors::work_area_for(&window).expect("work area");

        service
            .apply_to(window, LayoutAction::TopHalf)
            .expect("first");
        let second = service
            .apply_to(window, LayoutAction::TopHalf)
            .expect("second");

        assert_eq!(second.action, LayoutAction::Maximize);
        assert_eq!(window.frame().expect("frame"), work);

        window.destroy_own().expect("destroy");
    }

    #[test]
    fn repeat_state_is_scoped_to_the_window_it_was_pressed_on() {
        let mut service = LayoutService::new();
        let first = own_window(Rect::new(60.0, 60.0, 500.0, 400.0));
        let second = own_window(Rect::new(700.0, 60.0, 500.0, 400.0));

        service
            .apply_to(first, LayoutAction::LeftHalf)
            .expect("first");
        assert_eq!(
            service.previous_for(first.id()),
            Some(LayoutAction::LeftHalf)
        );
        // The old global state would leak the press onto this window and turn
        // its first Left into a display crossing.
        assert_eq!(service.previous_for(second.id()), None);

        let outcome = service
            .apply_to(second, LayoutAction::LeftHalf)
            .expect("second");
        assert_eq!(outcome.action, LayoutAction::LeftHalf);

        first.destroy_own().expect("destroy");
        second.destroy_own().expect("destroy");
    }

    #[test]
    fn gaps_come_from_the_options() {
        let window = own_window(Rect::new(120.0, 150.0, 800.0, 500.0));
        let work = monitors::work_area_for(&window).expect("work area");
        let options = Options {
            window_gap: 16.0,
            screen_gap: 8.0,
            margin_percent: 5.0,
        };

        let before = window.frame().expect("frame");
        let mut service = LayoutService::with_options(options);
        let outcome = service
            .apply_to(window, LayoutAction::LeftHalf)
            .expect("apply");

        assert_eq!(
            outcome.requested,
            rect(LayoutAction::LeftHalf, before, work, options)
        );
        assert_eq!(outcome.actual, outcome.requested);
        // The gap really moved the edge: a plain half starts at the frame edge.
        assert_eq!(
            outcome.requested.x,
            rect(LayoutAction::LeftHalf, before, work, Options::default()).x + 8.0
        );

        window.destroy_own().expect("destroy");
    }

    #[test]
    fn our_own_windows_are_never_eligible_targets() {
        let hidden = own_window(Rect::new(10.0, 10.0, 400.0, 300.0));
        assert!(!eligible(hidden));

        let visible = Window::create_own(
            "Zeta layout guard",
            Rect::new(10.0, 10.0, 400.0, 300.0),
            true,
        )
        .expect("own window");
        // Visible, but still ours: a placement must never move it.
        assert!(!eligible(visible));

        hidden.destroy_own().expect("destroy");
        visible.destroy_own().expect("destroy");
    }

    #[test]
    fn a_placement_on_a_gone_window_is_an_error_not_a_panic() {
        let mut service = LayoutService::new();
        let window = own_window(Rect::new(0.0, 0.0, 400.0, 300.0));
        window.destroy_own().expect("destroy");
        assert!(service.apply_to(window, LayoutAction::LeftHalf).is_err());
    }
}
