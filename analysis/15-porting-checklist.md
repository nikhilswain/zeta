# 15 — Porting checklist

Use this to track parity. A feature is **done** when its service, settings,
permissions, UI and recovery behaviour exist and its upstream tests (or
equivalents) pass.

## M0 — Foundations

- [ ] Codename, bundle id, icon, signing identity, update feed chosen
- [ ] Cargo workspace + `xtask bundle/sign/run`
- [ ] CI (fmt, clippy, tests, macOS check, selftest)
- [ ] Logging (`tracing` + os_log), crash-safe startup flag
- [ ] GPL headers + NOTICE + `LICENSE`

## M1 — Spine

- [ ] Accessory app + status item + popover
- [ ] Main menu (⌘Q/⌘W/⌘C/⌘V in Settings)
- [ ] Feature catalog (79 ids, groups, permissions, defaults)
- [ ] Feature registry (install/uninstall/sync, lazy bindings)
- [ ] Typed settings + defaults + sanitizers + migrations
- [ ] Settings backup/import (versioned, allowlist)
- [ ] Permissions center (AX, SR + portal)
- [ ] Launch at login + reopen recovery
- [ ] `--selftest` / `--dump` probes
- [ ] Feature hub + one settings form

## M2 — First features

- [ ] Keep awake (assertions, timer, battery, recovery)
- [ ] Scroll direction inverter (tap, exceptions, session handoff)
- [ ] Clipboard history (capture policy, storage, search, paste, auto-clear)
- [ ] Paste as plain text
- [ ] URL cleaner
- [ ] Text snippets
- [ ] Scratchpad

## M3 — Windows

- [ ] AX wrapper (timeouts, concurrency cap)
- [ ] Window layout actions + shortcuts + history
- [ ] Edge snap
- [ ] Modifier-drag gesture
- [ ] Window maximizer
- [ ] Auto quit
- [ ] Switcher (icons/list/simple mode)
- [ ] Switcher previews (SCK)
- [ ] Spaces bridge + hidden-Space hop (capability-gated)
- [ ] Dock preview
- [ ] Dock click
- [ ] Spaces order

## M4 — Monitor

- [ ] CPU + cores
- [ ] Memory + pressure + VM stats
- [ ] Network + local IP + speed test
- [ ] Disk + I/O
- [ ] Power/battery/peripherals
- [ ] Temperatures (SMC)
- [ ] GPU
- [ ] Connected devices
- [ ] Sampling plan/cadence
- [ ] Alerts + notifications
- [ ] Menu bar metric items/renderer
- [ ] Metric detail panels

## M5 — Capture

- [ ] Screenshot area/window/full screen
- [ ] Freeze-first selection + magnifier
- [ ] Editor tools/renderer/undo
- [ ] Backdrops/watermark/crop/expand
- [ ] Pin/quick preview/recent captures
- [ ] Share/copy/save/expiring link
- [ ] Scrolling capture
- [ ] OCR
- [ ] Color picker
- [ ] Camera preview

## M6 — Audio

- [ ] CoreAudio object/property layer
- [ ] Process tap + aggregate + IO proc
- [ ] Per-app volume/mute/boost
- [ ] Limiter + level compensation
- [ ] Per-app output routing
- [ ] Output/input priority
- [ ] Sound output switcher
- [ ] Headphone-disconnect behavior
- [ ] Mic mute/input
- [ ] Music launch blocker
- [ ] AirPlay routing
- [ ] Live equalizer

## M7 — Recorder/media

- [ ] SCK capture + AVAssetWriter
- [ ] System audio process tap + mic track
- [ ] Pause timeline
- [ ] Trim/crop/rate/audio mix
- [ ] Cursor/typing tracks + clicks
- [ ] Zoom keyframes + blur + overlays
- [ ] Export MP4/GIF
- [ ] Share expiring link
- [ ] Media batch tools
- [ ] Crash-safe fragmented file

## M8 — Island + agents

- [ ] Notch panel host + geometry (notched/simulated)
- [ ] Hover/expand/fullscreen/Mission Control
- [ ] Timer module
- [ ] Music module (MediaRemote/AppleScript)
- [ ] Clipboard/files/captures
- [ ] System module
- [ ] Calendar
- [ ] Notifications mirroring
- [ ] Downloads
- [ ] Camera
- [ ] Scratchpad
- [ ] Watch (OCR)
- [ ] Agents (Claude/Codex/Copilot/OpenCode)
- [ ] Lyrics/equalizer
- [ ] Mascot

## M9 — App management

- [ ] Uninstaller (leftovers, Trash, Homebrew)
- [ ] Cleaner (categories, schedule, WhatsApp)
- [ ] Homebrew manager
- [ ] App updates (store/brew/feeds)
- [ ] Self-update (atomic swap, signature, markers)
- [ ] Disk image installer
- [ ] Port manager
- [ ] Kill process
- [ ] Feedback

## M10 — Parity/polish

- [ ] All 13 locales (Fluent) + format validator
- [ ] Accessibility (VoiceOver labels, contrast, reduce motion)
- [ ] Multi-display/notch/crowded menu bar matrix
- [ ] macOS 14/15/26/27 CI
- [ ] Energy/performance budget
- [ ] Hardware matrix (SMC/DDC/audio/Bluetooth)
- [ ] Crash-recovery tests for every journal
- [ ] Notarization + DMG + Homebrew cask
- [ ] Privacy policy + security disclosure

## Per-feature acceptance template

For each feature, verify:

- [ ] Installed but off → no observers/taps/timers/processes.
- [ ] Uninstalled → UI gone, service stopped, settings preserved.
- [ ] First install enables the primary control only if never saved.
- [ ] Permission missing → feature off/degrades, never blocks input.
- [ ] Session switch/lock/wake handled.
- [ ] Quit/relaunch/crash restores any system mutation.
- [ ] Pure rules covered by tests (upstream suite or equivalent).
- [ ] No secrets/content in logs.
- [ ] Localized strings + permission explanation.
- [ ] No work while the panel/feature is closed (verify with `sample`/Instruments).
