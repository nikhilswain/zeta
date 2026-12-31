use std::sync::Mutex;
use std::time::{Duration, Instant};
use zeta_settings::Settings;

use crate::{batteries, recorder};

#[derive(Clone, Debug, PartialEq)]
pub struct Indicator {
    pub icon: &'static str,
    pub text: String,
    pub level: Option<f32>,
}

impl Indicator {
    fn new(icon: &'static str, text: impl Into<String>) -> Self {
        Self {
            icon,
            text: text.into(),
            level: None,
        }
    }
    fn battery(change: batteries::Change) -> Self {
        Self {
            icon: change.icon,
            text: change.text,
            level: Some(f32::from(change.percent) / 100.0),
        }
    }
}

#[derive(Default)]
struct Feed {
    jobs: Vec<(u64, Indicator)>,
    next: u64,
    control: Option<(Instant, Indicator)>,
}

impl Feed {
    fn start(&mut self, indicator: Indicator) -> u64 {
        self.next += 1;
        self.jobs.push((self.next, indicator));
        self.next
    }
    fn set(&mut self, id: u64, item: Indicator) {
        if let Some((_, current)) = self.jobs.iter_mut().find(|(key, _)| *key == id) {
            *current = item;
        }
    }
    fn finish(&mut self, id: u64) {
        self.jobs.retain(|(key, _)| *key != id);
    }
    fn latest(&self, now: Instant, controls: bool, jobs: bool) -> Option<Indicator> {
        if controls
            && let Some((at, item)) = &self.control
            && now.saturating_duration_since(*at) < Duration::from_secs(2)
        {
            return Some(item.clone());
        }
        if jobs {
            self.jobs.last().map(|(_, s)| s.clone())
        } else {
            None
        }
    }
}

static FEED: std::sync::LazyLock<Mutex<Feed>> = std::sync::LazyLock::new(Mutex::default);

fn with_feed<T>(f: impl FnOnce(&mut Feed) -> T) -> T {
    f(&mut FEED.lock().unwrap_or_else(|err| err.into_inner()))
}

#[must_use]
pub struct Job(u64);

impl Job {
    pub fn start(icon: &'static str, description: &str) -> Self {
        Self(with_feed(|feed| {
            feed.start(Indicator::new(icon, description))
        }))
    }
    pub fn cleaning(&self, index: usize, total: usize) {
        let mut indicator = Indicator::new("\u{E74D}", format!("{} of {total}", index + 1));
        if total > 0 {
            indicator.level = Some(index as f32 / total as f32);
        }
        with_feed(|feed| feed.set(self.0, indicator));
    }
}
impl Drop for Job {
    fn drop(&mut self) {
        with_feed(|feed| feed.finish(self.0))
    }
}

pub fn level(icon: &'static str, value: f32) {
    let fraction = value.clamp(0.0, 1.0);
    let mut indicator = Indicator::new(icon, format!("{:.0}%", fraction * 100.0));
    indicator.level = Some(fraction);
    with_feed(|feed| feed.control = Some((Instant::now(), indicator)));
}

pub fn current(
    settings: &Settings,
    idle: bool,
    can_remind: bool,
    now: Instant,
) -> Option<Indicator> {
    let prefs = &settings.island;
    let tracking = settings.is_installed(zeta_core::Feature::BatteryTracker);
    if tracking && let Some(alert) = batteries::status(&settings.batteries, false) {
        return Some(Indicator::battery(alert));
    }
    if can_remind
        && !settings.screen_time.reminders.is_empty()
        && settings.is_installed(zeta_core::Feature::ScreenTime)
        && let Some(text) = crate::screen_time::notice(now)
    {
        return Some(Indicator::new("\u{E823}", text));
    }
    if (prefs.show_controls || prefs.show_jobs)
        && let Some(item) = with_feed(|feed| feed.latest(now, prefs.show_controls, prefs.show_jobs))
    {
        return Some(item);
    }
    if prefs.show_recording
        && let Some((paused, elapsed)) = recorder::status()
    {
        return Some(Indicator::new(
            if paused { "\u{E769}" } else { "\u{E7C8}" },
            elapsed,
        ));
    }
    if idle && tracking {
        batteries::status(&settings.batteries, true).map(Indicator::battery)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_new_job_finishing_reveals_the_previous_job() {
        let mut feed = Feed::default();
        let a = feed.start(Indicator::new("", "Scanning"));
        let b = feed.start(Indicator::new("", "Updating"));
        let now = Instant::now();
        assert_eq!(feed.latest(now, false, true).unwrap().text, "Updating");
        feed.finish(b);
        assert_eq!(feed.latest(now, false, true).unwrap().text, "Scanning");
        feed.finish(a);
        assert_eq!(feed.latest(now, false, true), None);
    }
    #[test]
    fn temporary_controls_expire_and_switches_are_independent() {
        let mut feed = Feed::default();
        let now = Instant::now();
        feed.start(Indicator::new("", "Working"));
        feed.control = Some((now, Indicator::new("", "80%")));
        assert_eq!(feed.latest(now, true, true).unwrap().text, "80%");
        assert_eq!(feed.latest(now, false, true).unwrap().text, "Working");
        assert_eq!(feed.latest(now + Duration::from_secs(2), true, false), None);
    }
}
