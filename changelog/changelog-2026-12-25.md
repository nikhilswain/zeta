# Changelog — 2026-12-25

<!-- One file per day. Append only; never rewrite an earlier day. Written by tools/changelog.py. -->

## Added

- 16:29 — Screen time now summarizes the last seven days in Settings and the Island. Select a day on the chart to see which apps you used that day.
- 16:38 — Choose a daily reminder for a recent app in Screen time. The Island lets you know when you reach that amount of time without interrupting the app.
- 16:48 — The Command bar now includes a window picker. Ctrl+Tab filters open windows by title, app or display. Tab cycles through matches and Enter switches.
- 16:56 — Open an agent in the Island for seven days of exact token and request counts, daily API estimates and a weekly total.

## Changed

- 16:09 — The Island reopens the last section you chose, including after restarting Zeta. A file drop can still bring up Shelf temporarily.
- 16:18 — Agents shows Codex usage and updated API estimates, including on compact cards. Unpriced models keep their token counts and show No rate instead of a zero cost.

## Verified

- 17:10 — 630 tests passed, along with Clippy, self-test and audit. The development UI ran without optimization. Checked the Island, app reminders and window picker with sample data, including navigation during updates.
- 17:26 — The optimized build passed 44 Island checks and four Command bar checks. The picker test starts in an empty folder and selects by display. Two test windows also kept the correct display labels after swapping monitors.
