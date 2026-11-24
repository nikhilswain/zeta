// SPDX-License-Identifier: GPL-3.0-or-later
//! Scrolling on the closed island: up and down for the volume, a sideways
//! swipe for the next or previous track.

/// This much scrolling up or down is one step of the volume.
pub const NOTCH: f32 = 30.0;
/// This much sideways is a swipe.
pub const SWIPE: f32 = 90.0;
/// One swipe skips one track: more sideways scrolling waits this long.
const SWIPE_REST_MS: u64 = 700;
/// Scrolling that stopped this long ago is not part of the next one.
const IDLE_MS: u64 = 350;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gesture {
    /// Volume steps, up positive.
    Volume(i32),
    Next,
    Previous,
}

#[derive(Debug, Default)]
pub struct Wheel {
    up: f32,
    across: f32,
    last_ms: u64,
    rest_until: u64,
}

impl Wheel {
    /// `dx`, `dy`: what was scrolled since the last call, as Slint gives it
    /// (up and right positive).
    pub fn feed(&mut self, dx: f32, dy: f32, t_ms: u64) -> Option<Gesture> {
        if t_ms.saturating_sub(self.last_ms) > IDLE_MS {
            (self.up, self.across) = (0.0, 0.0);
        }
        self.last_ms = t_ms;
        if dx.abs() > dy.abs() {
            self.up = 0.0;
            if t_ms < self.rest_until {
                return None;
            }
            self.across += dx;
            if self.across.abs() < SWIPE {
                return None;
            }
            // Fingers moving left pull the next track in from the right.
            let gesture = if self.across < 0.0 {
                Gesture::Next
            } else {
                Gesture::Previous
            };
            self.across = 0.0;
            self.rest_until = t_ms + SWIPE_REST_MS;
            Some(gesture)
        } else {
            self.across = 0.0;
            self.up += dy;
            let steps = (self.up / NOTCH).trunc();
            self.up -= steps * NOTCH;
            (steps != 0.0).then_some(Gesture::Volume(steps as i32))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wheel_click_is_two_volume_steps_and_small_moves_add_up() {
        let mut wheel = Wheel::default();
        assert_eq!(wheel.feed(0.0, 60.0, 0), Some(Gesture::Volume(2)));
        assert_eq!(wheel.feed(0.0, -60.0, 20), Some(Gesture::Volume(-2)));
        assert_eq!(wheel.feed(0.0, 12.0, 40), None);
        assert_eq!(wheel.feed(0.0, 12.0, 60), None);
        assert_eq!(wheel.feed(0.0, 12.0, 80), Some(Gesture::Volume(1)));
    }

    #[test]
    fn scrolling_that_stopped_is_forgotten() {
        let mut wheel = Wheel::default();
        assert_eq!(wheel.feed(0.0, 25.0, 0), None);
        assert_eq!(wheel.feed(0.0, 25.0, 1_000), None);
    }

    #[test]
    fn one_swipe_skips_one_track() {
        let mut wheel = Wheel::default();
        assert_eq!(wheel.feed(-50.0, 4.0, 0), None);
        assert_eq!(wheel.feed(-50.0, -3.0, 16), Some(Gesture::Next));
        // The rest of the same swipe.
        assert_eq!(wheel.feed(-200.0, 0.0, 32), None);
        assert_eq!(wheel.feed(-200.0, 0.0, 300), None);
        assert_eq!(wheel.feed(120.0, 0.0, 1_200), Some(Gesture::Previous));
    }

    #[test]
    fn a_swipe_does_not_move_the_volume() {
        let mut wheel = Wheel::default();
        assert_eq!(wheel.feed(0.0, 20.0, 0), None);
        assert_eq!(wheel.feed(-40.0, 20.0, 16), None);
        assert_eq!(wheel.feed(0.0, 20.0, 32), None, "the count started over");
    }
}
