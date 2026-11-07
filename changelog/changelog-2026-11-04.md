# Changelog — 2026-11-04

<!-- One file per day. Append only; never rewrite an earlier day. Written by tools/changelog.py. -->

## Added

- 16:41 — analysis/16-windows-target.md: Windows target research (environment audit, M0-W slice, per-feature verdicts, risks).
- 16:41 — tools/windows_scope.py + analysis/generated/windows-scope.{md,json}: 79/79 features classified by Windows verdict, tier, effort, Win32 API and crate.
- 16:41 — tools/changelog.py + changelog/: append-only daily changelog convention (this file).
- 16:58 — Cargo workspace: crates/{core,settings,win} + apps/zed + xtask; rust-toolchain.toml pins stable-x86_64-pc-windows-gnu; .cargo/config.toml adds the xtask alias; release profile is LTO fat + panic=abort.
- 16:58 — crates/core: Feature enum generated from FeatureCatalog.swift (79 ids), FeatureGroup (8), Permission (12), Availability + Essential/Windows/Battery presets, all OS-neutral.
- 16:58 — crates/settings: typed Settings + KeepAwakeSettings, sanitizers, sandbox-aware Store, atomic save, corrupt-file recovery.
- 16:58 — crates/win: tray (hidden window + Shell_NotifyIconW + popup menu), KeepAwake RAII guard (SetThreadExecutionState), screen/work-area probes.
- 16:58 — apps/zed: zed binary with tray loop, --selftest, --keep-awake SECS, --tray-smoke MS.
- 16:58 — tools/gen_core_features.py (drift-proof enum), tools/env.ps1 (session PATH + sandbox), SAFETY.md (hard rules + approval protocol), xtask audit + audit-rules.txt, .sandbox gitignore.
- 17:06 — crates/layout: pure window-layout geometry ported 1:1 from WindowLayoutSupport.swift — 41 actions with stable ids/capabilities, one fractional-cell table instead of 41 branches, screen gap (80pt floor), window gap (half-shave on shared edges), margin maximize (0-25% clamp), center, anchored resizing, repeat cycles, display neighbours and transfer.
- 17:06 — crates/layout tests: 30 tests pinning the upstream oracle values (visible frame 0,40,1440x860 and window 200,200,800x500), the sixths/quarters/thirds rounding cases, gap combinations, oversized-frame clamping, display transfer assertions and neighbour tie-breaks.
- 17:13 — crates/win/monitors.rs: EnumDisplayMonitors work areas, MonitorFromWindow lookup, bottom-left flip (an involution), per-monitor DPI awareness opt-in.
- 17:13 — crates/win/window.rs: foreground window discovery, own-process/hidden/resizable guards, GetWindowRect/SetWindowPos with SWP_NOACTIVATE|SWP_NOZORDER, own-window creation for smoke tests, message pump.
- 17:13 — crates/win/hotkeys.rs: thread-registered global hotkeys with MOD_NOREPEAT, drop unregisters, duplicate registration rejected.
- 17:13 — crates/win/layout.rs: LayoutService (journal + previous action + clamped-size re-anchor), display moves and edge crossing, quiet restore when nothing is journalled.
- 17:13 — apps/zed: 14 default Ctrl+Alt bindings, --hotkeys and --layout-smoke commands, WM_HOTKEY handling in the tray pump.
- 17:16 — zed --hotkey-pump ID: posts WM_HOTKEY to our own thread and prints what the pump saw, proving the message path without synthesising input.
- 17:32 — Startup now prints where the icon is (notification area, under ^), how to open the menu, and how to test; the tray tooltip names the chords.
- 17:38 — zed --settings prints the layout options; zed --set windowGap|screenGap|marginPercent|sideCycle writes them (sanitized on load).
- 17:43 — Renamed the project to zed: packages zed-core, zed-layout, zed-settings, zed-win and the zed binary (apps/zed); data root %LOCALAPPDATA%\zed, env ZED_DATA_DIR, mutex and window classes zed*; docs and changelog follow. Upstream "Vorssaint" references stay for GPL attribution.
- 17:46 — zed-clipboard: text history, newest first, with dedupe/promotion, a 1M-character cap, pinned entries that survive clear and eviction, sanitized load and atomic save.
- 17:46 — zed-win clipboard layer: text read/write with retry, Clipboard Viewer Ignore honoured, WM_CLIPBOARDUPDATE listener on the tray window.
- 17:46 — zed records every clipboard change to clipboard.json; --clipboard, --clipboard-clear and --clipboard-smoke (writes a marker itself, proves the listener and the capture).
- 17:47 — zed-urlcleaner: tracking-parameter removal ported from URLCleaning.swift — global list, utm_ prefix rule, per-host rules for YouTube/X/Reddit/TikTok and friends, percent-decoded names, bare flags, fragment and escapes preserved, non-http links rejected.
- 17:47 — zed --clean URL prints the cleaned link and the names removed; --clean-clipboard rewrites the clipboard in place; Ctrl+Alt+L does the same from the tray.
- 17:52 — Automatic link cleaning: when the clipboard changes and holds a tracking link, it is rewritten in place before it is recorded. Idempotent by construction — our own write raises another update, which finds nothing to remove and nothing new to record, so no loop guard is needed.
- 17:52 — Settings gain url_cleaner.auto_clean, default on (upstream ships it off; this product's point is that a copied link arrives clean). --set autoClean on|off, and --settings shows it.
- 17:52 — Tray menu gains 'Clean clipboard link', so the action is reachable without a chord.
- 18:02 — URL rules layer ported from URLCleaning.swift: per-name rules added globally or per host, built-in names switchable off (including the whole utm_* prefix), stored in upstream's token format, listed with states.
- 18:02 — zed --rules, --rules-add, --rules-disable, --rules-enable, --rules-reset; --clean URL --strip a,b for a one-off removal without saving.
- 18:02 — Tray menu gains Show clipboard history (message box with the newest entries) until a real panel exists.
- 18:18 — Native panel (Win32 controls, no UI framework): sections Clipboard, Links and Layout; list, text field, two buttons and a status line; opens from the tray menu or zed --ui [0|1|2].
- 18:18 — Panel actions: copy an entry back to the clipboard, clear history, add or toggle a URL rule, cycle gaps/margin, toggle side-cycle and auto-clean, reset layout defaults. Every change is saved immediately.
- 18:29 — Clipboard panel: search box filters entries as you type, plus Pin/Unpin, Delete one entry and Clear (pinned entries survive).
- 18:29 — zed-clipboard: set_pinned, remove and matching (newest-first index search) with tests.
- 18:31 — zed-urlcleaner: LinkParts splits a link into host, raw parameters and fragment, and rebuilds it without any chosen parameter.
- 18:31 — New panel section 'This link': shows the link on the clipboard with every parameter, marks the ones the current rules would strip, and offers Strip (rewrite the clipboard without the selected one) and Always strip (add a host|name rule).
- 18:47 — Clipboard images: copied pictures are stored as raw CF_DIB bytes (plus PNG when the source offers one) under clipboard-images/, deduped by content hash, listed as [image WxH - MB], and Copy puts the picture back on the clipboard.
- 18:47 — zed-win: CF_DIB and PNG reading with size from the bitmap header, and writing both formats back; tested with a 2x2 DIB round trip.
- 18:47 — Image payload files are deleted with their entry (remove, clear, eviction).
- 18:52 — zed-scroll: pure wheel decisions — vertical/horizontal inversion, linear (one notch per event), per-app exclusions, and a tag so our own synthetic events are skipped. Six tests.
- 18:52 — zed-win hook: WH_MOUSE_LL on its own thread with its own pump, rewrites mouseData in place, resolves the foreground executable with a pid cache, and unhooks on drop. Debug logging behind ZED_SCROLL_DEBUG.
- 18:52 — Settings gain scroll {enabled, invert_vertical, invert_horizontal, linear, excluded}; --set scroll/scrollV/scrollH/scrollLinear/scrollExclude; panel Layout rows for the same; a 2s tray timer reloads settings so panel changes apply to the running hook.
- 19:26 — Smooth scrolling: one notch is swallowed and re-emitted as up to 30 tagged frames over ~130 ms, paced by deadlines rather than tick counts so a slow tick cannot lose frames.
- 19:26 — Horizontal scrolling while a chosen key is held (ctrl/alt/shift/win): a hook cannot change a message type, so the vertical event is swallowed and re-emitted as MOUSEEVENTF_HWHEEL.
- 19:26 — zed-scroll: Emit action, modifiers, frame_count/frame_deltas with tests that assert the frames sum to the original delta.
- 19:26 — Emitter safety: every frame tagged 0x5A454453, queue capped at 48, the original is swallowed only after the frames are queued and the timer is running, a failed frame is retried, and two consecutive failures stop emission until the settings change.
- 19:26 — Settings: scroll.smooth, frames_per_notch (1-30), horizontal_modifier; --set scrollSmooth/scrollFrames/scrollMod; panel rows for smooth and the modifier.
- 19:38 — Panel Layout now shows every scroll setting: hook, invert v/h, linear, smooth, frames, horizontal modifier and the exclusion list, with an Exclude button that uses the text field.
- 19:55 — zed --scroll-probe [SECS]: installs the hook and logs every wheel event with app, axis, delta and decision, so 'does my input reach the hook' is answerable without guessing.
- 19:57 — Panel Layout is now self-sufficient: a 'zed running' row, a Start zed button that launches the tray without a console window, and scroll-row changes that say 'saved - press Start zed to apply' when nothing is running.
- 19:57 — zed-win::tray_running() probes the named mutex without taking it, so the panel can report whether a tray is running without blocking one from starting.
- 20:04 — Probe now counts events: 'probe finished: 0 wheel event(s) seen' plus the reason and the Windows Settings path, so an empty result explains itself.
- 20:04 — Panel Layout gains a touchpad row; Change on it opens ms-settings:devices-touchpad through zed_win::open_settings.
- 20:15 — Panel touchpad row now shows the direction Windows has stored (standard/reversed), read from HKCU PrecisionTouchpad ScrollDirection, instead of only offering a link.
- 20:15 — zed_win::touchpad_scroll_direction() reads the Windows value; nothing writes it.
- 20:29 — Panel touchpad row now flips the Windows setting instead of only linking to it: reads HKCU PrecisionTouchpad ScrollDirection, writes the opposite, and reports 'reversed (was standard)'.
- 20:29 — zed_win::set_touchpad_scroll_direction writes the same DWORD the Settings app writes; the row reads the value first so it always flips from the real state.
- 20:36 — Layout rows are pinned by a test that asserts each index still holds its label, so a reordered row fails instead of doing the wrong thing.
- 21:07 — Touchpad direction now uses Windows 11 24H2 `SPI_GET/SETTOUCHPADPARAMETERS` with live presence detection and read-back verification; pre-24H2 keeps the per-user fallback and treats a missing value as the standard default.
- 21:07 — Availability schema 2 installs only the eight implemented Windows modules and migrates schema 1 without changing which services used to run. `--features`, `--feature-install` and `--feature-remove` expose install state.
- 21:07 — Tray entries, clipboard listening/history, URL cleaner hotkey, layout service/hotkeys, keep-awake and all four scroll capabilities now start and stop from feature availability; settings survive uninstall.

## Changed

- 16:41 — analysis/README.md: index entry for doc 16; root README lists the new artifacts.
- 16:58 — window layout / switcher / clipboard etc. are not started; only the spine and keep-awake exist.
- 17:06 — Corrected the dossier: upstream has 41 layout actions (shortcut ids 30-70), not 46; tools/windows_scope.py and analysis/16 said 46.
- 17:13 — SAFETY.md records the approved tier-4 operation (window placement + hotkeys) with scope, revert and conditions; README and analysis/16 updated.
- 17:16 — Fixed: the blocking tray loop dispatched thread-level WM_HOTKEY into the void (no window to dispatch to), so registered hotkeys never fired; it now maps them with the same event_for used by the smoke path.
- 17:16 — Fixed: Tray::run returned collected events only after quit, so the keep-awake toggle and placements applied at exit. Replaced with run_with(on_event), which delivers each event immediately.
- 17:32 — Single-instance guard: a named per-user mutex; a second tray launch explains that the first holds the hotkeys and exits 3 instead of silently failing to register 14 chords.
- 17:32 — A hotkey with no eligible foreground window now prints why instead of doing nothing silently.
- 17:38 — Fixed: the repeat action was global, so a Left pressed on window A made the next Left on window B cross displays (or maximize) instead of halving B. Repeat state is now per window id.
- 17:38 — Window-layout options come from settings: windowGap, screenGap (0-128, clamped with a warning), marginPercent, sideCycle. The tray and the smoke both build Options from the saved file.
- 17:53 — Startup text now names all three menu items and counts the clipboard chord with the layout ones (14 of 15; Ctrl+Alt+M is owned elsewhere).
- 18:02 — Clipboard retries OpenClipboard for about a second because PowerToys Clipboard Manager holds it on every copy; a failed write now frees its global block instead of leaking it.
- 18:18 — The tray spawns the panel with CREATE_NO_WINDOW and focuses an already-open one instead of stacking windows.
- 18:18 — Fixed while testing the panel: WM_COMMAND is sent synchronously by controls, so handling it in the message loop never fired; the window proc now queues commands and the loop drains them.
- 18:29 — Panel supports up to four buttons per section and notifies the model when the text field changes; the list refreshes without clearing what was typed.
- 18:31 — Panel calls section_changed on open and on every switch, so 'This link' always reflects the current clipboard.
- 18:47 — Fixed: sanitize dropped image entries because their text is empty, and the dedupe pass collapsed all pictures into one; images are kept and keyed by hash.
- 18:52 — Narrowed the skip rule: only events tagged with our own dwExtraInfo are ignored, so wheel input synthesised by other tools still inverts. Found live when mouse_event input passed untouched.
- 19:26 — Fixed live: dwExtraInfo reaches a low-level hook truncated to 32 bits, so a 64-bit tag never matched and frames were re-inverted; a 32-bit tag fixes it.
- 19:26 — Fixed live: WM_TIMER coalesces ticks and frames were lost; pumping now emits every frame whose deadline passed. Also: frames sent from inside the hook callback were coalesced, so all emission happens on the timer.
- 19:38 — Fixed: the panel's Change handler still mapped the old five rows, so the scroll rows toggled auto clean. Each row now has its own action.
- 19:38 — Fixed: panel button clicks were only handled when another message happened to arrive, because commands are queued during GetMessage; the window proc now posts a wake-up so the loop drains them immediately.
- 19:38 — Fixed: linear scrolling turned precision-touchpad deltas (1-60) into a full 120 notch; it now only normalises real notches, so touchpads pass through untouched.
- 19:55 — Fixed: tools/env.ps1 forced ZED_DATA_DIR at the repo sandbox, so normal runs read test fixtures (where the hook was left disabled) instead of %LOCALAPPDATA%\zed. Real state is now the default; -Sandbox is opt-in.
- 20:36 — Fixed: the Change handler was mapped one row behind the list, so selecting touchpad opened Settings and only the 'zed running' row flipped the setting. Rows are now addressed by named constants.
- 21:07 — Fixed: transformed wheel input no longer relies on mutating `MSLLHOOKSTRUCT` in place. The original is suppressed only after a tagged replacement is queued; failure passes the original through.
- 21:07 — Fixed: horizontal conversion now requires the configured modifier by itself, so Ctrl+Shift+wheel and other application shortcuts remain untouched.

## Decided

- 16:41 — Shipped code is Rust-only. Non-Rust is limited to build/packaging metadata (MSIX or WiX XML, .rc manifest, CI YAML) and dev tooling (Python, never shipped). No C#, JS, C or C++ planned; C/C++ only if a kernel driver, audio APO or Explorer extension is ever scoped.
- 16:41 — Windows target starts at M0-W: workspace + core + settings + tray + keepAwake, no GUI framework until a panel exists.
- 16:58 — GNU host instead of MSVC: building against MSVC needs a machine-scope Visual Studio install, which the safety rules forbid without approval.
- 16:58 — windows crate pinned to 0.58: 0.62 links through raw-dylib, which needs mingw-w64 binutils (dlltool + assembler) that a binutils-less GNU host does not have; 0.58 ships prebuilt GNU import libraries. Revisit if binutils is added.
- 16:58 — No GUI framework in M0: the tray is a hidden window + Shell_NotifyIconW, so no event-loop stack is chosen before a panel exists.
- 16:58 — State roots: ZED_DATA_DIR for dev/test (xtask forces .sandbox), %LOCALAPPDATA%\zed for an installed build. No registry, no system directories.
- 16:58 — Safety policy is enforced by cargo xtask audit; tier-4 operations (global hooks, foreign windows, default audio endpoint, HKCU settings, winget, deletions, DDC) need written approval with scope, revert path and risk.
- 17:06 — The port keeps upstream bottom-left coordinates so oracle values copy verbatim; the Win32 adapter flips once with top_down_y = work_height - (y + h). Every placement is data (x/y axis spec, w/h span), never per-action arithmetic.
- 17:13 — Placement targets are the foreground window only, never our own process, never hidden or non-resizable windows; every write is SWP_NOACTIVATE|SWP_NOZORDER so a placement cannot raise or reorder someone else's window.
- 17:13 — The frame journal restores the pre-placement frame; a repeated side key crosses displays (or cycles sizes when enabled), matching upstream's repeat rules.
- 18:18 — egui/eframe was rejected: winit pulls parking_lot_core with raw-dylib, which needs mingw binutils this toolchain does not have.
- 20:04 — Determined from the user's own probe run: precision touchpad scrolling produced zero wheel events, so WH_MOUSE_LL cannot see or invert it. The wheel hook covers physical wheels only; touchpad direction stays a Windows setting.
- 21:07 — Own Win32 controls remain the diagnostic UI while feature contracts settle; the polished feature hub/settings redesign comes after hardware validation and lifecycle stabilization.

## Verified

- 16:41 — windows_scope.py parses FeatureCatalog.swift -> 79 unique features; group counts 7/15/7/5/4/20/13/8 match the catalog's group switch; verdicts native 31 / adapt 36 / drop 12; tiers now 13 / week1 32 / later 22.
- 16:41 — changelog.py tested in a temp dir: same-day append, new-day file, section creation and ordering all behave.
- 16:58 — Toolchain: per-user rustup 1.29.3, rustc/cargo 1.99.1, host stable-x86_64-pc-windows-gnu, installed with --no-modify-path (no admin, no PATH change). Hello world builds and links with the bundled linker.
- 16:58 — cargo test --workspace: 28 tests pass (14 core, 11 settings, 3 win), 0 failures.
- 16:58 — cargo xtask selftest: 79 features in 8 groups, data root .sandbox, 1 monitor 1536x864 work area, execution-state round trip ok.
- 16:58 — zed --keep-awake 2: acquire + release ok; zed --tray-smoke 1200: tray created, 0 events, removed.
- 16:58 — cargo xtask all: fmt --check, clippy -D warnings, tests, selftest, audit -> exit 0; audit scanned 27 files, 0 forbidden references.
- 17:06 — cargo test -p zed-layout: 30 passed. Mutation check: moving TopQuarter to a wrong axis makes tiles_match_the_upstream_oracle fail, so the oracle is load-bearing.
- 17:06 — cargo xtask all after adding the crate: fmt, clippy -D warnings, 58 workspace tests, selftest, audit -> exit 0 (audit 34 files, 0 forbidden).
- 17:13 — cargo test --workspace: 70 tests pass (14 core, 30 layout, 11 settings, 15 win); the win tests round-trip real SetWindowPos calls on a window this process created and reject a duplicate hotkey chord.
- 17:13 — zed --layout-smoke 60: all 37 placements exact on a visible 1920x1080 window (halves, thirds, quarters, sixths, corners, maximize, margin, center) and restore returned (120,150 800x500).
- 17:13 — zed tray run for 3s: 13 of 14 hotkeys registered; Ctrl+Alt+M is already owned by another app and was reported, not forced.
- 17:13 — cargo xtask all: fmt, clippy -D warnings, 70 tests, selftest, audit -> exit 0 (39 files scanned, 0 forbidden).
- 17:13 — DPI awareness: without SetProcessDpiAwarenessContext(PMv2) the work area read 1536x864 on this 1920x1080 panel (125% scaling); placements would have been 25% off. selftest now reports 1920x1080.
- 17:16 — zed --hotkey-pump 1 -> 'pump saw: [Hotkey(1)]', exit 0. cargo test --workspace: 71 tests (win now 16, including the eligibility guard).
- 17:16 — cargo xtask all: exit 0 after the fix.
- 17:32 — Second instance while one runs: prints 'another zed instance is already running...' and exits; in-process test asserts the second caller sees the name taken. cargo xtask all exit 0, 72 tests.
- 17:38 — Gapped smoke with windowGap 24 + screenGap 12: leftHalf (12,12 936x1056), rightHalf (972,12 936x1056), topHalf (12,552 1896x516); gaps reset to 0 afterwards.
- 17:38 — cargo test --workspace: 75 tests (core 14, layout 30, settings 12, win 19); cargo xtask all exit 0.
- 17:38 — Hotkeys confirmed working by the user on 2026-11-04 (Ctrl+Alt+arrows placed a real window).
- 17:46 — zed --clipboard-smoke 700: listener event true, captured true, newest entry the marker; --clipboard listed it, --clipboard-clear removed it.
- 17:46 — cargo xtask all: 85 tests, audit 42 files, exit 0.
- 17:47 — zed --clean on a YouTube link: si and utm_source removed, t=43 kept. --clean-clipboard on an X link: s and t removed, keep=1 kept.
- 17:47 — cargo xtask all: 93 tests, audit 44 files, exit 0.
- 17:52 — zed --clipboard-smoke 500: marker captured; then a YouTube link with si+utm_source was rewritten to https://www.youtube.com/watch?v=abc on the clipboard itself and recorded cleaned.
- 17:52 — cargo xtask all: 94 tests, audit 44 files, exit 0.
- 18:02 — Tests are resilient to a clipboard manager holding the clipboard; three consecutive runs of the clipboard tests pass.
- 18:02 — zed --clean on the reported Google link: unchanged with built-ins (utm is not utm_), removes utm after --rules-add utm, removes everything with --strip d,zx. --rules-disable '|utm_*' leaves utm_source alone; youtube.com|v removes v.
- 18:02 — cargo xtask all: 99 tests, audit 44 files, exit 0.
- 18:18 — Panel verified by screenshot for all three sections; a simulated Add click (WM_SETTEXT + WM_COMMAND) added a rule and updated the status line.
- 18:18 — cargo xtask all: 103 tests, audit 45 files, exit 0.
- 18:29 — Verified by simulated input: typing 'youtube' filtered 17 entries to 4, Pin marked the row and reported 'pinned', Delete removed the row and reported 'deleted'.
- 18:29 — cargo xtask all: 104 tests, exit 0.
- 18:31 — Verified with a YouTube link: rows showed + v / - si / + t / - utm_source; Strip removed si from the clipboard itself (re-read: v, t, utm_source); Always strip reported 'will strip si on www.youtube.com'.
- 18:31 — cargo xtask all: 107 tests, exit 0.
- 18:47 — Real copy of a 64x48 bitmap from PowerShell was captured by the tray (18 entries, file on disk); the panel listed [image 64x48 - 0.0 MB] and Copy restored it (Clipboard.ContainsImage true, 64x48). --clipboard-smoke reports image captured: true.
- 18:47 — cargo xtask all: 111 tests, exit 0.
- 18:52 — Live: ZED_SCROLL_DEBUG log shows 'app="Arc.exe" delta=-120 -> Replace { delta: 120 }' and the reverse for +120; after --set scrollExclude arc.exe the same event logs Pass; the tray printed 'scroll settings updated' from the tick reload. Hook install/reinstall covered by a test.
- 18:52 — cargo xtask all: 118 tests, audit 48 files, exit 0.
- 19:26 — Live checks: smooth 8/8 frames delivered, all tagged and skipped, summing to the original 120; Ctrl held + vertical wheel produced Emit{horizontal:true}; an excluded executable passed untouched.
- 19:26 — cargo xtask all: 122 tests, audit 48 files, exit 0.
- 19:38 — Panel toggle verified end to end: turning the scroll hook off stopped the running hook within the 2s tick ('scroll hook: removed'), turning it on installed it.
- 19:38 — cargo xtask all: 123 tests, exit 0.
- 19:55 — Probe verified against both sandbox and real state: synthetic notch logs 'delta=120 -> Pass' with defaults, and 'Emit { frames: 8 }' when smoothing is on.
- 19:55 — cargo xtask all: 123 tests, exit 0.
- 19:57 — Verified from the panel alone: Start zed spawned the tray (1 -> 2 processes), the row flipped to 'yes', toggling scroll hook saved and the tray installed the hook on its next tick.
- 19:57 — cargo xtask all: 123 tests, exit 0.
- 20:04 — Probe verified both ways: no input -> 0 events with the touchpad explanation; one synthetic notch -> 1 event, delta -120, decision logged.
- 20:15 — Verified: the row reads 'Windows: standard' on this machine, matching the unchecked Windows setting.
- 20:29 — Verified: registry 0x0 -> 0x1 through the panel, label flipped to 'Windows: reversed', status reported the previous value; second press restored 0x0.
- 20:36 — Verified from the live panel: row 14 (touchpad) flips 0x0 -> 0x1 with status 'reversed (was standard)', row 13 (zed running) now reports instead of flipping, and a second press restored 0x0.
- 21:07 — Targeted settings, scroll, Windows and app suites pass (59 tests); clippy with `-D warnings` passes. Isolated CLI smoke listed all eight modules and removed/reinstalled `smoothScroll` successfully.
- 21:09 — `cargo xtask all` passes in an isolated target: fmt, clippy `-D warnings`, 129 workspace tests, selftest and safety audit (48 files, 0 forbidden references).
- 21:16 — The version-gated API probe reports Windows build 26200 and an active Precision Touchpad with standard direction; this supersedes the earlier PnP-based “no device” inference.
- 21:17 — Final `cargo xtask all`: fmt, strict clippy, 130 tests, selftest and audit all pass after adding the Windows-build gate and live touchpad probe.

- 22:45 — Replaced the generic Win32 panel with an original-inspired desktop utility surface: dark floating shell, icon tool strip, two-line feature cards, owner-drawn actions, keyboard focus states, and a remembered on-screen position.
- 22:45 — Removed the ambiguous Links/This link split. Clean URL now owns automatic cleaning, manual clipboard cleaning, current-link parameters, and per-site rules; Window Layout and Scrolling have separate pages.
- 22:45 — Native review captures cover Clipboard, Clean URL, Layout, and Scrolling at the shipped Windows panel size; the full workspace suite, strict clippy, self-test, and safety audit pass.

## Open

- 16:41 — Product identity (name, icon, bundle id, update feed) — needed before any distribution.
- 16:41 — Panel UI stack on Windows: own Win32 dialogs vs egui vs slint.
- 16:41 — Installer format: MSIX vs WiX MSI vs portable zip.
- 16:41 — Is >100% audio boost (DSP/virtual device) ever in scope? WASAPI alone cannot do it.
- 16:58 — Keep the tray smoke test out of cargo xtask all? It shows an icon for ~1.5s (tier 3: visible UI) and is currently opt-in.
- 16:58 — Icon, bundle identity and update feed are still unset; the crate and binary name is zed.
- 17:46 — Clipboard capture is text-only for now; images, search, pins in the UI and paste-back are not built yet.
- 17:47 — URL cleaning is manual for now (hotkey or CLI); automatic cleaning on copy is a separate opt-in decision.
- 18:52 — Smooth scrolling and vertical-to-horizontal conversion are not built: both need synthetic input with the ZED_TAG, which is the next step if wanted.
- 21:07 — Touchpad API behavior still needs a two-direction check on real Precision Touchpad hardware; this machine reports no touchpad device.
- 21:16 — Correction: the supported API does report a Precision Touchpad on this machine. Automated read-back is covered; the remaining check is physical scrolling after the user flips each direction.
