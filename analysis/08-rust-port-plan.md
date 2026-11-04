# 08 — Rust port plan

## Principles

1. **Port behaviour, not syntax.** The SwiftUI tree is not the specification; the
   services, data models and tests are.
2. **Keep the pure/platform split.** Upstream's `*Support.swift` vs
   `*Service.swift` becomes `*-core` vs `*-macos`. Pure crates build and test on
   any OS.
3. **One vertical slice at a time.** Each slice must be installable, testable and
   observable. No 79-feature big bang.
4. **Lazy features.** Nothing is constructed unless installed and enabled. The
   registry owns lifecycle.
5. **Restore journals for every system mutation.** Fans, sleep, brightness,
   Bluetooth, Spaces, mouse acceleration, input source.
6. **Fail open.** A missing permission/private symbol disables its feature; it
   never blocks input or leaves hardware modified.
7. **Stable identity from day one.** Bundle id + signing identity determine TCC
   grants and helper trust. Choose them before the first `cargo run`.
8. **GPL and new branding.** Pick a new name/icon/bundle id/update feed now.

---

## Workspace

```
macbar/                          # working name — replace before distribution
├─ Cargo.toml                    # [workspace]
├─ rust-toolchain.toml
├─ xtask/                        # bundle, sign, notarize, run tests, selftest
├─ apps/
│  ├─ macbar/                    # main binary (macOS-only)
│  └─ macbar-helper/             # root fan-control helper (macOS-only)
├─ crates/
│  ├─ core/                      # feature catalog, IDs, pure rules
│  ├─ settings/                  # typed settings, defaults, migrations, backup
│  ├─ store/                     # private files, clipboard/shelf/scratchpad
│  ├─ platform/                  # objc2 wrappers: app, permissions, taps, runloop
│  ├─ ui/                        # AppKit view layer, status item, panels
│  ├─ input/                     # event taps, shortcuts, per-app exceptions
│  ├─ windows/                   # AX, window list, Spaces, layout
│  ├─ audio/                     # CoreAudio object model, mixer, taps
│  ├─ capture/                   # ScreenCaptureKit, screenshot, recorder
│  ├─ media/                     # AVFoundation image/video tools
│  ├─ monitor/                   # samplers, SMC, metrics
│  ├─ island/                    # notch panel host + modules
│  ├─ agents/                    # Claude/Codex/Copilot/OpenCode parsers
│  └─ appmgmt/                   # updates, Homebrew, cleaner, uninstaller
└─ resources/                    # plists, icons, localization, prices
```

Crate rules:
- `core`, `settings`, `agents`, `appmgmt` pure parts compile on Windows/Linux.
- `platform` is the only crate that imports `objc2` for AppKit; feature crates
  depend on it, not on raw `objc2` everywhere.
- `ui` depends on feature view models, not the reverse.
- `apps/macbar` wires everything; it owns the main thread and the app delegate.

---

## Core designs

### Feature registry

```rust
pub struct FeatureRegistry {
    installed: HashSet<Feature>,
    enabled: HashMap<Feature, Vec<SettingKey>>,
    bindings: HashMap<Feature, Box<dyn Fn(&AppContext)>>,
}

impl FeatureRegistry {
    pub fn install(&mut self, f: Feature, ctx: &AppContext) { /* availability + binding */ }
    pub fn uninstall(&mut self, f: Feature) { /* stop service, keep settings */ }
    pub fn sync(&self, ctx: &AppContext) { /* idempotent start/stop */ }
}
```

- `Feature` is a `#[repr(u8)]` enum with stable string ids for persistence.
- Availability is a separate settings layer (`feature.<id>`), as upstream.
- Bindings are `Box<dyn Fn>` registered in one place, not a giant `match` in
  `main`.
- A service is an `Arc<Service>` with `start/stop/suspend`; `stop` is idempotent.

### Settings

- `Settings` struct with serde, nested per domain, defaults via `Default`.
- A `RawDefaults` map read once at startup for migration/import.
- Sanitizers on decode (clamp, drop invalid, bound lists).
- `schema_version` + migration chain.
- Backup = allowlist of portable fields; import validates.

### Main-thread / concurrency

- AppKit on the main thread only. A `MainThreadMarker` (objc2) should be required
  by UI constructors.
- Event taps: one dedicated thread per family (pointer, keyboard) with a
  CFRunLoop; callbacks are `extern "C"` and must not touch UI or block on the
  main thread.
- I/O: a Tokio runtime for network/process/file work; results cross via channels.
- Audio: real-time callbacks, atomics, preallocated buffers.
- Samplers: one scheduler thread with a demand-driven plan.

### UI layer

- Start with a small `ui` crate wrapping `NSStatusItem`, `NSPanel`, `NSPopover`,
  `NSStackView`, `NSGridView`, `NSButton`, `NSSlider`, `NSTextField`,
  `NSScrollView`.
- A `View` trait or simple builder functions returning `NSView`; rebuild on
  revision change, reuse views where possible.
- For Settings: either native forms or a `WKWebView` + typed bridge. Decide
  before writing 20k lines.
- Keep all strings in Fluent; a `t!` macro with typed keys.

### Localization

- Migrate to Fluent `.ftl`; one file per locale, namespaced by feature.
- Port the format validator tests (argument identity/type).
- Do not copy the 59k-line Swift string tables; extract English strings
  mechanically once, then translate.

---

## Milestones

Effort assumes 2–3 experienced Rust/macOS engineers. Dates are relative.

### M0 — Decisions & skeleton (1–2 weeks)

- Codename, bundle id, signing identity, repo layout.
- `cargo` workspace, `xtask` that assembles a minimal `.app`, signs ad-hoc,
  launches, and quits.
- CI: `cargo fmt`, `clippy -D warnings`, `cargo test` (core), `cargo check
  --target aarch64-apple-darwin` (macOS runner), `--selftest`.

**Exit:** a status item with a menu that says "Hello" runs from a signed bundle.

### M1 — Spine (4–6 weeks)

- Accessory app, status item, popover host, one section.
- Feature catalog + registry + availability.
- Typed settings + defaults + backup.
- Permissions center (Accessibility, Screen Recording) with checks/prompts/deep
  links/portal.
- Logging (`tracing` + os_log), selftest, crash-safe startup flag.
- Launch at login, single-instance/reopen, main menu.

**Exit:** installing/uninstalling a dummy feature adds/removes its panel section
and stops its service; settings survive relaunch; permission flips resync.

### M2 — First features (6–10 weeks)

Pick features with no private APIs and high user value:

- **Keep awake** (IOKit assertions, timer, battery watchdog).
- **Scroll direction inverter** (event tap, per-app exceptions).
- **Clipboard history** (pasteboard, storage, search, quick panel).
- **URL cleaner** (pure rules + pasteboard).
- **Snippets** (keyboard tap + storage).
- **Scratchpad** (files + panel).

**Exit:** a daily-usable mini-app; tests for all pure rules; event tap survives
session switch and secure input.

### M3 — Windows (8–12 weeks)

- AX wrapper with timeouts/concurrency cap.
- Window layout (actions/shortcuts/edge snap; gestures later).
- Window maximizer, auto quit.
- Switcher v1 (icons + list, simple mode), then previews (ScreenCaptureKit).
- Spaces bridge behind a capability probe.

**Exit:** switcher replaces ⌘Tab on a test Mac; layout actions work across two
displays; no main-thread stalls.

### M4 — Monitor + menu bar (6–8 weeks)

- CPU/memory/network/disk/power samplers + history.
- Menu bar metric items/renderer.
- Alerts + notifications.
- Temperatures/SMC read-only, GPU, peripherals.

**Exit:** menu bar shows CPU/memory/network; panel graphs update at the planned
cadence; idle CPU ~0 when closed.

### M5 — Capture (8–12 weeks)

- Screenshot v1: area/window/full screen, editor core, save/copy/pin.
- OCR + color picker.
- Camera preview.
- Recent captures.

**Exit:** screenshot workflow replaces the system tool for daily use; own windows
excluded; multi-display correct.

### M6 — Audio (10–16 weeks)

- CoreAudio object/property layer.
- Mixer v1: per-app volume/mute, default output, persistence.
- Device priority/output switcher.
- Boost limiter/level compensation.
- AirPlay (later).

**Exit:** per-app volume works on 14.4+; no feedback with the recorder; passthrough
untouched at 100%.

### M7 — Recorder & media (12–20 weeks)

- SCK capture + AVAssetWriter, system/mic tracks, pause.
- Trim/export, GIF.
- Cursor/typing tracks, click highlights, zoom, blur.
- Media batch tools.

**Exit:** record a 5-minute screen with system audio + mic, trim, export MP4/GIF;
crash leaves a playable fragmented file.

### M8 — Island + agents (12–20 weeks)

- Notch panel host (static pill), then timer/music/clipboard/system modules.
- Agents crate (parsers, pricing, limits) — can start much earlier, it is pure.
- Notifications/calendar/downloads/watch/mascot later.

**Exit:** island shows music + timer + system; hover/expand/fullscreen hiding
works on notched and non-notched Macs.

### M9 — App management (6–10 weeks)

- Uninstaller, cleaner, Homebrew, app updates, self-update, disk image, ports,
  kill process.

**Exit:** uninstall an app + leftovers; install/update via brew; self-update
swaps the bundle and preserves TCC.

### M10 — Parity & polish (ongoing)

- Full localization, accessibility, reduced motion, contrast.
- Hardware matrix, macOS 14/15/26/27.
- Performance/energy audit.
- Packaging, notarization, Homebrew cask, release automation.

**Total:** roughly **18–30 engineer-months** for parity; a useful MVP (M0–M3) in
**4–6 months**.

---

## Slice 1 (first PR) — exact scope

1. `xtask bundle` creates `Macbar.app` with:
   - `Info.plist` (`LSUIElement`, bundle id, version, usage strings);
   - `MacOS/macbar` binary;
   - entitlements (Apple Events, camera, audio input, calendars as needed later);
   - ad-hoc or Developer ID signing.
2. `apps/macbar`:
   - `NSApplication` accessory, `AppDelegate`;
   - one `NSStatusItem` with a template icon;
   - click → `NSPopover` containing a native view;
   - Quit menu item.
3. `core`:
   - `Feature` enum with 79 ids (data only);
   - `FeatureGroup`, `Permission`, `EnergyProfile`;
   - `install/uninstall/sync` with a fake service.
4. `settings`:
   - typed struct for the slice;
   - `UserDefaults`-compatible read/write;
   - a `SettingsStore` trait with an in-memory implementation for tests.
5. `platform`:
   - permission checks/prompts for Accessibility + Screen Recording;
   - a `selftest` binary mode printing OS/app/permission state.
6. Tests:
   - availability/defaults semantics;
   - settings round-trip;
   - feature install/uninstall idempotence.
7. CI + `README` with run instructions.

**Acceptance:** build, launch from Finder, see the icon, open/close the popover,
toggle a feature that starts/stops a fake service, relaunch and see the setting
persisted, revoke Accessibility and see the feature stop.

---

## Testing strategy

| Layer | How |
|---|---|
| Pure rules | `cargo test` (cross-platform), port upstream assertions 1:1 where possible |
| Parsers/serializers | proptest/fuzz (clipboard JSON, shelf, backup, lsof/ps, version compare) |
| Settings | round-trip, sanitizers, migrations, backup allowlist |
| Platform | `--selftest` binary + macOS CI; manual hardware matrix |
| UI | accessibility identifiers, screenshot diffs on a small set of panels |
| Performance | idle CPU, wakeups, memory, event-tap latency, audio glitches |
| Recovery | kill -9 during fan/keep-awake/update/settings write; verify restore |

The upstream's 250 test files / 14.2k assertions are the best oracle. Port them
by domain as each slice lands; do not wait for UI parity.

---

## Packaging & signing

- `xtask` (not `cargo-bundle`) assembles the bundle:
  - copy binary/resources;
  - generate Info.plist from a template;
  - build/sign helper + dylib (if used);
  - `codesign --options runtime --timestamp --entitlements`;
  - optionally `notarytool submit --wait` + `stapler`.
- Bundle id must differ from upstream (e.g. `com.example.macbar`).
- Keep one stable local signing identity for development so TCC grants survive.
- Helper: `SMAppService.daemon` or a LaunchDaemon plist + Mach service; enforce
  the app's code-signing requirement.
- Update feed: your own GitHub repo/Sparkle appcast; never upstream's.

---

## Migration from the Swift app

Optional but valuable:

- Read `com.vorssaint.utils` defaults + App Support once, behind an explicit
  "Import settings from Vorssaint" action.
- Map 909 keys into the typed schema; run the same migrations; ignore unknown
  keys.
- Do not copy clipboard/shelf/caches by default; offer separate import.
- Keep the old app installed until the user confirms.
- Because the upstream is GPL, imported user data is fine; imported code/docs
  must retain the licence.

---

## What not to do

- Do not translate SwiftUI view-for-view into AppKit; it will take years.
- Do not port localization tables into Rust source.
- Do not start with the Dynamic Island, recorder or mixer.
- Do not put event taps on the Tokio runtime or the main run loop.
- Do not use pid alone for destructive actions.
- Do not ship with ad-hoc signing on machines where permissions matter.
- Do not use the Vorssaint name/icon/bundle id/update feed.
- Do not assume a private symbol exists; probe and degrade.
