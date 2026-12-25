// SPDX-License-Identifier: GPL-3.0-or-later
use std::time::{Duration, Instant};
use zeta_ui::island::usage::span;

pub(super) struct Notice {
    text: String,
    created: Instant,
    shown: Option<Instant>,
}

impl Notice {
    pub(super) fn new(app: &str, minutes: u32, now: Instant) -> Self {
        Self {
            text: format!("{} · {app}", span(minutes.saturating_mul(60))),
            created: now,
            shown: None,
        }
    }

    pub(super) fn message(&mut self, now: Instant) -> Option<String> {
        // An open or hidden Island can delay the first visible frame.
        if self.shown.is_none()
            && now.saturating_duration_since(self.created) > Duration::from_secs(120)
        {
            return None;
        }
        let since = *self.shown.get_or_insert(now);
        (now.saturating_duration_since(since) < Duration::from_secs(10)).then(|| self.text.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_recent_notice_waits_for_the_island_to_close() {
        let now = Instant::now();
        let mut notice = Notice::new("Browser", 90, now);
        let first = now + Duration::from_secs(50);
        assert_eq!(notice.message(first).as_deref(), Some("1h 30m · Browser"));
        assert!(notice.message(first + Duration::from_secs(9)).is_some());
        assert!(notice.message(first + Duration::from_secs(10)).is_none());
        let mut stale = Notice::new("Browser", 90, now);
        assert!(stale.message(now + Duration::from_secs(121)).is_none());
    }
}
