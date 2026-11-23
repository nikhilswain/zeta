# Changelog — 2026-11-23

<!-- One file per day. Append only; never rewrite an earlier day. Written by tools/changelog.py. -->

## Added

- 21:35 — App icon: the island with a liquid drop on orange, embedded in zeta.exe with version details (apps/zeta/build.rs, windres), used by the windows and the tray (white or black with the taskbar); tools/icon.py draws the .ico files
- 22:28 — Update check: reads zeta.zerro.dev/version.json once a day and on Check now, shows a newer version on Home and General (apps/zeta/src/self_update.rs, zeta --update-check); approved in SAFETY.md
- 22:28 — zeta --quit asks the running Zeta to quit

## Changed

- 22:28 — Tray flyout restyled: large tiles with the icon top left, filled when on, a Recent clipboard heading and a full-width Open settings button; the UI smoke photographs it and clicks the button

## Verified

- 22:28 — zeta --update-check against the live site: the request went out and came back 404 (no version.json published yet), shown as Could not check for updates
