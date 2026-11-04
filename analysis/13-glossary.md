# 13 — Glossary

Terms used across the dossier. macOS-specific unless noted.

## App / UI

- **Accessory app (`LSUIElement`)** — no Dock icon, no menu bar menu by default;
  this app installs its own main menu.
- **`NSStatusItem`** — one icon in the menu bar. `autosaveName` makes macOS
  remember its position.
- **`NSPopover`** — the bubble anchored to the status item; `.applicationDefined`
  behavior keeps it open until explicitly closed.
- **`NSPanel`** — a window subclass used for floating/non-activating surfaces
  (island, command bar, HUDs, selection overlays).
- **Non-activating panel** — can receive clicks/keys without making the app
  frontmost; essential for the command bar and switcher.
- **SwiftUI / AppKit** — declarative views vs. the older native view framework.
  The app uses both via `NSHostingController`/`NSViewRepresentable`.
- **`NSViewRepresentable`** — bridges an AppKit view into SwiftUI.
- **Reduce Motion / Increase Contrast** — accessibility settings the UI honors.
- **Liquid Glass** — macOS 26 translucent material; gated with fallbacks.

## Windows / Accessibility

- **AX / Accessibility API** — `AXUIElement` tree for other apps: windows,
  menus, roles, frames, selected text. Requires the Accessibility TCC grant.
- **AXObserver** — callback for changes to an app's AX tree.
- **AX messaging timeout** — per-element limit for a query; the app sets 0.35 s
  globally to avoid hangs.
- **Window server** — the system process that owns windows; `CGWindowList*`
  queries it.
- **`CGWindowID`** — window server id; stable while the window exists.
- **Spaces** — virtual desktops. `CGS*`/`SLS*` (SkyLight) expose which Space a
  window is on.
- **SkyLight** — private framework behind CoreGraphics window/Space APIs.
- **Stage Manager** — macOS window arrangement mode; adds a side strip and
  changes window visibility.
- **Dock tile** — an icon in the Dock; resolved via AX.
- **Mission Control** — overview of windows/Spaces; the island hides during it.

## Input

- **Event tap (`CGEventTap`)** — a callback in the input stream that can observe
  and modify/drop events. Needs Accessibility; must not block.
- **HID** — Human Interface Device; the low-level input layer.
- **HID usage** — numeric key/button identity (e.g. Caps Lock `0x39`).
- **Synthetic event tag** — `eventSourceUserData` value marking events this app
  posted, so its own taps ignore them.
- **Secure Event Input** — macOS mode for password fields; keyboard features must
  suspend.
- **Carbon hot key** — `RegisterEventHotKey`; global shortcut without
  Accessibility.
- **Symbolic hot key** — a system shortcut (⌘Tab, ⌘Space) toggled via SkyLight.
- **TIS / `UCKeyTranslate`** — keyboard layout APIs used to label shortcuts and
  type text.
- **MultitouchSupport** — private framework exposing raw trackpad contacts.

## Audio

- **AudioObjectID** — a CoreAudio object (device, stream, process, tap).
- **AudioObjectPropertyAddress** — selector/scope/element tuple for properties.
- **Process tap** — macOS 14.4+ API to capture a process's audio
  (`CATapDescription` + `AudioHardwareCreateProcessTap`).
- **Aggregate device** — a virtual device combining sub-devices and taps.
- **IO proc** — real-time callback that renders audio into a device.
- **ASBD** — `AudioStreamBasicDescription`: sample rate, format, channels.
- **Muted tap** — a tap with `muteBehavior = .mutedWhenTapped`; the app's original
  output is silenced and must be re-rendered.
- **DDC/CI** — monitor control protocol over I2C (brightness, input, …).
- **VCP** — Virtual Control Panel code; `0x10` = luminance.
- **SMC** — System Management Controller; temperatures, fans, power keys.
- **XDR** — Apple's extended dynamic range display; extra brightness headroom.

## Capture

- **ScreenCaptureKit (SCK)** — Apple's screen/audio capture framework.
- **`SCContentFilter`** — what to capture (display/window/app) and what to
  exclude.
- **`SCStream` / `SCScreenshotManager`** — continuous stream vs. one-shot image.
- **`CMSampleBuffer`** — a video/audio sample with timing.
- **`AVAssetWriter`** — writes media tracks to a file.
- **Fragmented movie** — writes moov fragments periodically so a crash leaves a
  playable file.
- **PTS / host time** — presentation timestamp vs. machine clock; audio/video
  sync depends on mapping them.
- **Vision** — OCR/barcode framework (offline).
- **`UTType`** — Uniform Type Identifier (file/image type).

## System / security

- **TCC** — Transparency, Consent and Control: the privacy permission database
  (Accessibility, Screen Recording, etc.).
- **Full Disk Access (FDA)** — broad file access grant; no prompt API.
- **Entitlements** — signed capabilities (hardened runtime, camera, audio input,
  Apple Events).
- **Hardened runtime** — required for notarization; restricts code injection.
- **Code signing identity** — certificate used by `codesign`; TCC grants are tied
  to it.
- **Notarization** — Apple's malware scan for direct-distributed apps; requires
  Developer ID + hardened runtime + timestamp.
- **Designated requirement** — the code-signing identity rule macOS uses to
  recognize an app across updates.
- **LaunchDaemon / LaunchAgent** — system/user background service managed by
  launchd.
- **`SMAppService`** — modern API to register login items and daemons.
- **Mach service / XPC** — IPC between the app and a helper.
- **Security-scoped bookmark** — a persisted permission to a user-chosen file/
  folder outside the sandbox.
- **FSEvents** — filesystem change notifications.
- **IORegistry** — kernel object tree exposed by IOKit.
- **`IOPMAssertion`** — prevents idle sleep/display sleep.
- **`pmset disablesleep`** — keeps the Mac awake with the lid closed (root).
- **sudoers rule** — a scoped `/etc/sudoers.d/...` entry allowing one command
  without a password.
- **Spotlight / `mdfind`** — metadata index/query.
- **Pasteboard** — `NSPasteboard`; supports multiple types per item.
- **Concealed/transient pasteboard type** — marker that content is sensitive/
  temporary; clipboard history must skip it.

## Rust / porting

- **`objc2`** — Rust bindings to the Objective-C runtime and frameworks.
- **`core-foundation`** — CF types/run loop/mach ports.
- **`block2` / `dispatch2`** — blocks and GCD bindings.
- **`io-kit-sys` / `objc2-io-kit`** — IOKit bindings.
- **`screencapturekit`** — safe SCK bindings.
- **`cidre` / `coreaudio-rs`** — CoreAudio bindings.
- **`accessibility` / `accessibility-sys`** — AX bindings (evaluate maturity).
- **`xtask`** — a Cargo pattern for build/packaging scripts.
- **`objc2` main-thread marker** — type-level proof a call is on the main thread.
- **`extern "C"` callback** — C ABI function for event taps/audio; must not
  unwind or panic across FFI.
