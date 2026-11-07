# 16 — Windows target: what can start today

Scope: this dossier was written for a macOS→Rust port. This document answers the
other question — **what runs on Windows**, what is worth porting, and what can be
built before any Mac or macOS bindings exist.

Confidence: environment and inventory facts are **verified** on this machine and
from `upstream/`. Windows API and crate claims are **inferred** from public
platform/API knowledge. The environment and the M0-W scaffold were executed on
this machine on 2026-11-04; every other Windows claim still needs a probe.

Generated companion listing: [`generated/windows-scope.md`](generated/windows-scope.md)
(produced by `python tools/windows_scope.py`, 79/79 features classified).

## Current implementation checkpoint (2026-11-04)

The original M0-W target below is complete and the Windows prototype has moved
past it. Eight catalog features now have concrete runtimes:

| Runtime | Current Windows contract |
|---|---|
| `keepAwake` | `SetThreadExecutionState`, released on disable/uninstall/drop |
| `windowLayout` | 14 global chords, 41 pure actions, per-window restore journal |
| `clipboardHistory` | clipboard listener, bounded persisted text/image history |
| `urlCleaner` | automatic and explicit cleaning, host/global rules, own hotkey |
| `scrollInverter` | one `WH_MOUSE_LL` host; transformed input is suppressed and re-injected with a private tag |
| `scrollHorizontal` | converts only when the configured modifier is the sole held modifier |
| `smoothScroll` | bounded, timer-paced frames whose deltas sum to the original event |
| `linearScroll` | normalizes mouse-wheel notches but leaves sub-notch touchpad deltas alone |

Availability schema 2 is the runtime owner: uninstalling a feature hides its
tray action, unregisters its hotkey/listener/hook and preserves its settings;
reinstalling restores those settings. `zeta --features`, `--feature-install ID`
and `--feature-remove ID` expose the contract until the visual feature hub is
built.

Precision Touchpad direction is deliberately outside the low-level mouse hook.
Windows 11 24H2 uses `SPI_GETTOUCHPADPARAMETERS` / `SPI_SETTOUCHPADPARAMETERS`
with read-back verification; older builds use the per-user setting and treat a
missing value as Windows' standard-direction default. The dynamic API reports a
Precision Touchpad on this machine; the remaining acceptance item is the user's
physical two-direction scroll check after each flip.

---

## 1. Environment audit (verified, this machine)

| Item | State |
|---|---|
| OS | Windows 10.0.26200, x64 |
| `cargo` / `rustc` / `rustup` | installed per-user (1.99.1, GNU host) — see below |
| MSVC (`cl.exe`) / VS Build Tools | **missing** |
| `clang` / `cmake` | missing |
| `git`, `python` 3.12, `node`, `winget` | present |
| Rust code in this repo | workspace scaffolded and building (§3) |
| crates.io reachable from this shell | website API blocked (403); the registry index and `static.crates.io` work, which is all cargo needs |

Installed the same day, **without admin**: rustup 1.29.3 per-user
(`--no-modify-path`), rustc/cargo 1.99.1, host `stable-x86_64-pc-windows-gnu`.
The GNU host ships its own linker, so no Visual Studio Build Tools and no
machine-scope install were needed. `windows` is pinned to **0.58**: 0.62 links
through `raw-dylib`, which needs `dlltool` plus an assembler from mingw-w64
binutils, absent from a binutils-less GNU host; 0.58 ships prebuilt GNU import
libraries. Revisit only if binutils or MSVC is approved as a dependency.

So "start right now" is gated on one install step, not on research:

```powershell
winget install --id Rustlang.Rustup -e
winget install --id Microsoft.VisualStudio.2022.BuildTools -e --override "--wait --passive --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"
rustup default stable-x86_64-pc-windows-msvc
rustup component add clippy rustfmt
```

Accept: `cargo new probe && cd probe && cargo run` prints `Hello, world!`.

---

## 2. Verdict on the whole catalog

31 of 79 features have a like-for-like Win32/WinRT path, 36 need a different
mechanism, 12 have no Windows meaning at all.

| Verdict | Count | Meaning |
|---|---:|---|
| `native` | 31 | Public API gives the same behaviour (keep awake, window layout, clipboard, monitor, ports, wallpaper…) |
| `adapt` | 36 | Ships, but with a different mechanism or reduced scope (switcher as an explicit hotkey, mixer without >100% boost, OCR via WinRT) |
| `drop` | 12 | macOS-only surface: Dock preview/click, Spaces order, DMG installer, XDR brightness, Music blocker, fan control, mascot… |

Effort tiering of what is left: 13 features are buildable **now** (no hook, no
capture, no elevation), 32 are **week-1** (one hook/audio/window subsystem), 22
are **later** (capture, media, search, editors).

The important structural fact: **the two biggest macOS risk areas shrink on
Windows.** No TCC, no AX deadlocks, no ScreenCaptureKit/AVFoundation, no SkyLight,
no SMC, no privileged XPC helper, and WASAPI loopback replaces process taps
entirely. Conversely, the parts that are pure product (settings, catalog,
availability, geometry, parsers, text rules) move over unchanged.

---

## 3. Minimal vertical slice (M0-W) — one day

Goal: a signed-nothing, dependency-free tray app that proves the spine and one
real feature. No GUI framework yet.

```
Cargo.toml                 [workspace]
crates/core/               Feature enum (79 ids, groups, availability, permission
                           enum) + pure rules; compiles on any OS
crates/settings/           typed Settings, serde defaults, %APPDATA% store,
                           sanitizers, backup allowlist
crates/win/                thin Win32: message window, Shell_NotifyIconW, menu,
                           SetThreadExecutionState, --selftest probes
crates/tools/              one module per feature; starts with keep_awake
apps/vorssaint-win/        message loop, tray, CLI modes
```

Rules that keep the slice honest:

- **No `tao`/`winit`/`egui` in M0.** The tray is a message-only window plus
  `Shell_NotifyIconW`; that avoids choosing an event-loop framework before a single
  panel exists. Panels come later (`egui`/`slint`) behind a `ui` crate.
- **`core` and `settings` must `cargo test` on any host.** That is the part that
  can be written and verified today, with no Windows-only code at all.
- **Every feature module has `start/stop` and a `--selftest` line.** Same contract
  as the upstream feature runtime.

Acceptance (all observable, none requires a Mac):

1. `cargo test -p core -p settings` green.
2. `cargo run -p vorssaint-win -- --selftest` prints OS build, elevation, settings
   path, and `features=79`.
3. Tray icon appears; menu has **Keep awake**, **Open settings file**, **Quit**.
4. Toggling keep awake makes `powercfg /requests` list the process; quitting
   clears it. That is the crash-free release proof.

### First three tools

| Order | Feature | Why first | Surface |
|---|---|---|---|
| 1 | `keepAwake` | 150 lines, no permission, instantly demoable, and the release-on-drop is a real acceptance test | `SetThreadExecutionState` |
| 2 | `urlCleaner` | Pure functions; the whole feature is a rule table + a clipboard listener | `AddClipboardFormatListener` |
| 3 | `windowLayout` (layout actions only) | The best port target in the repo: 41 actions of pure frame math, and Windows has no equivalent beyond built-in Snap | `RegisterHotKey`, `SetWindowPos`, `GetMonitorInfoW`, `GetDpiForWindow` |

Wired on 2026-11-04: `SetWindowPos` placements with a frame journal and restore,
14 `Ctrl+Alt` hotkeys, monitor work areas and the bottom-left flip, all driven by
the pure `crates/layout` geometry. The visible smoke places a window this process
created through all 37 placements and asserts each frame exactly.

### Buildable "now" (13 features, no hooks/capture/elevation)

`keepAwake`, `urlCleaner`, `quitApps`, `scratchpad`, `wallpaper`, `killProcess`,
`portManager`, `notchTimer`, `monitorCPU`, `monitorMemory`, `monitorNetwork`,
`monitorDisk`, `monitorPower`.

Cross-platform work that does not even need Windows: the 79-feature catalog and
availability rules, the settings schema (909 upstream keys), `WindowLayoutSupport`
frame math, snippet expansion, window-edge/gesture decision logic, and the agent
usage parsers (`~/.claude`, `~/.codex` etc. exist on Windows too).

---

## 4. One hook thread, many features

32 features are week-1 because they need exactly one of three things:

| Subsystem | Features | Win32 |
|---|---|---|
| Low-level input hook | scroll inverter/horizontal/zoom/smooth/linear, mouse nav, button shortcuts, debounce ×2, snippets, focus-follows-mouse, cleaning mode | `SetWindowsHookExW(WH_MOUSE_LL / WH_KEYBOARD_LL)` on a dedicated thread with its own message pump |
| Window enumeration/events | switcher (list), autoQuit, maximizer, layout | `EnumWindows`, `SetWinEventHook`, `WM_CLOSE` |
| WASAPI | mixer (0–100%), mic mute, output switcher | `IMMDeviceEnumerator`, `IAudioSessionManager2`, `ISimpleAudioVolume`, `IAudioEndpointVolume` |

Order matters: build the hook thread once, with synthetic-event tagging and
per-app exclusions, then add rules to it — never one hook per feature. That is the
same lesson the upstream encodes in its tap ordering.

Implemented: the four scroll features share that one hook thread. A changed
event is never produced by mutating `MSLLHOOKSTRUCT` in place; the original is
suppressed only after its tagged replacement is queued successfully, otherwise
it passes through. Exact-modifier, per-app exclusion, linear/sub-notch, frame-sum
and self-tagging behavior is covered by pure tests.

---

## 5. What does not survive

| Dropped | Reason |
|---|---|
| Dock preview / Dock click | Taskbar is Explorer's; no supported interception |
| Spaces order | Virtual-desktop MRU state is private shell data |
| Disk image installer | No DMG; ISO mount is Explorer's |
| Extra brightness | XDR headroom is Apple display hardware |
| Bluetooth off on sleep | Radio owned by the driver stack |
| Music launch blocker, quit protection (⌘Q/⌘W), Finder cut/rename | The macOS shortcuts they patch do not exist |
| Fan control | Needs per-vendor EC access and a signed kernel driver |
| Island mascot | No island host; cosmetic |

Reduced, not dropped: mixer (no >100% boost without a DSP/virtual device),
switcher (explicit hotkey, no Alt+Tab takeover), brightness (internal via WMI,
external via DDC/CI through `dxva2`), app updates (winget + own feed, no App
Store lookups).

---

## 6. Risks and decisions this forces

| Risk | Evidence | Mitigation |
|---|---|---|
| Alt+Tab is Explorer's | `switcher` is the flagship Windows/Dock feature | Ship an explicit hotkey binding; never claim a takeover |
| Default audio endpoint has no public API | Every Windows tool uses private `IPolicyConfig` | Capability-probe, degrade to opening the sound settings page |
| >100% volume boost | WASAPI session volume is 0–1.0 | Ship 0–100% first; DSP boost is its own project |
| Foreground steals refused | `SetForegroundWindow` rules | Dwell timer + documented refusal path; do not fight it |
| DPI virtualization | Without an awareness context the work area reported 1536x864 on a 1920x1080 panel (125% scaling), so every placement would be off by a quarter | `SetProcessDpiAwarenessContext(PER_MONITOR_AWARE_V2)` before any window; the monitor work area then matches physical pixels |
| Per-monitor DPI | Layout math is DPI-dependent | `GetDpiForWindow` + pure work-area math, tested as pure functions |
| Competitive overlap | PowerToys (FancyZones, Text Extractor, Color Picker, Mouse utilities), Win+V, winget already exist | Differentiate on the single tray host, feature-level install/uninstall, and one settings/backup surface — not on isolated widgets |
| Branding/licence | GPL-3.0-or-later; upstream name/icon/feed are trademarked | New name, icon, bundle identity and update feed before the first release (see 11, 14) |

Open decisions carried from `14-decisions.md`, now Windows-specific: product name;
installer (MSI/MSIX/portable zip); auto-start (HKCU `Run` key vs Task Scheduler);
and update feed. Own Win32 controls are the intentional diagnostic UI for now;
the polished product UI stack is deferred until the feature contracts settle.

### Language policy

Shipped code is **Rust only**; nothing in the product needs a second language.
The `windows` crate is generated from the Win32/WinRT metadata, so COM, WinRT,
WASAPI, OCR and screen capture are callable without a C#/C++ shim.

| Concern | Language | Note |
|---|---|---|
| App, services, panels, CLI modes | Rust | One language, one toolchain, one test runner (`cargo test`) |
| Win32 / WinRT bindings | Rust (`windows`, `windows-sys`) | `windows` for COM/WinRT, `windows-sys` for raw hot paths |
| Build orchestration | Rust (`xtask`) | Replaces shell scripts: build, bundle, sign, selftest |
| Installer | XML (MSIX manifest or WiX) + `signtool` | Declarative metadata, not authored logic |
| CI | YAML | Unavoidable |
| Resources | `.rc` manifest, SVG/PNG | Declarative |
| Dev tooling | Python (already in `tools/`) | Never shipped |
| Reference | Swift (read-only `upstream/`) | Never compiled |
| Optional webview settings | HTML/CSS/TS | Only if a webview replaces native dialogs; default is no |
| Driver, audio APO, Explorer extension | C/C++ | Deliberate non-goals; would be a separate project |

Release profile is where "fast and reliable" is actually earned: `lto = "fat"`,
`codegen-units = 1`, `strip = true`, and `panic = "abort"` so no unwind can cross
a `SetWindowsHookExW` callback. Any `extern "system"` entry point that must
recover instead of aborting wraps its body in `catch_unwind` and returns a safe
default.

---

## 7. Listings and tooling

Existing (4h ago, reproducible from `tools/`):

| Artifact | Contents |
|---|---|
| `tools/analyze.py`, `service_heads.py`, `service_summary.py`, `test_index.py` | upstream scans → `generated/*` |
| `generated/symbol-index.json`, `module-digest.md`, `service-summary.txt`, `test-index.*`, `api-usage.*`, `summary.json` | declaration and API indices |
| `12-inventory.md` | size/dependency/permission tables |

Added today:

| Artifact | Contents | Check |
|---|---|---|
| `tools/windows_scope.py` | parses `FeatureCatalog.swift`, joins the curated Windows verdict table, refuses to run when the catalog drifts | `python tools/windows_scope.py` |
| `generated/windows-scope.md` / `.json` | 79 features × verdict/tier/effort/Win32 API/crate/note, grouped like the hub | counts: native 31, adapt 36, drop 12; now 13, week1 32, later 22 |

Still cheap to generate (same pattern, one script each):

1. **`07-windows-api-map.md`** — Win32/WinRT ↔ crate table, mirroring `07-os-api-map.md`.
2. **Settings portability table** — parse the 909 `DefaultsKey` constants in
   `Core/Defaults.swift`, add a `windows_portable` column; drives backup/import.
3. **`17-windows-parity-checklist.md`** — the `15` checklist re-cut to the 67
   surviving features, with the "now/week1/later" tiers as the milestone spine.
4. **Crate probe** — a `cargo tree` / version report committed as a lockfile
   snapshot (no network needed after the first build).
5. **Golden fixtures** — export the upstream geometry/URL-clean/snippet test cases
   into `tests/fixtures/*.json` so `core` can be tested cross-platform 1:1.

---

## 8. Next action

Validate the touchpad direction toggle on Precision Touchpad hardware, then
build the feature hub on top of the now-authoritative availability lifecycle.
The current native panel remains a diagnostic surface; visual redesign follows
the service and settings contracts rather than preceding them. Product identity,
installer and update choices remain release blockers, not prototype blockers.
