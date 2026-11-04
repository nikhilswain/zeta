# 14 — Decisions and open questions

These need answers before the first Rust commit. Defaults are recommendations,
not requirements.

## 1. Product identity

- **Name/codename:** placeholder `macbar`. It must not be Vorssaint.
- **Bundle id:** e.g. `com.example.macbar` (stable forever; TCC grants bind to it).
- **Icon/brand:** new artwork; do not reuse the upstream logo/trade dress.
- **Update feed:** your own repo/appcast; never upstream's.
- **Signing:** Developer ID Application for distribution; a stable local
  self-signed identity for development.

## 2. UI stack

| Option | Choose if | Trade-off |
|---|---|---|
| Native AppKit via `objc2` | You want the most faithful, lowest-risk shell | Most code; no SwiftUI; build a small view layer |
| Native + WKWebView for Settings | Small team, forms-heavy | Two stacks; bridge; webview lifecycle |
| egui/iced/gpui | You want fast custom UI and accept non-native | Accessibility/panel integration still native |
| Tauri | Web skills, fast forms | Heavy; accessory/panel behavior still native |

**Recommendation:** native AppKit for status item, popover, overlays, island,
capture editors; webview only for Settings if needed.

## 3. Minimum macOS

- Upstream: 14.0, arm64.
- Audio process taps require **14.4**.
- Liquid Glass requires **26** (optional).
- **Recommendation:** 14.0 floor, gate audio/glass; or 14.4 if the mixer is a
  headline feature.

## 4. Private APIs

Which are acceptable?

- SkyLight (Spaces/hotkeys) — high value, high risk.
- MediaRemote (Now Playing) — needed for the island; signature-gated.
- MultitouchSupport (middle click) — optional.
- DisplayServices/IOI2C (brightness) — needed for external monitors.
- SMC (temps/fans) — needed for monitor/fan.
- IOHIDEventSystemClient (mouse accel) — useful.

**Recommendation:** isolate all, probe at startup, degrade per feature, document
for users. Do not depend on them for the MVP.

## 5. MVP scope

Recommended first public release:

- shell + feature hub + settings;
- keep awake;
- scroll direction + smooth/linear;
- clipboard history + paste plain;
- snippets + scratchpad + URL cleaner;
- window layout + maximize + auto quit;
- monitor + menu bar metrics;
- screenshot + OCR + color picker.

Exclude for v1: mixer, recorder, island, switcher previews, fan control,
cleaner/uninstaller/Homebrew, app updates. Add them in later releases.

## 6. Localization

- Fluent (`.ftl`) vs. `rust-i18n` YAML.
- **Recommendation:** Fluent, namespaced per feature, typed key macro, port the
  format validator tests.
- Start with English; add locales when the UI stabilizes. Do not port 59k lines
  of Swift strings.

## 7. Settings migration

- Import from `com.vorssaint.utils` defaults + App Support on explicit request.
- Map 909 keys; run the same migrations; ignore unknown; never write the old
  domain.
- Offer separate imports for clipboard/shelf/caches (privacy).
- **Recommendation:** yes for settings; no for clipboard/caches by default.

## 8. Distribution

- Direct download + notarized DMG + Homebrew cask (matches upstream).
- No Mac App Store (sandbox/private APIs/self-update).
- Self-update: own signed feed, atomic swap, write-ahead markers, preserve TCC.
- **Recommendation:** copy the upstream's installer design (safety), not its
  endpoint.

## 9. Team and time

- Parity: ~18–30 engineer-months.
- MVP: ~4–6 months with 2–3 engineers.
- Decide whether to build all 79 features or a focused subset.

## 10. Test hardware

- Apple Silicon Macs on macOS 14/15/26 (and 27 when available).
- Notched and non-notched displays; multiple monitors.
- External DDC monitor; USB/Bluetooth peripherals; audio interface/AirPlay.
- A Mac you can afford to reboot/kill during fan/sleep tests.
- **Do not** test fan writes on a primary work machine.

## 11. Licensing/branding review

- Confirm GPL-3.0-or-later compliance and source distribution.
- Confirm new name/icon/bundle id/feed.
- Confirm no upstream trademark/logo in the port.
- Add SPDX headers and a NOTICE crediting the original.

## 12. Open technical questions

- Can `CATapDescription` be constructed safely from `objc2` on 14.4+? (Prototype
  before committing to the mixer.)
- Does `screencapturekit` 11.x expose everything needed (audio, screenshot,
  content filter)? (Prototype.)
- Is `accessibility` 0.2 sufficient, or do we need our own AX wrapper? (Likely
  own wrapper for timeouts/observers.)
- Can the MediaRemote perl/dylib trick be reproduced with a Rust `cdylib`? (Test
  on 15.4+.)
- Can a Rust helper be registered as a LaunchDaemon with `SMAppService.daemon`
  and enforce a code-signing requirement? (Prototype.)
- What is the smallest native view layer that makes Settings tolerable? (Spike.)
