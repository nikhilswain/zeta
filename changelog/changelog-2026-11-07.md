# Changelog — 2026-11-07

<!-- One file per day. Append only; never rewrite an earlier day. Written by tools/changelog.py. -->

## Added

- 13:18 — Renamed the app to Zeta: crates zeta-*, binary zeta.exe, ZETA_DATA_DIR (ZED_DATA_DIR still read), data root %LOCALAPPDATA%\Zeta with a one-time move from the old zed folder.

## Verified

- 13:18 — cargo xtask all passes (fmt, clippy -D warnings, tests, selftest, audit) after the rename.
