# 02 — Architecture

## Layers

```
┌──────────────────────────────────────────────────────────────────────┐
│ App/            lifecycle, status item, popover, windows, startup     │
├──────────────────────────────────────────────────────────────────────┤
│ UI/             SwiftUI views + AppKit representables                 │
│   MenuPanel, Settings, Notch, Screenshot, Recorder, Switcher, Shelf… │
├──────────────────────────────────────────────────────────────────────┤
│ Services/       one singleton per feature family, platform behaviour  │
│   *_Support.swift = pure rules; *_Service.swift = OS side effects     │
├──────────────────────────────────────────────────────────────────────┤
│ Core/           FeatureCatalog, Defaults, Permissions, GlobalShortcut,│
│                 SettingsBackup, Localization, URLCleaning, ColorValue │
├──────────────────────────────────────────────────────────────────────┤
│ macOS frameworks: AppKit, SwiftUI, CoreGraphics, ApplicationServices,│
│ IOKit, CoreAudio, AVFoundation, ScreenCaptureKit, Carbon, EventKit…  │
└──────────────────────────────────────────────────────────────────────┘
```

The `*Support.swift` split is deliberate and is the single most important
pattern to copy. Pure decisions (geometry, scoring, sanitizers, parsers, state
machines) live outside AppKit/IOKit with comments explaining why, so the custom
test harness can pin them without a Mac UI. The corresponding `*Service.swift`
owns observers, taps, timers and OS calls.

Examples:
- `WindowLayoutSupport` (pure geometry/keyboard math) vs.
  `WindowLayoutService` (AX, taps).
- `CleanerSupport` (eligibility rules) vs. `JunkCleaner` (filesystem scan).
- `FanControlSupport`/`SMCValueCodec` (validation/codec) vs.
  `FanControlHardware` (SMC calls).
- `ClipboardHistorySupport` (entry model/search/JSON) vs.
  `ClipboardHistoryService` (pasteboard polling, panel).
- `AppUpdatesSupport` (version rules/feeds) vs. `AppUpdatesService` (network,
  brew, installers).

A Rust port should preserve this split as `*-core` (no macOS imports) and
`*-macos` (platform adapters), because it is also the only way to test on Linux
CI.

## Startup sequence (verified — `AppDelegate.applicationDidFinishLaunching`)

1. `NSApp.setActivationPolicy(.accessory)`.
2. Apply appearance; start keyboard-layout observer for shortcut labels.
3. Set `UNUserNotificationCenter` delegate only if a bundle id exists (bare
   binary runs otherwise abort).
4. `beginStartupWatch()` — writes a "startup did not finish" flag; cleared after
   20 healthy seconds or on clean quit. If the previous run left it set, this run
   skips onboarding/What's New so a crash loop never repeats the same window.
5. Bound all AX calls to **0.35 s** (`AXUIElementSetMessagingTimeout`).
6. Warm `AssistiveKeyboard.isRunning` (first AppKit process lookup).
7. `BundleMigration.run()` — rename old bundle / relaunch if needed.
8. Sweep recorder GIF workspace off-main.
9. `FeaturePreset.prepareFirstRunAvailability()` — clean install starts from the
   Essential preset (mixer, keep awake, CPU/GPU/memory/network/disk/power).
10. Repair launch-at-login registration (off-main, `SMAppService` can stall).
11. `BrightnessService.restoreDisplaysLeftOff()` — never leave a display black.
12. Install a main menu (accessory apps get none, so ⌘Q/⌘W/⌘C… would not work).
13. `HorizontalWheelScrolling.install()`; one-time panel layout migration.
14. Create `StatusItemController`, wire left click → popover, right click →
    menu or keep-awake toggle, metric clicks, clipboard preview, shelf anchor.
15. `setUpPopover()` — `NSPopover` with `MenuPanelView`, `.applicationDefined`
    behavior, full-size content on macOS 26+.
16. `bindManagers()` (keep-awake notifications).
17. `SystemShortcutTakeover.recoverIfNeeded(keeping: AppSwitcher.launchTakeoverIDs())`.
18. `HotkeyManager.syncWithPreferences()`.
19. `KeepAwakeManager.recoverIfNeeded` + `activateOnLaunchIfNeeded`.
20. `FanControlService.recoverIfNeeded`, `SpacesOrderHold.recoverIfNeeded`.
21. **`FeatureRuntime.shared.syncAtLaunch()`** — the only place services start.
22. `MaxCapacityProbe.refreshIfStale()` if battery + monitor installed.
23. `UpdateService.startAutomaticChecks()`.
24. Subscribe to Accessibility/Screen Recording permission flips and re-sync the
    affected features (no relaunch needed).
25. Subscribe to language changes → rebuild the main menu.
26. Next run-loop turn: onboarding or (update intros → status-item recovery →
    What's New / highlights / preview windows).

### Invariants encoded in startup

- Nothing heavy runs before the status item exists.
- A feature that is not installed is never instantiated — not even by a
  permission subscriber, because `FeatureRuntime.sync` filters on
  `isAvailable`.
- Recovery paths run before services so a crash cannot leave hardware in a
  modified state (fans, display brightness, sleep disabled, mouse acceleration,
  Spaces order).
- Optional windows are suppressed after a failed startup.

## Shutdown sequence (verified — `applicationWillTerminate`)

Order matters; each of these restores something the OS otherwise keeps:

1. Restore borrowed input source (Command Bar uses a different keyboard layout).
2. Stop Dynamic Island (without restoring capture).
3. End startup watch.
4. Restore displays that were turned off; stop extra brightness.
5. Stop network monitoring, URL cleaner, focus-follows-mouse, window maximizer.
6. Suspend window layout, keyboard/mouse debounce, snippets, Super key.
7. Suspend switcher, mouse buttons, middle click, scroll inverter, smooth scroll.
8. Restore mouse acceleration if it was changed or a journal is pending.
9. Suspend mouse navigation, Dock preview, sound output switcher, precise volume.
10. Stop all mixer engines.
11. Restore fans if this process changed them (`FanControlService`).
12. Restore preferred microphone override.
13. Flush scratchpad debounce.
14. `SystemShortcutTakeover.restoreAll()` — give back every macOS shortcut.
15. Flush clipboard history through its async write pipeline.
16. `KeepAwakeManager.deactivate(reason: .quit)` — release power assertions and
    `pmset disablesleep`.

**Port requirement:** a Rust implementation needs the same "restore on exit and
on crash recovery" journal. Taps and observers die with the process, but hardware
state, `pmset disablesleep`, display brightness, fan control, mouse acceleration
and Spaces order do not.

## Feature runtime

### Catalog

`AppFeature` is a `String`-backed enum with **79 cases**. The raw value is the
persisted identity, so cases can be added but never renamed. Each case supplies:

| Property | Meaning |
|---|---|
| `group` | hub section (windowsDock, mouseKeyboard, clipboardFiles, sound, energyDisplay, tools, dynamicIsland, monitor) |
| `symbolName` | SF Symbol |
| `availabilityKey` | `feature.<raw>` (built by `DefaultsKey.featureAvailable`) |
| `isBeta` | fan control, kill process |
| `isAvailable` | reads the availability key |
| `enabledKeys` | keys whose "on" means the feature is engaged (for permissions portal); empty = on-demand tool |
| `initialEnableKeys` | what to turn on at first install |
| `permissions` | TCC permissions the feature can use |
| `onboardingPermissions` | broad grants worth asking for at first run |
| `installedByDefault` | whether an update/clean install keeps it |
| `energyProfile` | idle / mouse / pointer / keyboard / inputs / periodic |
| `offeredWhenNeverSwitchedOn` | hub nudge candidates |

### Availability is a layer above enable keys

- Uninstalled → feature disappears from Settings, panel and menu bar; its service
  is torn down and never instantiated on next launch.
- Installed but its own switch off → appears, but does no work.
- First install → `enableOnFirstInstall` turns on the main control **only if no
  enable key was ever saved**, so a deliberate "off" survives uninstall/reinstall.
- Reinstall → saved settings return.
- Uninstall mid-session stops work immediately, but an already-created singleton
  stays in memory until restart; `needsRestartToUnload` drives the hub banner.

### Lazy bindings

`FeatureRuntime.bindings` is a `[AppFeature: () -> Void]` dictionary. A closure
runs only when the feature is available. This is how the app avoids instantiating
79 services at launch. The closure calls `X.shared.syncWithPreferences()`, which
is idempotent and starts/stops the service based on its own enable keys.

Examples:
- `.switcher` → `WindowUseTracker.syncWithFeatures()` + `AppSwitcher.sync…`
- `.clipboardHistory` → clipboard service + auto-clear service
- `.mixer` → precise volume roller + mixer + input device manager
- `.notch` → `NotchService.syncWithPreferences()`
- `.fanControl` → monitor plan change + recovery if needed

**Port pattern:** a `FeatureRegistry` with `install(feature)` / `uninstall(feature)`
and `sync(feature)` closures, all gated by availability. Avoid a global
`main()` that constructs every service.

### Presets

Three hub presets (`FeaturePreset`):

| Preset | Features | Enabled on apply |
|---|---|---|
| `essential` | mixer, keep awake, CPU/GPU/memory/network/disk/power | none |
| `windows` | switcher, window layout, Dock preview, Dock click, window maximizer | switcher, dock preview, dock-click minimize, maximize |
| `battery` | CPU, memory, power | none |

A clean install starts from Essential before any binding runs. Applying a preset
uninstalls everything else but deletes no settings.

## Service lifecycle pattern

Every service follows a variant of:

```swift
final class XService: ObservableObject {
    static let shared = XService()
    private var tap: CFMachPort?
    private var observers: [NSObjectProtocol] = []

    func syncWithPreferences() {
        let wanted = AppFeature.x.isAvailable && UserDefaults.standard.bool(forKey: …)
        wanted ? start() : stop()
    }
    func suspend() { stop() }          // app is terminating / session changed
    private func start() { … }         // create taps/observers/timers
    private func stop()  { … }         // remove them, restore state
}
```

Rules the code repeatedly enforces:

- **Off means nothing installed** — no observers, timers, taps, polling.
- **Idempotent start/stop** — `sync` is called on every relevant defaults change.
- **Fail open** — if a tap cannot be created (no Accessibility), the feature is
  simply off; it never blocks input with no way out.
- **One-shot tools** don't poll permissions; they check at invocation.
- **No fixed sleeps for OS transitions** — poll the window server/session state
  (SpaceHop, display restore, Dock preview) instead.
- **Bounded work** — shell commands have a timeout and output cap; AX calls have
  a 0.35 s messaging timeout and a 24-query concurrency cap with a 5 s batch
  budget.

## Threading model

| Context | Used for |
|---|---|
| Main thread | AppKit, SwiftUI, all `@Published` mutation, most service state |
| `PointerTapRunLoop` | Dedicated thread + CFRunLoop for event taps in the path of clicks/wheel; no UI, no AX |
| Per-service serial queues | Audio graph, clipboard writes, agent log reading, recorder, WhatsApp organizer, etc. |
| `OperationQueue` (max 24) | Accessibility window queries (switcher, Dock, command bar) |
| Audio threads | CoreAudio render/tap callbacks; lock-free/atomic flags, no allocation ideally |
| `BoundedProcessRunner` | Child processes off-main with timeout, output cap, termination handler (never a blocked `waitUntilExit`) |
| Global utility queue | Full Disk Access probe, GIF sweep, launch-at-login repair |

Key shared-state primitives: `NSLock`, `os_unfair_lock` via `withLock`, atomics
(`OSAtomic*`), `DispatchQueue` confinement, `@unchecked Sendable` only with a
documented confinement rule. There are a few `DispatchQueue.main.sync` calls, but
the comments show they are used deliberately (e.g. admin prompt activation).

**Rust mapping:** `tokio` for async I/O, a dedicated thread + `CFRunLoop` for
event taps, `parking_lot`/`std::sync::Mutex` for state, `crossbeam` channels for
audio, `std::process` with a watchdog thread for bounded commands. Do not put
event taps on the async runtime.

## Event taps

27 files create `CGEvent.tapCreate`. Typical setup:

```swift
CGEvent.tapCreate(
  tap: .cgSessionEventTap,
  place: .tailAppendEventTap,
  options: .defaultTap,
  eventsOfInterest: mask,
  callback: { proxy, type, event, userInfo in … return Unmanaged.passUnretained(event) },
  userInfo: self)
```

Patterns worth copying:

- **Synthetic event tagging** — posted events carry
  `eventSourceUserData == syntheticTag` and are ignored by other taps, preventing
  feedback loops.
- **Own-process filtering** — `eventSourceUnixProcessID != ownPID`.
- **Tap disabled handling** — re-arm on `.tapDisabledByTimeout`/`.tapDisabledByUserInput`
  only while the login session is active.
- **Session handoff** — `SessionActivity` gives the tap back when fast user
  switching moves the session to the background, so the active user's input is not
  stalled; rebuild on return.
- **Ordering** — smooth scroll consumes the wheel before direction inversion;
  the switcher consumes scroll while open; direction inversion checks
  `ScrollWheelHIDStage` to know whether a HID-level stage already saw the event.
- **Graceful degradation** — no Accessibility → no tap → feature off.
- **Teardown** — disable the tap, remove the run-loop source, invalidate the
  Mach port on the owning thread; never leave a disabled tap in the chain.

**Rust mapping:** `core-graphics` exposes `CGEventTap`; the callback must be
`extern "C"`. You will likely write a small safe wrapper that owns the
`CFMachPort`, `CFRunLoopSource`, and a `Box<dyn FnMut>` user data pointer. Keep
the same synthetic tag and session logic.

## Permissions center

`Permissions` is an `ObservableObject` singleton that exposes:

| Permission | Check | Prompt |
|---|---|---|
| Accessibility | `AXIsProcessTrusted()` | `AXIsProcessTrustedWithOptions(prompt)` |
| Screen Recording | `CGPreflightScreenCaptureAccess()` | `CGRequestScreenCaptureAccess()` |
| Full Disk Access | read TCC.db or list protected dirs | no API; open pane, touch protected paths first |
| Notifications | `UNUserNotificationCenter.getNotificationSettings` | request via UN |
| Camera / Mic | `AVCaptureDevice.authorizationStatus` | `requestAccess` |
| Calendar | `EKEventStore.authorizationStatus` | `requestFullAccessToEvents` |
| Automation | `AEDeterminePermissionToAutomateTarget` | no prompt (`askUserIfNeeded=false`); action prompts |
| App Management | no preflight | system records on first write |
| Audio capture | no preflight | system prompt on first tap |

Notable behaviours:

- Accessibility/Screen Recording are polled only while a running feature or a
  visible permission surface needs them. Cadence: 2.5 s while needed/not granted,
  60 s while granted, none when idle. Full Disk Access is never polled (it only
  changes across relaunch and probing touches protected paths).
- A permission flip re-syncs the exact feature list via `FeatureRuntime.sync`;
  no relaunch.
- "Start over" runs `tccutil reset Accessibility|ScreenCapture <bundleID>` off-main.
- The portal computes `AppFeature.activeFeatures(using:)`, including dynamic
  cases: simple-mode switcher doesn't need Screen Recording; the notch only needs
  Accessibility for specific modules; monitor notifications only count when an
  alert is on; etc. This logic is pure and injectable — port it as a table-driven
  function and test it.

## Settings

- 909 `DefaultsKey` constants, plus `Defaults.register()` with a registry of
  defaults for every key.
- Per-key sanitizers (`sanitizedAppVolume`, list dedupe, bundle-id validation,
  UID validation) and migrations (`migrateSilentHeadphonesDisconnectVolume`,
  `migrateAppVolumesToPositions`, availability migrations, bundle rename).
- Settings backup: an allow/deny list, versioned format, JSON file, coordinated
  read/write, CLI `--export-settings` / `--import-settings` modes that run before
  the app starts.
- Machine-specific values (folder bookmarks, agent profile paths, DDC paths,
  recorder/screenshot save folders, wallpaper paths) are excluded from backups.
- Most complex models are stored as JSON strings inside a single defaults key
  (snippets, radial profiles, clipboard history, shelf items, recorder presets,
  command bar usage). Images and large blobs go to Application Support.

See [06-data-and-persistence.md](06-data-and-persistence.md).

## Localization

- `L10n.shared` publishes the current `AppLanguage`; 13 locales (en, pt-BR, es,
  sk, de, fr, it, ja, ko, zh-Hans, zh-Hant-TW/HK, tr, ru, uk).
- Strings are **typed Swift structs** (`Strings`, `FeatureStrings`,
  `ScreenshotFeatureStrings`, …), one field per string, with one translation file
  per language (1,088–1,121 lines each).
- A home-grown format validator (`TestFormat`) checks `%1$@`-style placeholders:
  explicit argument identity, type safety, escaped `%%`, and that a translation
  may reorder arguments but not change their types.
- Pluralization uses `CountAgreement`.
- Info.plist permission strings are localized separately in `.lproj` files.

**Port recommendation:** use Fluent (`.ftl`) with typed accessors generated by a
macro/build script, and port the validator tests. Do not copy the 59k-line string
tables into Rust source.

## UI composition

- **Status item** — `NSStatusItem` with a custom black-hole glyph, optional
  countdown title, optional separate metric items, optional clipboard preview.
  Rendering is custom (`MenuBarRenderer`) and pixel-aware; placement recovery is
  a whole subsystem (`StatusItemPlacementSupport`, `StatusItemAnchorSupport`).
- **Main panel** — `NSPopover` + `MenuPanelView` (SwiftUI). 12 reorderable
  sections: keep awake, brightness, mixer, system, network, disk, power, fan,
  utilities, controls, toggles, wallpaper. Sections are gated by installed
  features and can be hidden/reordered.
- **Settings** — separate `NSWindow` hosting SwiftUI; 66 files, sidebar directory
  with search keywords, feature hub, permission portal, per-feature pages.
- **Dynamic Island** — a custom borderless `NSPanel` at a high window level,
  resized/animated with Core Animation around the notch (or a simulated notch on
  non-notched Macs). 50 service files + 41 UI files.
- **Overlays** — screenshot selection panels (one per screen), recording
  indicator, cleaning-mode overlay, radial menu, command bar, quit-protection
  HUD, shelf, clipboard quick panel.
- **Design system** — `UI/Theme.swift`, `UI/SharedUI.swift`,
  `UI/MenuBarMetricsPreview.swift`, `LiquidGlassSupport` (macOS 26 glass with
  fallbacks).

See [05-ui-and-shell.md](05-ui-and-shell.md).

## Numeric constants worth preserving

| Constant | Value | Where / why |
|---|---|---|
| AX messaging timeout | 0.35 s | global, set at launch |
| AX query concurrency | 24 | switcher/Dock/command bar |
| AX batch budget | 5 s | prevents main-thread stalls |
| Switcher max windows | 48 | readable, bounded previews |
| Switcher min window size | 80×60 | filters tooltips/panels |
| Permission poll | 2.5 s / 60 s / off | needed vs granted vs idle |
| Shell default timeout | 5 s | `Shell.defaultTimeout` |
| Shell output cap | 4 MB | `BoundedProcessRunner` |
| Keep-awake default duration | 900 s for fan max cooling; user timers configurable | fan policy / keep awake |
| Fan max cooling session | 900 s | helper policy |
| Startup healthy time | 20 s | crash-loop guard |
| Clipboard recent captures | 12 items / 256 MB | privacy doc |
| Agent log history | 13 weeks | OpenCode query bound |
| SpaceHop arrival | poll 50 ms, timeout 1.2 s | no fixed sleeps |
| Menu bar metric refresh | ~2 s while enabled | `StatusItemController` |

## Architectural weaknesses / port warnings

- **Massive singletons.** Many services assume main-thread access and global
  state. Rust will need explicit ownership (`AppState` passed via `Arc`) and
  thread-affine wrappers.
- **AppKit run-loop assumptions.** Timers, `DispatchQueue.main.asyncAfter`,
  `NSPopover` animations and AX callbacks assume a running CFRunLoop. A Tokio-only
  design will not work for the shell.
- **Private APIs.** SkyLight (`CGS*`, `SLS*`), MediaRemote, MultitouchSupport,
  IOHIDEventSystemClient, and SMC ABI are undocumented and can break on any macOS
  release. Isolate them behind capability probes and fallbacks.
- **String-typed settings.** 909 keys with no schema; a Rust port should introduce
  a typed settings struct with serde and a migration layer that can read the old
  defaults for import.
- **No sandbox.** The feature set depends on broad filesystem/process/Apple Events
  access. Mac App Store distribution is not realistic.
- **SwiftUI-only views.** 213 files import SwiftUI. Rebuilding them in AppKit is
  the largest single cost of the port; plan for it explicitly.
