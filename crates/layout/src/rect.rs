// SPDX-License-Identifier: GPL-3.0-or-later
//! A rectangle in the upstream coordinate convention (bottom-left origin).

/// Bottom-left-origin rectangle with `f64` geometry, like `CGRect`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    pub const fn new(x: f64, y: f64, w: f64, h: f64) -> Self {
        Self { x, y, w, h }
    }

    pub fn min_x(self) -> f64 {
        self.x
    }

    pub fn max_x(self) -> f64 {
        self.x + self.w
    }

    pub fn mid_x(self) -> f64 {
        self.x + self.w / 2.0
    }

    pub fn min_y(self) -> f64 {
        self.y
    }

    pub fn max_y(self) -> f64 {
        self.y + self.h
    }

    pub fn mid_y(self) -> f64 {
        self.y + self.h / 2.0
    }

    /// `CGRect.insetBy(dx:dy:)`.
    pub fn inset(self, dx: f64, dy: f64) -> Self {
        Self::new(
            self.x + dx,
            self.y + dy,
            self.w - 2.0 * dx,
            self.h - 2.0 * dy,
        )
    }

    /// `CGRect.integral`: the smallest rectangle containing this one whose
    /// origin is floored and whose far edges are ceiled.
    pub fn integral(self) -> Self {
        let x = self.x.floor();
        let y = self.y.floor();
        let max_x = self.max_x().ceil();
        let max_y = self.max_y().ceil();
        Self::new(x, y, max_x - x, max_y - y)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integral_floors_the_origin_and_ceils_the_far_edge() {
        let r = Rect::new(0.0, 613.3333333333334, 1440.0, 286.66666666666663).integral();
        assert_eq!(r, Rect::new(0.0, 613.0, 1440.0, 287.0));
    }

    #[test]
    fn integral_handles_negative_origins() {
        let r = Rect::new(-40.5, -0.25, 10.5, 0.25).integral();
        assert_eq!(r, Rect::new(-41.0, -1.0, 11.0, 1.0));
    }

    #[test]
    fn helpers_match_cgrect() {
        let r = Rect::new(10.0, 20.0, 100.0, 40.0);
        assert_eq!((r.min_x(), r.max_x(), r.mid_x()), (10.0, 110.0, 60.0));
        assert_eq!((r.min_y(), r.max_y(), r.mid_y()), (20.0, 60.0, 40.0));
        assert_eq!(r.inset(5.0, 2.0), Rect::new(15.0, 22.0, 90.0, 36.0));
    }
}
