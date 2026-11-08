// SPDX-License-Identifier: GPL-3.0-or-later
//! The island's timer: a countdown, focus sessions with breaks, or a
//! stopwatch.
//!
//! Time is wall-clock milliseconds passed in by the caller. A running timer
//! keeps only its anchor (a countdown's deadline, or the moment a stopwatch
//! read zero), so frames that come late, sleep and restarts cannot make it
//! drift; one that ran out while Zeta was closed reads as finished.

use std::fs;
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

pub const MIN_MINUTES: u32 = 1;
pub const MAX_MINUTES: u32 = 180;
pub const FOCUS_MINUTES: u32 = 25;
pub const SHORT_BREAK_MINUTES: u32 = 5;
pub const LONG_BREAK_MINUTES: u32 = 15;
/// Every this many focus sessions, the break is a long one.
pub const LONG_BREAK_EVERY: u32 = 4;

const MINUTE: u64 = 60_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    #[default]
    Timer,
    /// Focus sessions with a break after each.
    Focus,
    Stopwatch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Phase {
    Timer,
    Focus,
    ShortBreak,
    LongBreak,
    Stopwatch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", tag = "state")]
pub enum Run {
    #[default]
    Idle,
    /// A countdown's deadline, or when a stopwatch read zero.
    Running {
        anchor: i64,
    },
    Paused {
        reading: u64,
    },
    /// A countdown reached zero; it shows until the user moves on.
    Finished,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Timer {
    /// The mode the next start uses.
    pub mode: Mode,
    /// The countdown's length, for the Timer mode.
    pub minutes: u32,
    pub phase: Phase,
    pub run: Run,
    /// The current phase's length; 0 for a stopwatch.
    pub length_ms: u64,
    /// Focus sessions finished since the cycle began.
    pub focus_done: u32,
}

impl Default for Timer {
    fn default() -> Self {
        Self {
            mode: Mode::Timer,
            minutes: 10,
            phase: Phase::Timer,
            run: Run::Idle,
            length_ms: 10 * MINUTE,
            focus_done: 0,
        }
    }
}

impl Timer {
    /// Choose the mode; only while nothing runs.
    pub fn set_mode(&mut self, mode: Mode) -> bool {
        if self.run != Run::Idle || self.mode == mode {
            return false;
        }
        self.mode = mode;
        self.focus_done = 0;
        self.ready();
        true
    }

    /// Choose the countdown's length; only while nothing runs.
    pub fn set_minutes(&mut self, minutes: u32) -> bool {
        let minutes = minutes.clamp(MIN_MINUTES, MAX_MINUTES);
        if self.run != Run::Idle || self.minutes == minutes {
            return false;
        }
        self.minutes = minutes;
        self.ready();
        true
    }

    /// The phase a start would begin, shown while idle.
    fn ready(&mut self) {
        let (phase, minutes) = match self.mode {
            Mode::Timer => (Phase::Timer, self.minutes),
            Mode::Focus => (Phase::Focus, FOCUS_MINUTES),
            Mode::Stopwatch => (Phase::Stopwatch, 0),
        };
        self.phase = phase;
        self.length_ms = u64::from(minutes) * MINUTE;
    }

    pub fn start(&mut self, now: i64) {
        if self.run != Run::Idle {
            return;
        }
        self.ready();
        self.begin(now);
    }

    fn begin(&mut self, now: i64) {
        self.run = Run::Running {
            anchor: now.saturating_add(ms_i64(self.length_ms)),
        };
    }

    pub fn pause(&mut self, now: i64) {
        if let Run::Running { .. } = self.run {
            self.run = Run::Paused {
                reading: self.reading(now),
            };
        }
    }

    pub fn resume(&mut self, now: i64) {
        if let Run::Paused { reading } = self.run {
            let anchor = if self.counts_down() {
                now.saturating_add(ms_i64(reading))
            } else {
                now.saturating_sub(ms_i64(reading))
            };
            self.run = Run::Running { anchor };
        }
    }

    /// Stop and go back to choosing; a focus cycle starts over.
    pub fn reset(&mut self) {
        self.run = Run::Idle;
        self.focus_done = 0;
        self.ready();
    }

    /// Mark a countdown that reached zero as finished. Some only on the call
    /// that finishes it, so the caller alerts once: how long ago it ran out.
    pub fn finish_if_due(&mut self, now: i64) -> Option<u64> {
        match self.run {
            Run::Running { anchor } if self.counts_down() && now >= anchor => {
                self.run = Run::Finished;
                if self.phase == Phase::Focus {
                    self.focus_done += 1;
                }
                Some(ms_u64(now - anchor))
            }
            _ => None,
        }
    }

    /// After a finished phase: focus moves to its break and a break back to
    /// focus, each only when the user says so; a plain timer is dismissed.
    pub fn next(&mut self, now: i64) {
        if self.run != Run::Finished {
            return;
        }
        let (phase, minutes) = match self.phase {
            Phase::Focus if self.focus_done.is_multiple_of(LONG_BREAK_EVERY) => {
                (Phase::LongBreak, LONG_BREAK_MINUTES)
            }
            Phase::Focus => (Phase::ShortBreak, SHORT_BREAK_MINUTES),
            Phase::ShortBreak | Phase::LongBreak => (Phase::Focus, FOCUS_MINUTES),
            Phase::Timer | Phase::Stopwatch => {
                self.run = Run::Idle;
                self.ready();
                return;
            }
        };
        self.phase = phase;
        self.length_ms = u64::from(minutes) * MINUTE;
        self.begin(now);
    }

    pub fn counts_down(&self) -> bool {
        self.phase != Phase::Stopwatch
    }

    /// Something to show while the island rests: running, paused or done.
    pub fn is_active(&self) -> bool {
        self.run != Run::Idle
    }

    /// Time left on a countdown, or gone by on a stopwatch.
    pub fn reading(&self, now: i64) -> u64 {
        match self.run {
            Run::Idle => self.length_ms,
            Run::Running { anchor } if self.counts_down() => ms_u64(anchor.saturating_sub(now)),
            Run::Running { anchor } => ms_u64(now.saturating_sub(anchor)),
            Run::Paused { reading } => reading,
            Run::Finished => 0,
        }
    }

    /// 0..1 through a countdown, or -1 for a stopwatch.
    pub fn progress(&self, now: i64) -> f32 {
        if !self.counts_down() || self.length_ms == 0 {
            return -1.0;
        }
        1.0 - (self.reading(now) as f32 / self.length_ms as f32).min(1.0)
    }

    /// What the clock shows: a countdown rounds up, so it reads 0:00 only
    /// when done; a stopwatch never shows a second that has not passed.
    pub fn clock(&self, now: i64) -> String {
        let ms = self.reading(now);
        let secs = if self.counts_down() {
            ms.div_ceil(1000)
        } else {
            ms / 1000
        };
        clock(secs)
    }

    /// "Focus 2 of 4", "Short break", ...
    pub fn label(&self) -> String {
        match self.phase {
            Phase::Timer => "Timer".into(),
            Phase::Focus => {
                let done_in_round = if self.run == Run::Finished {
                    self.focus_done.saturating_sub(1)
                } else {
                    self.focus_done
                } % LONG_BREAK_EVERY;
                format!("Focus {} of {LONG_BREAK_EVERY}", done_in_round + 1)
            }
            Phase::ShortBreak => "Short break".into(),
            Phase::LongBreak => "Long break".into(),
            Phase::Stopwatch => "Stopwatch".into(),
        }
    }

    /// The button that moves on from a finished phase.
    pub fn next_label(&self) -> &'static str {
        match self.phase {
            Phase::Focus => "Start break",
            Phase::ShortBreak | Phase::LongBreak => "Start focus",
            Phase::Timer | Phase::Stopwatch => "Done",
        }
    }

    /// A missing or unreadable file is a fresh timer; odd values are mended.
    pub fn load(path: &Path) -> Self {
        let mut timer: Self = fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        timer.minutes = timer.minutes.clamp(MIN_MINUTES, MAX_MINUTES);
        timer.length_ms = timer.length_ms.min(u64::from(MAX_MINUTES) * MINUTE);
        let fits = match timer.phase {
            Phase::Stopwatch => timer.mode == Mode::Stopwatch,
            Phase::Timer => timer.mode == Mode::Timer && timer.length_ms > 0,
            _ => timer.mode == Mode::Focus && timer.length_ms > 0,
        };
        if timer.run == Run::Idle || !fits {
            timer.run = Run::Idle;
            timer.ready();
        }
        timer
    }

    /// Atomic replace, so a crash cannot leave half a file.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let temporary = path.with_extension("json.tmp");
        fs::write(&temporary, serde_json::to_vec(self)?)?;
        fs::rename(&temporary, path)
    }
}

/// "4:05", or "1:02:09" past an hour.
pub fn clock(secs: u64) -> String {
    let (h, m, s) = (secs / 3600, secs / 60 % 60, secs % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

fn ms_i64(ms: u64) -> i64 {
    i64::try_from(ms).unwrap_or(i64::MAX)
}

fn ms_u64(ms: i64) -> u64 {
    u64::try_from(ms).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const T0: i64 = 1_800_000_000_000;

    #[test]
    fn a_countdown_runs_pauses_resumes_and_finishes_once() {
        let mut timer = Timer::default();
        assert!(timer.set_minutes(2));
        assert_eq!(timer.clock(T0), "2:00");
        timer.start(T0);
        assert_eq!(timer.clock(T0 + 30_000), "1:30");
        assert_eq!(timer.clock(T0 + 30_400), "1:30", "rounds up");
        assert!((timer.progress(T0 + 60_000) - 0.5).abs() < 1e-6);
        timer.pause(T0 + 60_000);
        assert_eq!(
            timer.reading(T0 + 999_000),
            60_000,
            "paused time stands still"
        );
        timer.resume(T0 + 100_000);
        assert_eq!(timer.finish_if_due(T0 + 159_999), None);
        assert_eq!(timer.finish_if_due(T0 + 160_250), Some(250), "how late");
        assert_eq!(timer.finish_if_due(T0 + 170_000), None, "alerts once");
        assert_eq!(timer.clock(T0 + 170_000), "0:00");
        assert_eq!(timer.next_label(), "Done");
        timer.next(T0 + 170_000);
        assert_eq!(timer.run, Run::Idle);
        assert_eq!(timer.clock(T0), "2:00", "ready for the same again");
    }

    #[test]
    fn length_and_mode_change_only_while_idle() {
        let mut timer = Timer::default();
        assert!(timer.set_minutes(999));
        assert_eq!(timer.minutes, MAX_MINUTES);
        assert!(timer.set_minutes(0));
        assert_eq!(timer.minutes, MIN_MINUTES);
        timer.start(T0);
        assert!(!timer.set_minutes(30));
        assert!(!timer.set_mode(Mode::Stopwatch));
        timer.reset();
        assert!(timer.set_mode(Mode::Stopwatch));
        assert_eq!(timer.label(), "Stopwatch");
    }

    #[test]
    fn a_stopwatch_counts_up_and_never_finishes() {
        let mut timer = Timer::default();
        timer.set_mode(Mode::Stopwatch);
        timer.start(T0);
        assert_eq!(timer.clock(T0 + 1_999), "0:01", "never rounds up");
        assert_eq!(timer.finish_if_due(T0 + 10 * 3_600_000), None);
        assert_eq!(timer.clock(T0 + 3_729_000), "1:02:09");
        assert_eq!(timer.progress(T0 + 5_000), -1.0);
        timer.pause(T0 + 5_000);
        timer.resume(T0 + 60_000);
        assert_eq!(timer.reading(T0 + 61_000), 6_000);
    }

    #[test]
    fn focus_goes_to_breaks_and_every_fourth_is_long() {
        let mut timer = Timer::default();
        timer.set_mode(Mode::Focus);
        let mut now = T0;
        timer.start(now);
        let mut breaks = Vec::new();
        for round in 1..=4 {
            assert_eq!(timer.phase, Phase::Focus);
            assert_eq!(timer.label(), format!("Focus {round} of 4"));
            now += i64::from(FOCUS_MINUTES) * 60_000;
            assert!(timer.finish_if_due(now).is_some());
            assert_eq!(
                timer.label(),
                format!("Focus {round} of 4"),
                "still the one just done"
            );
            assert_eq!(timer.next_label(), "Start break");
            // A break starts only when asked, however long later.
            now += 3_600_000;
            timer.next(now);
            breaks.push(timer.phase);
            now += ms_i64(timer.length_ms);
            assert!(timer.finish_if_due(now).is_some());
            assert_eq!(timer.next_label(), "Start focus");
            timer.next(now);
        }
        assert_eq!(
            breaks,
            [
                Phase::ShortBreak,
                Phase::ShortBreak,
                Phase::ShortBreak,
                Phase::LongBreak
            ]
        );
        assert_eq!(timer.label(), "Focus 1 of 4", "a new round");
        timer.reset();
        assert_eq!(timer.focus_done, 0);
    }

    #[test]
    fn a_timer_that_ran_out_while_closed_reads_as_done_after_loading() {
        let dir = std::env::temp_dir().join(format!("zeta-timer-{}", std::process::id()));
        let path = dir.join("timer.json");
        let mut timer = Timer::default();
        timer.set_minutes(5);
        timer.start(T0);
        timer.save(&path).expect("save");
        let mut loaded = Timer::load(&path);
        assert_eq!(loaded, timer);
        assert_eq!(
            loaded.finish_if_due(T0 + 3_600_000),
            Some(3_300_000),
            "ran out 55 minutes ago"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_broken_file_is_a_fresh_timer_and_odd_values_are_mended() {
        let dir = std::env::temp_dir().join(format!("zeta-timer-bad-{}", std::process::id()));
        fs::create_dir_all(&dir).expect("dir");
        let path = dir.join("timer.json");
        fs::write(&path, "{not json").expect("write");
        assert_eq!(Timer::load(&path), Timer::default());
        fs::write(&path, r#"{"minutes": 5000, "mode": "focus"}"#).expect("write");
        let timer = Timer::load(&path);
        assert_eq!(timer.minutes, MAX_MINUTES);
        assert_eq!(timer.phase, Phase::Focus);
        assert_eq!(timer.length_ms, u64::from(FOCUS_MINUTES) * MINUTE);
        fs::write(
            &path,
            r#"{"mode": "timer", "phase": "timer", "lengthMs": 0, "length_ms": 0, "run": {"state": "running", "anchor": 5}}"#,
        )
        .expect("write");
        let timer = Timer::load(&path);
        assert_eq!(
            timer.run,
            Run::Idle,
            "a countdown of nothing is not running"
        );
        fs::write(
            &path,
            r#"{"mode": "timer", "phase": "stopwatch", "run": {"state": "paused", "reading": 5}}"#,
        )
        .expect("write");
        assert_eq!(
            Timer::load(&path).run,
            Run::Idle,
            "a phase from another mode"
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
