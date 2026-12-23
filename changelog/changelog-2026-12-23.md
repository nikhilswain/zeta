# Changelog — 2026-12-23

<!-- One file per day. Append only; never rewrite an earlier day. Written by tools/changelog.py. -->

## Added

- 03:46 — Shared screenshot and recording picker with opt-in system and mic audio, pause and resume, icon buttons and native window styling.
- 05:20 — Monitor focus under Window layout with editable shortcuts, per-screen history, exclusions and optional Discord and YouTube input focus.
- 05:31 — Battery readings for connected accessories, a Batteries list on the island, optional charging and low alerts and a pinned level.
- 05:46 — Added separate Island switches for recording time and pause, Cleaner and app update activity, and levels set through the tray volume and Displays brightness controls. The round and upright layouts show a compact percentage or icon.
- 06:24 — Local Preview and Stable launchers switch between a release-mode test build and the installed copy. Refresh Preview rebuilds and self-tests local code. Preview keeps independent data and labels its window and tray icon.

## Changed

- 03:46 — Settings now report independent scrolling controls on Home and Mouse and keyboard. Updated the tray, Island and Clipboard wording. Command bar gets focus dismissal, Acrylic and drive paths.
- 04:38 — Installed 0.1.2 over 0.1.1 and published v0.1.2. The website serves both downloads and version.json and includes the updated feature pages and Settings demo.
- 06:09 — Smart focus in Window layout now works across apps. One opt-in switch replaces the two app rules. Existing edits keep focus and ambiguous forms are left alone.
- 06:40 — The Island now defaults to the Explore grid with side buttons. Saved menu and button preferences still take precedence.
- 06:53 — UpdateLocal installs the newest build over the regular copy with the same data. Preview and Package now run fresh profiles only on demand. Status compares the installed executable against the build and package.

## Verified

- 04:11 — Windows debug build with zeta-ui opt-level 0. Workspace tests passed (592 sandboxed and the two shell integration tests on the desktop). Formatting, workspace Clippy with warnings denied, selftest and audit passed. Off-screen command-bar, text-grab, snap and pill smoke checks passed. Synthetic MP4 with AAC verified. Live audio devices and native focus, backdrop and animation still need a desktop trial.
- 04:32 — 0.1.2 passed cargo xtask all with 594 tests, 11 opt-in tests skipped, and the icon self-test and audit passing.
- 04:38 — Release self-test and off-screen command bar, screenshot, selection and recording controls passed. Settings stayed byte-identical. The site passed 93 tests, type and brand checks, build and SEO. Verified live download sizes, checksums, feed and installed update check.
- 05:31 — The Windows device reader matched the connected Bluetooth headset to its separate hands-free battery reading. Windows and Zeta both reported 80%.
- 05:49 — Two temporary windows switched between physical screens in 9 ms each way. UI Automation matched both sample edit labels. Windows denied activation of the separate field test, so typing focus in Discord and YouTube still needs a live check. Reviewed off-screen Settings, pill, drop, upright indicator and battery list renders.
- 05:50 — All 11 switches reported the expected changes under synthetic clicks in off-screen Settings. Windows debug checks with zeta-ui opt-level 0 passed 606 tests with 11 opt-in tests skipped. Self-test and audit passed.
- 06:12 — Seven native test cases covered a single Note field, an ambiguous form, password, read-only and disabled fields, a composer with search, and page search with an address bar. A synthetic window moved focus from a button to Note. Windows declined a separate activation. Live apps still need a trial. Off-screen clicks verified the four Monitor focus switches.
- 06:16 — Smart focus passed cargo xtask all on Windows with zeta-ui opt-level 0. 611 tests passed, 11 opt-in tests skipped. Formatting, Clippy, self-test and audit passed.
- 06:34 — Private testing passed cargo xtask all with 612 tests, 11 opt-in skips and zeta-ui opt-level 0 for debug. The optimized Preview build passed its self-test. Stable and Preview shortcuts opened the expected windows. Checked separate settings, blocked capture switches, simulated rollback and unchanged installed executable, settings and sign-in command.
- 06:46 — Island defaults passed 613 enabled tests with 11 opt-in skips, self-test and audit. The optimized build produced Grid with buttons in a fresh profile, retained explicit Tabs with buttons off, and preserved existing Preview settings through refresh.
- 06:54 — The optimized local build installed in place and passed self-test. Verified the original settings and personal data after launch. The update command recognized the installed build and left it running. Tested clean-copy cleanup with a simulated process. Workspace checks passed with 613 tests and 11 opt-in skips.
