# Changelog — 2026-11-07

<!-- One file per day. Append only; never rewrite an earlier day. Written by tools/changelog.py. -->

## Added

- 13:18 — Renamed the app to Zeta: crates zeta-*, binary zeta.exe, ZETA_DATA_DIR (ZED_DATA_DIR still read), data root %LOCALAPPDATA%\Zeta with a one-time move from the old zed folder.
- 13:20 — Builds now put WinLibs MinGW binutils (dlltool, as) on PATH via tools/env.ps1 and every cargo xtask command, failing with a pointer to the README when missing; tools/binutils-only.ps1 recreates the folder.
- 13:22 — Core now carries a generated Windows support table (native/adapt/drop per feature, from tools/windows_scope.py) plus the list of implemented features; the Features page will read it.
- 13:29 — The tray window now handles hotkeys, clipboard and timer messages in its own window proc and accepts a ShowSettings request (WM_COPYDATA), so it keeps working when Slint's event loop pumps the thread; new zeta-ui crate (Slint, fluent) and zeta --ui-probe to prove it. Left-click on the tray icon opens the panel; right-click keeps the menu.
- 13:33 — New zeta_win::fluent: picks Mica (settings window) or Acrylic (flyout) only on Windows 11 22H2+ with transparency on and high contrast off, applies it through DWM, reads dark mode/transparency/high contrast/animation settings, finds the tray icon rectangle and keeps overlay window styles in place.
- 13:36 — The tray host now runs inside the Slint event loop; all services (keep awake, layout, clipboard, URL cleaner, scrolling, hotkeys) live in one Runtime the settings UI will drive, with a per-feature status (On/Off/Removed/failure reason). An unreadable settings file no longer resets the running app to defaults; it keeps the last good copy.
- 13:39 — New view models in zeta-ui for the settings window: sidebar groups and pages, breadcrumbs, the Features page rows (installed / available / coming later, with kept settings), settings search, and release notes parsed from release-notes.md.
- 13:54 — New settings window (Slint, Fluent style) hosted inside the tray process: Mica backdrop that follows light/dark and falls back to a solid background, grouped sidebar showing only groups with installed features, breadcrumb title, settings search with keyboard-driven results that jump to and highlight a setting, icons-only sidebar below 860 px, and remembered size/position (ignored when that screen is gone). Closing hides it. zeta --ui [page] opens it in the running instance or starts Zeta with it; the old GDI panel moved to zeta --panel until it is removed. settings.json now stores window placement under "window" (the old "panel" key still loads).
- 14:09 — Settings window Home page: installed version (no update claim until updates exist), What's new from release-notes.md (expands to every release), one card per installed feature page with a live one-line status, the failure reason when a feature could not start, shortcut key caps, a Keep awake switch that also updates the tray menu, and a Get more features link. FeatureStatus moved into zeta-ui so the app and the UI share it.
- 14:22 — Settings window Features page: All / Installed (n) / Available / Coming later tabs, features grouped like the sidebar, Install and Remove buttons that start or stop the feature at once (no restart, no confirmation; settings are kept and a removed feature that was customised says so), and titles plus one-line descriptions for all 57 features still to come, worded for Windows.
- 14:35 — Settings window General page: App theme (Use Windows setting / Light / Dark) applied at once to the window and its Mica, saved as "appearance" in settings.json (an unknown value falls back to following Windows); Start with Windows shown but disabled until a startup entry is approved; About with version, licence, credit to Vorssaint and the data folder with an Open folder button. NOTICE now names the port Zeta.
- 14:38 — General page About no longer shows a credit row; it lists the version, licence and data folder.
- 14:46 — Settings window Keep awake page: on/off, keep the screen on too, stay awake for (until turned off / 30 min / 1 h / 2 h / 4 h; a custom value set with zeta --set is listed as-is) and stop below a battery level (off / 10 / 20 / 30 %). Both limits now actually work: Keep awake turns itself off when its time is up or, on battery, below the chosen level (checked every 2 s); the status line shows the time left.

## Verified

- 13:18 — cargo xtask all passes (fmt, clippy -D warnings, tests, selftest, audit) after the rename.
- 13:20 — cargo xtask all passes with the binutils PATH prefix; env.ps1 resolves dlltool from binutils-only.
- 13:29 — zeta --ui-probe: hotkey and UI request both delivered under the Slint loop; cargo xtask all passes.
- 13:39 — cargo xtask all passes after the Runtime and view-model tasks (fmt, clippy -D warnings, workspace tests, selftest, audit).
- 13:54 — Settings window checked by hand in the sandbox: Mica visible, group highlighted for a feature page, second zeta --ui general switched the running window and exited 0, close hid the window and saved placement, relaunch restored it, narrow window showed the icon sidebar. cargo xtask all passes.
- 14:09 — Home page checked in the sandbox: cards and summaries render, Keep awake switch flipped through UI Automation saved keepAwake=true and updated the card, flipped back off; switch exposes the name Keep awake to screen readers. cargo xtask all passes.
- 14:22 — Features page checked in the sandbox through UI Automation: Remove Smooth scrolling dropped it from Installed (8 -> 7) and zeta --features reported it not installed; Install from the Available tab brought it back. cargo xtask all passes.
- 14:35 — General page checked in the sandbox in dark and in light (appearance=light): theme, Mica and controls follow; cargo xtask all passes. Open folder was not pressed (it would open Explorer on the desktop).
- 14:46 — Keep awake page checked in the sandbox through UI Automation: switching it on with a 30 min duration showed 'for another 30 min', the screen switch and on/off were written to settings.json; expiry and battery floor covered by runtime tests. cargo xtask all passes.
