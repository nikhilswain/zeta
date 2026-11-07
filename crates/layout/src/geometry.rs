// SPDX-License-Identifier: GPL-3.0-or-later
//! Placement geometry: one table of fractional cells plus three evaluators.
//!
//! Upstream computes every tile with the same eight expressions, so the port
//! stores *where* each cell starts and *how wide* it is instead of repeating
//! 34 branches of arithmetic.

use crate::action::LayoutAction;
use crate::rect::Rect;

/// A fraction of one axis, evaluated the same way upstream divides it.
#[derive(Debug, Clone, Copy)]
enum Span {
    Full,
    Half,
    Third,
    TwoThirds,
    Quarter,
}

impl Span {
    fn len(self, size: f64) -> f64 {
        match self {
            Span::Full => size,
            Span::Half => size / 2.0,
            Span::Third => size / 3.0,
            // Upstream multiplies the third, so mirror the operation order.
            Span::TwoThirds => size / 3.0 * 2.0,
            Span::Quarter => size / 4.0,
        }
    }
}

#[derive(Debug, Clone, Copy)]
enum Axis {
    Min,
    MinPlus(Span, u8),
    Mid,
    MidMinusHalf(Span),
    MaxMinus(Span),
}

impl Axis {
    fn at(self, min: f64, size: f64) -> f64 {
        match self {
            Axis::Min => min,
            Axis::MinPlus(span, times) => min + span.len(size) * f64::from(times),
            Axis::Mid => min + size / 2.0,
            Axis::MidMinusHalf(span) => min + size / 2.0 - span.len(size) / 2.0,
            Axis::MaxMinus(span) => (min + size) - span.len(size),
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Slot {
    x: Axis,
    y: Axis,
    w: Span,
    h: Span,
}

impl Slot {
    fn rect(self, frame: Rect) -> Rect {
        Rect::new(
            self.x.at(frame.min_x(), frame.w),
            self.y.at(frame.min_y(), frame.h),
            self.w.len(frame.w),
            self.h.len(frame.h),
        )
    }
}

/// Where a resized window keeps its edge when the app clamps the size.
#[derive(Debug, Clone, Copy)]
enum Align {
    Start,
    Center,
    End,
}

/// The fractional cell of every tiling placement. `None` means the action is
/// handled by [`special`] instead (whole screen, margin, centre, pass-through).
fn slot(action: LayoutAction) -> Option<Slot> {
    use Axis::*;
    use LayoutAction as L;
    use Span::*;

    let s = match action {
        L::LeftHalf => Slot {
            x: Min,
            y: Min,
            w: Half,
            h: Full,
        },
        L::RightHalf => Slot {
            x: Mid,
            y: Min,
            w: Half,
            h: Full,
        },
        L::TopHalf => Slot {
            x: Min,
            y: Mid,
            w: Full,
            h: Half,
        },
        L::BottomHalf => Slot {
            x: Min,
            y: Min,
            w: Full,
            h: Half,
        },
        L::CenterHalf => Slot {
            x: MidMinusHalf(Half),
            y: Min,
            w: Half,
            h: Full,
        },

        L::LeftThird => Slot {
            x: Min,
            y: Min,
            w: Third,
            h: Full,
        },
        L::CenterThird => Slot {
            x: MinPlus(Third, 1),
            y: Min,
            w: Third,
            h: Full,
        },
        L::RightThird => Slot {
            x: MaxMinus(Third),
            y: Min,
            w: Third,
            h: Full,
        },
        L::LeftTwoThirds => Slot {
            x: Min,
            y: Min,
            w: TwoThirds,
            h: Full,
        },
        L::RightTwoThirds => Slot {
            x: MaxMinus(TwoThirds),
            y: Min,
            w: TwoThirds,
            h: Full,
        },
        L::CenterTwoThirds => Slot {
            x: MidMinusHalf(TwoThirds),
            y: Min,
            w: TwoThirds,
            h: Full,
        },

        L::TopThird => Slot {
            x: Min,
            y: MaxMinus(Third),
            w: Full,
            h: Third,
        },
        L::MiddleThird => Slot {
            x: Min,
            y: MinPlus(Third, 1),
            w: Full,
            h: Third,
        },
        L::BottomThird => Slot {
            x: Min,
            y: Min,
            w: Full,
            h: Third,
        },
        L::TopTwoThirds => Slot {
            x: Min,
            y: MaxMinus(TwoThirds),
            w: Full,
            h: TwoThirds,
        },
        L::BottomTwoThirds => Slot {
            x: Min,
            y: Min,
            w: Full,
            h: TwoThirds,
        },

        L::TopQuarter => Slot {
            x: Min,
            y: MaxMinus(Quarter),
            w: Full,
            h: Quarter,
        },
        L::UpperMiddleQuarter => Slot {
            x: Min,
            y: MinPlus(Quarter, 2),
            w: Full,
            h: Quarter,
        },
        L::LowerMiddleQuarter => Slot {
            x: Min,
            y: MinPlus(Quarter, 1),
            w: Full,
            h: Quarter,
        },
        L::BottomQuarter => Slot {
            x: Min,
            y: Min,
            w: Full,
            h: Quarter,
        },
        L::LeftQuarter => Slot {
            x: Min,
            y: Min,
            w: Quarter,
            h: Full,
        },
        L::LeftMiddleQuarter => Slot {
            x: MinPlus(Quarter, 1),
            y: Min,
            w: Quarter,
            h: Full,
        },
        L::RightMiddleQuarter => Slot {
            x: MinPlus(Quarter, 2),
            y: Min,
            w: Quarter,
            h: Full,
        },
        L::RightQuarter => Slot {
            x: MaxMinus(Quarter),
            y: Min,
            w: Quarter,
            h: Full,
        },

        L::TopLeftSixth => Slot {
            x: Min,
            y: Mid,
            w: Third,
            h: Half,
        },
        L::TopCenterSixth => Slot {
            x: MinPlus(Third, 1),
            y: Mid,
            w: Third,
            h: Half,
        },
        L::TopRightSixth => Slot {
            x: MaxMinus(Third),
            y: Mid,
            w: Third,
            h: Half,
        },
        L::BottomLeftSixth => Slot {
            x: Min,
            y: Min,
            w: Third,
            h: Half,
        },
        L::BottomCenterSixth => Slot {
            x: MinPlus(Third, 1),
            y: Min,
            w: Third,
            h: Half,
        },
        L::BottomRightSixth => Slot {
            x: MaxMinus(Third),
            y: Min,
            w: Third,
            h: Half,
        },

        L::TopLeft => Slot {
            x: Min,
            y: Mid,
            w: Half,
            h: Half,
        },
        L::TopRight => Slot {
            x: Mid,
            y: Mid,
            w: Half,
            h: Half,
        },
        L::BottomLeft => Slot {
            x: Min,
            y: Min,
            w: Half,
            h: Half,
        },
        L::BottomRight => Slot {
            x: Mid,
            y: Min,
            w: Half,
            h: Half,
        },

        L::Maximize
        | L::MarginMaximize
        | L::FullScreen
        | L::Center
        | L::PreviousDisplay
        | L::NextDisplay
        | L::Restore => return None,
    };
    Some(s)
}

/// Edge anchoring for [`anchored`]. `None` = the action is not resized by an
/// anchor (whole screen, display moves, restore, full screen).
fn anchor(action: LayoutAction) -> Option<(Align, Align)> {
    use Align::{Center as C, End as E, Start as S};
    use LayoutAction as L;

    Some(match action {
        L::LeftHalf
        | L::LeftThird
        | L::LeftTwoThirds
        | L::LeftQuarter
        | L::LeftMiddleQuarter
        | L::BottomHalf
        | L::BottomThird
        | L::BottomTwoThirds
        | L::BottomQuarter
        | L::LowerMiddleQuarter
        | L::BottomLeft
        | L::BottomLeftSixth => (S, S),
        L::BottomCenterSixth => (C, S),
        L::BottomRight | L::BottomRightSixth => (E, S),
        L::RightHalf
        | L::RightThird
        | L::RightTwoThirds
        | L::RightQuarter
        | L::RightMiddleQuarter => (E, S),
        L::TopHalf
        | L::TopThird
        | L::TopTwoThirds
        | L::TopQuarter
        | L::UpperMiddleQuarter
        | L::TopLeft
        | L::TopLeftSixth => (S, E),
        L::TopRight | L::TopRightSixth => (E, E),
        L::TopCenterSixth => (C, E),
        L::CenterThird | L::CenterHalf | L::CenterTwoThirds => (C, S),
        L::MiddleThird => (S, C),
        L::MarginMaximize | L::Center => (C, C),
        L::Maximize | L::Restore | L::PreviousDisplay | L::NextDisplay | L::FullScreen => {
            return None;
        }
    })
}

/// Gaps and the margin percentage a placement uses.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Options {
    pub window_gap: f64,
    pub screen_gap: f64,
    pub margin_percent: f64,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            window_gap: 0.0,
            screen_gap: 0.0,
            margin_percent: Margin::DEFAULT_PERCENT,
        }
    }
}

/// The percentage margin used by `marginMaximize`.
pub struct Margin;

impl Margin {
    pub const DEFAULT_PERCENT: f64 = 5.0;
    pub const MAX_PERCENT: f64 = 25.0;

    /// Same clamp as upstream: non-finite falls back to the default, otherwise
    /// the range is 0–25%.
    pub fn sanitize(percent: f64) -> f64 {
        if !percent.is_finite() {
            return Self::DEFAULT_PERCENT;
        }
        percent.clamp(0.0, Self::MAX_PERCENT)
    }
}

/// Target frame for a placement, in bottom-left coordinates.
pub fn rect(action: LayoutAction, current: Rect, visible: Rect, options: Options) -> Rect {
    // Margin maximize, center and the pass-through actions keep their own
    // geometry; everything else is placed inside the screen-gapped frame.
    let frame = match action {
        LayoutAction::MarginMaximize
        | LayoutAction::Center
        | LayoutAction::Restore
        | LayoutAction::PreviousDisplay
        | LayoutAction::NextDisplay
        | LayoutAction::FullScreen => visible,
        _ => screen_gap_frame(visible, options.screen_gap),
    };

    let placed = match slot(action) {
        Some(slot) => slot.rect(frame).integral(),
        None => special(action, current, visible, frame, options),
    };

    match slot(action) {
        // Only tiling placements have neighbours to stay `window_gap` away from.
        Some(_) => window_gapped(placed, frame, options.window_gap),
        None => placed,
    }
}

fn special(
    action: LayoutAction,
    current: Rect,
    visible: Rect,
    frame: Rect,
    options: Options,
) -> Rect {
    match action {
        LayoutAction::Maximize => frame.integral(),
        LayoutAction::MarginMaximize => {
            let fraction = Margin::sanitize(options.margin_percent) / 100.0;
            visible
                .inset(visible.w * fraction, visible.h * fraction)
                .integral()
        }
        LayoutAction::Center => {
            let w = current.w.min(visible.w);
            let h = current.h.min(visible.h);
            Rect::new(visible.mid_x() - w / 2.0, visible.mid_y() - h / 2.0, w, h).integral()
        }
        LayoutAction::Restore
        | LayoutAction::PreviousDisplay
        | LayoutAction::NextDisplay
        | LayoutAction::FullScreen => current.integral(),
        _ => unreachable!("only non-tiling actions reach `special`"),
    }
}

/// The visible frame pulled in by the screen gap, keeping at least 80pt of
/// layout space per axis so an oversized gap degrades instead of inverting.
pub fn screen_gap_frame(visible: Rect, screen_gap: f64) -> Rect {
    if screen_gap <= 0.0 {
        return visible;
    }
    let dx = screen_gap.min(((visible.w - 80.0) / 2.0).max(0.0));
    let dy = screen_gap.min(((visible.h - 80.0) / 2.0).max(0.0));
    visible.inset(dx, dy)
}

/// Shave half the window gap off every edge a placement shares with a
/// neighbour, so two adjacent windows end up exactly `window_gap` apart.
fn window_gapped(rect: Rect, frame: Rect, window_gap: f64) -> Rect {
    if window_gap <= 0.0 {
        return rect;
    }
    let half = window_gap / 2.0;
    let mut r = rect;
    if r.min_x() - frame.min_x() > 1.0 {
        r.x += half;
        r.w -= half;
    }
    if frame.max_x() - r.max_x() > 1.0 {
        r.w -= half;
    }
    if r.min_y() - frame.min_y() > 1.0 {
        r.y += half;
        r.h -= half;
    }
    if frame.max_y() - r.max_y() > 1.0 {
        r.h -= half;
    }
    r.w = r.w.max(1.0);
    r.h = r.h.max(1.0);
    r.integral()
}

/// Where a window of `actual` size goes inside `target`: it keeps the edge the
/// placement asks for, then is clamped into the visible frame.
pub fn anchored(action: LayoutAction, target: Rect, actual: (f64, f64), visible: Rect) -> Rect {
    let Some((horizontal, vertical)) = anchor(action) else {
        return target.integral();
    };

    let (w, h) = (actual.0.max(1.0), actual.1.max(1.0));
    let x = align(horizontal, target.min_x(), target.w, w);
    let y = align(vertical, target.min_y(), target.h, h);

    let x = if w <= visible.w {
        x.clamp(visible.min_x(), visible.max_x() - w)
    } else {
        visible.min_x()
    };
    let y = if h <= visible.h {
        y.clamp(visible.min_y(), visible.max_y() - h)
    } else {
        visible.min_y()
    };
    Rect::new(x, y, w, h).integral()
}

fn align(how: Align, min: f64, span: f64, size: f64) -> f64 {
    match how {
        Align::Start => min,
        Align::Center => min + span / 2.0 - size / 2.0,
        Align::End => (min + span) - size,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::LayoutAction as L;

    /// The upstream fixture: a 1440x860 work area above a 40pt dock.
    const VISIBLE: Rect = Rect::new(0.0, 40.0, 1440.0, 860.0);
    const CURRENT: Rect = Rect::new(200.0, 200.0, 800.0, 500.0);

    fn place(action: L) -> Rect {
        rect(action, CURRENT, VISIBLE, Options::default())
    }

    fn with(action: L, window_gap: f64, screen_gap: f64) -> Rect {
        rect(
            action,
            CURRENT,
            VISIBLE,
            Options {
                window_gap,
                screen_gap,
                ..Options::default()
            },
        )
    }

    #[test]
    fn tiles_match_the_upstream_oracle() {
        // Copied from WindowLayoutFeatureTests (visibleFrame 1440x860 @ y=40).
        let expected: [(L, Rect); 34] = [
            (L::LeftHalf, Rect::new(0.0, 40.0, 720.0, 860.0)),
            (L::RightHalf, Rect::new(720.0, 40.0, 720.0, 860.0)),
            (L::TopHalf, Rect::new(0.0, 470.0, 1440.0, 430.0)),
            (L::BottomHalf, Rect::new(0.0, 40.0, 1440.0, 430.0)),
            (L::CenterHalf, Rect::new(360.0, 40.0, 720.0, 860.0)),
            (L::LeftThird, Rect::new(0.0, 40.0, 480.0, 860.0)),
            (L::CenterThird, Rect::new(480.0, 40.0, 480.0, 860.0)),
            (L::RightThird, Rect::new(960.0, 40.0, 480.0, 860.0)),
            (L::LeftTwoThirds, Rect::new(0.0, 40.0, 960.0, 860.0)),
            (L::RightTwoThirds, Rect::new(480.0, 40.0, 960.0, 860.0)),
            (L::CenterTwoThirds, Rect::new(240.0, 40.0, 960.0, 860.0)),
            (L::TopThird, Rect::new(0.0, 613.0, 1440.0, 287.0)),
            (L::MiddleThird, Rect::new(0.0, 326.0, 1440.0, 288.0)),
            (L::BottomThird, Rect::new(0.0, 40.0, 1440.0, 287.0)),
            (L::TopTwoThirds, Rect::new(0.0, 326.0, 1440.0, 574.0)),
            (L::BottomTwoThirds, Rect::new(0.0, 40.0, 1440.0, 574.0)),
            (L::TopQuarter, Rect::new(0.0, 685.0, 1440.0, 215.0)),
            (L::UpperMiddleQuarter, Rect::new(0.0, 470.0, 1440.0, 215.0)),
            (L::LowerMiddleQuarter, Rect::new(0.0, 255.0, 1440.0, 215.0)),
            (L::BottomQuarter, Rect::new(0.0, 40.0, 1440.0, 215.0)),
            (L::LeftQuarter, Rect::new(0.0, 40.0, 360.0, 860.0)),
            (L::LeftMiddleQuarter, Rect::new(360.0, 40.0, 360.0, 860.0)),
            (L::RightMiddleQuarter, Rect::new(720.0, 40.0, 360.0, 860.0)),
            (L::RightQuarter, Rect::new(1080.0, 40.0, 360.0, 860.0)),
            (L::TopLeftSixth, Rect::new(0.0, 470.0, 480.0, 430.0)),
            (L::TopCenterSixth, Rect::new(480.0, 470.0, 480.0, 430.0)),
            (L::TopRightSixth, Rect::new(960.0, 470.0, 480.0, 430.0)),
            (L::BottomLeftSixth, Rect::new(0.0, 40.0, 480.0, 430.0)),
            (L::BottomCenterSixth, Rect::new(480.0, 40.0, 480.0, 430.0)),
            (L::BottomRightSixth, Rect::new(960.0, 40.0, 480.0, 430.0)),
            (L::TopLeft, Rect::new(0.0, 470.0, 720.0, 430.0)),
            (L::TopRight, Rect::new(720.0, 470.0, 720.0, 430.0)),
            (L::BottomLeft, Rect::new(0.0, 40.0, 720.0, 430.0)),
            (L::BottomRight, Rect::new(720.0, 40.0, 720.0, 430.0)),
        ];
        for (action, want) in expected {
            assert_eq!(place(action), want, "{}", action.id());
        }
    }

    #[test]
    fn screen_gap_insets_before_placement() {
        assert_eq!(
            with(L::LeftHalf, 0.0, 32.0),
            Rect::new(32.0, 72.0, 688.0, 796.0)
        );
        assert_eq!(
            with(L::Maximize, 0.0, 32.0),
            Rect::new(32.0, 72.0, 1376.0, 796.0)
        );
        assert_eq!(
            with(L::LeftHalf, 16.0, 32.0),
            Rect::new(32.0, 72.0, 680.0, 796.0)
        );
    }

    #[test]
    fn window_gap_shaves_only_shared_edges() {
        assert_eq!(
            with(L::LeftHalf, 16.0, 0.0),
            Rect::new(0.0, 40.0, 712.0, 860.0)
        );
        assert_eq!(
            with(L::RightHalf, 16.0, 0.0),
            Rect::new(728.0, 40.0, 712.0, 860.0)
        );
        assert_eq!(
            with(L::CenterThird, 16.0, 0.0),
            Rect::new(488.0, 40.0, 464.0, 860.0)
        );
        assert_eq!(
            with(L::TopLeft, 32.0, 0.0),
            Rect::new(0.0, 486.0, 704.0, 414.0)
        );
    }

    #[test]
    fn placements_without_neighbours_ignore_the_window_gap() {
        let plain = Options::default();
        for action in [
            L::Center,
            L::MarginMaximize,
            L::Maximize,
            L::Restore,
            L::FullScreen,
            L::PreviousDisplay,
            L::NextDisplay,
        ] {
            assert_eq!(
                rect(
                    action,
                    CURRENT,
                    VISIBLE,
                    Options {
                        window_gap: 64.0,
                        ..plain
                    }
                ),
                rect(action, CURRENT, VISIBLE, plain),
                "{}",
                action.id()
            );
        }
    }

    #[test]
    fn oversized_screen_gap_keeps_80pt_instead_of_inverting() {
        assert_eq!(
            screen_gap_frame(Rect::new(0.0, 0.0, 100.0, 100.0), 128.0),
            Rect::new(10.0, 10.0, 80.0, 80.0)
        );
        assert_eq!(
            screen_gap_frame(Rect::new(0.0, 0.0, 400.0, 400.0), 128.0),
            Rect::new(128.0, 128.0, 144.0, 144.0)
        );
        assert_eq!(
            screen_gap_frame(Rect::new(0.0, 0.0, 60.0, 30.0), 128.0),
            Rect::new(0.0, 0.0, 60.0, 30.0)
        );
    }

    #[test]
    fn margin_maximize_uses_its_own_percentage_and_ignores_gaps() {
        assert_eq!(
            place(L::MarginMaximize),
            Rect::new(72.0, 83.0, 1296.0, 774.0)
        );
        let clamped = rect(
            L::MarginMaximize,
            CURRENT,
            VISIBLE,
            Options {
                margin_percent: 100.0,
                screen_gap: 32.0,
                window_gap: 16.0,
            },
        );
        assert_eq!(clamped, Rect::new(360.0, 255.0, 720.0, 430.0));
        let nan = rect(
            L::MarginMaximize,
            CURRENT,
            VISIBLE,
            Options {
                margin_percent: f64::NAN,
                ..Options::default()
            },
        );
        assert_eq!(nan, place(L::MarginMaximize));
        assert_eq!(Margin::sanitize(-3.0), 0.0);
        assert_eq!(Margin::sanitize(9.5), 9.5);
        assert_eq!(Margin::sanitize(40.0), Margin::MAX_PERCENT);
    }

    #[test]
    fn center_keeps_the_window_size_and_clamps_to_the_frame() {
        assert_eq!(place(L::Center), Rect::new(320.0, 220.0, 800.0, 500.0));
        assert_eq!(
            rect(
                L::Center,
                Rect::new(0.0, 0.0, 2000.0, 1200.0),
                VISIBLE,
                Options {
                    screen_gap: 32.0,
                    ..Options::default()
                }
            ),
            VISIBLE
        );
    }

    #[test]
    fn pass_through_actions_return_the_current_frame() {
        for action in [
            L::Restore,
            L::PreviousDisplay,
            L::NextDisplay,
            L::FullScreen,
        ] {
            assert_eq!(place(action), CURRENT, "{}", action.id());
        }
    }

    #[test]
    fn anchored_keeps_the_requested_edge_and_grows_inward() {
        let cases = [
            (
                L::LeftQuarter,
                Rect::new(0.0, 40.0, 360.0, 860.0),
                (600.0, 860.0),
                Rect::new(0.0, 40.0, 600.0, 860.0),
            ),
            (
                L::RightMiddleQuarter,
                Rect::new(720.0, 40.0, 360.0, 860.0),
                (600.0, 860.0),
                Rect::new(480.0, 40.0, 600.0, 860.0),
            ),
            (
                L::TopQuarter,
                Rect::new(0.0, 685.0, 1440.0, 215.0),
                (1440.0, 400.0),
                Rect::new(0.0, 500.0, 1440.0, 400.0),
            ),
            (
                L::MiddleThird,
                Rect::new(0.0, 326.0, 1440.0, 288.0),
                (1440.0, 400.0),
                Rect::new(0.0, 270.0, 1440.0, 400.0),
            ),
            (
                L::TopLeftSixth,
                Rect::new(0.0, 470.0, 480.0, 430.0),
                (600.0, 500.0),
                Rect::new(0.0, 400.0, 600.0, 500.0),
            ),
            (
                L::TopCenterSixth,
                Rect::new(480.0, 470.0, 480.0, 430.0),
                (600.0, 500.0),
                Rect::new(420.0, 400.0, 600.0, 500.0),
            ),
            (
                L::TopRightSixth,
                Rect::new(960.0, 470.0, 480.0, 430.0),
                (600.0, 500.0),
                Rect::new(840.0, 400.0, 600.0, 500.0),
            ),
            (
                L::BottomLeftSixth,
                Rect::new(0.0, 40.0, 480.0, 430.0),
                (300.0, 200.0),
                Rect::new(0.0, 40.0, 300.0, 200.0),
            ),
            (
                L::BottomCenterSixth,
                Rect::new(480.0, 40.0, 480.0, 430.0),
                (300.0, 200.0),
                Rect::new(570.0, 40.0, 300.0, 200.0),
            ),
            (
                L::BottomRightSixth,
                Rect::new(960.0, 40.0, 480.0, 430.0),
                (300.0, 200.0),
                Rect::new(1140.0, 40.0, 300.0, 200.0),
            ),
            (
                L::TopLeft,
                Rect::new(0.0, 470.0, 720.0, 430.0),
                (600.0, 500.0),
                Rect::new(0.0, 400.0, 600.0, 500.0),
            ),
            (
                L::TopRight,
                Rect::new(720.0, 470.0, 720.0, 430.0),
                (600.0, 500.0),
                Rect::new(840.0, 400.0, 600.0, 500.0),
            ),
            (
                L::BottomLeft,
                Rect::new(0.0, 40.0, 720.0, 430.0),
                (600.0, 500.0),
                Rect::new(0.0, 40.0, 600.0, 500.0),
            ),
            (
                L::BottomRight,
                Rect::new(720.0, 40.0, 720.0, 430.0),
                (600.0, 500.0),
                Rect::new(840.0, 40.0, 600.0, 500.0),
            ),
        ];
        for (action, target, actual, want) in cases {
            assert_eq!(
                anchored(action, target, actual, VISIBLE),
                want,
                "{}",
                action.id()
            );
        }
    }

    #[test]
    fn anchored_pins_an_oversizeta_window_to_the_leading_edge() {
        assert_eq!(
            anchored(
                L::LeftHalf,
                Rect::new(0.0, 40.0, 720.0, 860.0),
                (2000.0, 1200.0),
                VISIBLE
            ),
            Rect::new(0.0, 40.0, 2000.0, 1200.0)
        );
        assert_eq!(
            anchored(
                L::Maximize,
                Rect::new(0.0, 40.0, 1440.0, 860.0),
                (2000.0, 1200.0),
                VISIBLE
            ),
            VISIBLE
        );
    }
}
