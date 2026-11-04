# 00 — Executive summary

## What the upstream is

Vorssaint is **one macOS menu bar agent that replaces a dozen paid utilities**.
It ships as an `LSUIElement` app (no Dock icon) that opens a SwiftUI popover from
a status item. The popover contains: keep-awake, brightness, a per-app volume
mixer, CPU/GPU/memory/network/disk/power monitoring, a window switcher, Dock
previews, window snapping, clipboard history, a file shelf, screenshot and screen
recording editors, a Dynamic Island around the notch, a command bar, AI-agent
usage tracking, and app management (uninstaller, Homebrew, updates, cleaner).

Its distinguishing product idea is **install/uninstall at the feature level**: a
"Features hub" can remove a feature from the entire app. Uninstalled features
load no code and start no timers or event taps; their settings are kept for a
later reinstall.

## Scale (verified)

| Area | Files | Lines |
|---|---:|---:|
| App lifecycle (`App/`) | 9 | 6,448 |
| Core logic (`Core/`, excluding strings) | 22 | 8,306 |
| Localized string tables + 13 translations | 92 | 59,449 |
| Services (`Services/`) | 374 | 158,831 |
| UI (`UI/`) | 200 | 76,758 |
| Helpers (`FanControlHelper`, `NowPlayingAdapter`) | 4 | 1,759 |
| **App total** | **706** | **313,427** |
| Tests | 250 | 110,709 (≈14.2k assertions) |

So the *logic and UI* to reproduce is roughly **250k lines**; about 59k lines are
string tables that a Rust port should replace with a real i18n format, not port
verbatim.

## The architecture in one page

```
main.swift
  ├─ CLI modes: --selftest, --sensors, --uninstall, backup import/export, probes
  ├─ Defaults.register()                 900+ UserDefaults keys + migrations
  └─ NSApplication (accessory) → AppDelegate

AppDelegate
  ├─ StatusItemController                 NSStatusItem + optional metric items
  ├─ NSPopover → MenuPanelView            SwiftUI panel
  ├─ settings / onboarding / What's New   NSWindow + SwiftUI
  ├─ Permissions.shared                   TCC checks, prompts, polling
  ├─ FeaturePreset.prepareFirstRunAvailability()
  └─ FeatureRuntime.shared.syncAtLaunch()
        └─ for each installed AppFeature: run a closure binding

FeatureRuntime                            pure catalog + lazy bindings
  ├─ AppFeature (79 cases)                stable raw values persisted in defaults
  ├─ availability layer ABOVE enable keys
  └─ bindings: [AppFeature: () -> Void]   closure instantiates the service

Services                                  singletons, main-thread unless stated
  ├─ CGEvent taps                         27 files: scroll, mouse, keyboard, switcher…
  ├─ Accessibility (AXUIElement)          46 files: windows, menus, Dock, typing
  ├─ ScreenCaptureKit                     3 files: screenshots, recorder, previews
  ├─ CoreAudio process taps               mixer, system audio recorder, equalizer
  ├─ IOKit / SMC / HID                    sensors, fans, brightness, power, mouse accel
  ├─ Shell subprocesses                   bounded by timeout + output cap
  ├─ Apple Events / MediaRemote / SkyLight (private)  automation, now-playing, Spaces
  └─ XPC helper                           root fan control, signed code requirement

Persistence
  ├─ UserDefaults                         settings, availability, JSON blobs
  ├─ ~/Library/Application Support/<id>   private files, caches, images, archives
  └─ JSON backups                         portable settings export/import
```

Four cross-cutting mechanisms make the app feel coherent and are the real porting
work:

1. **Availability/runtime** — every entry point checks `AppFeature.isAvailable`;
   installing runs a binding, uninstalling tears the service down. A restart is
   only needed to unload a singleton that was already alive.
2. **Permissions** — Accessibility, Screen Recording, audio capture, mic,
   camera, calendar, Bluetooth, Full Disk Access, notifications, automation, App
   Management. Each has a check, a prompt path, a System Settings deep link and a
   "which features use this right now" computation.
3. **Input taps** — one `CGEvent.tapCreate` per feature, on a dedicated run loop,
   with careful suppression of synthetic events, session/lock handling, and
   re-arming after timeout. Ordering between taps matters (smooth scroll vs.
   direction vs. switcher).
4. **Settings + backup** — 909 key constants, registered defaults, per-key
   sanitizers, migrations, and an explicit allow/deny list for backup export.

## What is hard, in descending order

| Difficulty | Subsystem | Why |
|---|---|---|
| Extreme | **Dynamic Island / notch** | 22k lines service + 15k UI; custom NSPanel at screen-saver level, multi-display geometry, Mission Control hiding, Core Animation choreography, hover/gesture state machine |
| Extreme | **Screen recorder + screenshot editor** | ScreenCaptureKit + AVAssetWriter, system-audio process taps, pause timeline, cursor/typing tracks, zoom keyframes, GIF/MP4 export, annotation renderer, 11k + 20k lines |
| Very high | **Audio mixer** | CoreAudio process taps + aggregate devices + per-app gain/boost/routing, device topology, AirPlay, feedback loops, 8.7k lines |
| Very high | **Switcher / Dock preview / Spaces** | CGWindowList + AX + private SkyLight (`CGS*`, `SLS*`) for hidden Spaces, thumbnails, window activation, 9.8k + 2.6k lines |
| High | **Window layout** | AX frame math, edge snap, gestures, multi-display, restore history, 5.7k lines |
| High | **Menu bar renderer** | pixel-accurate status item titles/graphs/segments, multiple status items, placement recovery |
| High | **Settings UI** | 66 files, 23k lines of SwiftUI forms, search index, feature gating |
| Medium | **Monitor + SMC fan control** | IOKit/SMC ABI, sensor selection, sampling policy, privileged XPC helper |
| Medium | **Clipboard / shelf / snippets** | pasteboard types, rich data, sensitive-text policy, drag-and-drop, persistence |
| Medium | **Command bar** | AX menu extraction, fuzzy search, math/units/emoji, app indexing, 10.5k lines |
| Medium | **App management** | uninstaller leftover matching, Homebrew parsing/streaming, update feeds |
| Low–medium | **Small utilities** | URL cleaning, port manager, kill process, wallpaper, feedback, launch-at-login |

## Port verdict

**Technically feasible, but not as a single "translate the repo" effort.** The
macOS APIs are reachable from Rust through `objc2-*`, `core-graphics`,
`core-foundation`, `screencapturekit`, `cidre`/`coreaudio-rs`, `io-kit-sys`,
`accessibility`, `mach2`, and a small amount of raw FFI. Nothing essential is
Swift-only. The UI is the dominant cost, not the platform bindings.

The recommended shape:

- **Rust workspace** with a platform-neutral `core` (feature catalog, settings
  schema, pure rules, data models), a `macos` crate (FFI wrappers), and
  feature crates.
- **Native AppKit UI via `objc2-app-kit`** for the status item, popover, panels
  and overlays. Do not attempt to reproduce SwiftUI's declarative layout
  one-for-one; rebuild the screens with AppKit views/layout anchors and a small
  declarative helper layer.
- **Logic first, chrome later.** Each feature ships as: pure rules + tests →
  platform adapter → minimal UI. This mirrors the upstream's own split between
  `XSupport.swift` (pure) and `XService.swift` (platform), which is why their
  test suite is so large.
- **Do not port the 59k lines of strings.** Introduce Fluent (or `rust-i18n`) and
  migrate one locale at a time; keep the English source in version control.

## Recommended first vertical slice

A thin but complete spine beats 79 half-features:

1. Accessory app + status item + popover window with one section.
2. Feature catalog + availability + enable keys + settings persistence.
3. Permissions center (Accessibility + Screen Recording first).
4. One input-tap feature: **Keep Awake** (no tap, IOKit assertions) and one
   tap feature: **Scroll direction inverter** (small, observable, testable).
5. **Clipboard history** (pasteboard polling + storage + panel UI).
6. **Window layout** (AX, shortcuts, edge snap) — the first "big" native feature.
7. **Monitor** (CPU/memory/network/disk) — first sampling subsystem.
8. **Switcher** (windows + previews) — first ScreenCaptureKit + SkyLight work.
9. **Audio mixer** — first CoreAudio process-tap work.
10. **Capture suite** — screenshot, then recorder.
11. **Dynamic Island** — last, because it depends on almost everything else.

This order front-loads the cross-cutting infrastructure and postpones the two
largest, most hardware/OS-sensitive subsystems.

## Three decisions needed before scaffolding

1. **UI stack.** Native AppKit via `objc2` (faithful, verbose), or a hybrid with
   a webview for Settings (faster, less native). The recommendation is native
   AppKit for the shell/panels and, if desired, a webview only for the Settings
   forms.
2. **Codename and bundle identity.** The GPL does not grant the Vorssaint name,
   icon, bundle id or update feed. Pick a new identity now.
3. **Compatibility target.** macOS 14+ / Apple Silicon matches upstream, but some
   APIs (audio process taps) need 14.4; the mixer already guards this. Decide
   whether to keep 14.0 or raise the floor.
