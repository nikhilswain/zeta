// SPDX-License-Identifier: GPL-3.0-or-later
//! The resting island's bars, moved by how loud the sound is. One loudness
//! reading becomes several bars that rise at once and fall at their own
//! pace, so quiet passages sit low and a beat makes them jump.

pub const BARS: usize = 4;

/// How fast a bar rises to a louder reading, and falls from it, per second.
const RISE: f32 = 38.0;
const FALL: [f32; BARS] = [7.0, 11.0, 5.5, 9.0];
/// Each bar's own slow sway, so equal loudness is not four equal bars.
const SWAY: [f32; BARS] = [5.1, 7.3, 6.2, 8.4];
const SHARE: [f32; BARS] = [0.82, 1.0, 0.9, 0.7];

#[derive(Debug, Clone, Default)]
pub struct Beat {
    levels: [f32; BARS],
    clock: f32,
}

impl Beat {
    /// `peak` is 0..1 as the sound meter gives it; `dt` seconds since the
    /// last reading. Returns each bar's height, 0..1.
    pub fn feed(&mut self, peak: f32, dt: f32) -> [f32; BARS] {
        let dt = dt.clamp(0.0, 0.1);
        self.clock += dt;
        // The meter is linear; ears are not.
        let loud = peak.clamp(0.0, 1.0).sqrt();
        for (i, level) in self.levels.iter_mut().enumerate() {
            let sway = 0.72 + 0.28 * (self.clock * SWAY[i] + i as f32 * 1.9).sin();
            let target = (loud * SHARE[i] * sway).clamp(0.0, 1.0);
            let rate = if target > *level { RISE } else { FALL[i] };
            *level += (target - *level) * (rate * dt).min(1.0);
        }
        self.levels
    }

    pub fn levels(&self) -> [f32; BARS] {
        self.levels
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(beat: &mut Beat, peak: f32, frames: usize) -> [f32; BARS] {
        (0..frames).fold([0.0; BARS], |_, _| beat.feed(peak, 0.033))
    }

    #[test]
    fn silence_is_flat_and_loud_is_tall() {
        let mut beat = Beat::default();
        assert_eq!(run(&mut beat, 0.0, 10), [0.0; BARS]);
        let loud = run(&mut beat, 0.8, 30);
        assert!(loud.iter().all(|level| (0.3..=1.0).contains(level)));
    }

    #[test]
    fn bars_jump_up_and_sink_back_slowly() {
        let mut beat = Beat::default();
        let hit = run(&mut beat, 1.0, 3);
        assert!(hit[1] > 0.5, "three frames reach most of the way: {hit:?}");
        let after = beat.feed(0.0, 0.033);
        assert!(after[1] > hit[1] * 0.5, "one quiet frame keeps most of it");
        assert!(run(&mut beat, 0.0, 60).iter().all(|level| *level < 0.02));
    }

    #[test]
    fn the_same_loudness_is_not_four_equal_bars() {
        let mut beat = Beat::default();
        let levels = run(&mut beat, 0.5, 40);
        let (low, high) = levels.iter().fold((1.0f32, 0.0f32), |(low, high), l| {
            (low.min(*l), high.max(*l))
        });
        assert!(high - low > 0.05);
    }

    #[test]
    fn a_long_gap_between_readings_does_not_overshoot() {
        let mut beat = Beat::default();
        assert!(beat.feed(1.0, 5.0).iter().all(|level| *level <= 1.0));
    }
}
