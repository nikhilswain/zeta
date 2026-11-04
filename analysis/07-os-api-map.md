# 07 — macOS API → Rust map

Every OS surface the upstream uses, what it is for, and how a Rust port can reach
it. Crate versions were checked against crates.io on 2026-11-04; treat them as a
starting point, not a lockfile.

Legend: **Risk** = likelihood of breaking/blocking the port. **Private** = not
public API; gate behind capability probes.

---

## UI and app lifecycle

| Swift API | Used for | Rust crate / FFI | Risk |
|---|---|---|---|
| AppKit (`NSApplication`, `NSStatusItem`, `NSPopover`, `NSPanel`, `NSMenu`, `NSWorkspace`, `NSRunningApplication`) | Shell, status item, popover, panels, Dock/apps | `objc2` 0.6 + `objc2-app-kit` 0.3 + `objc2-foundation` 0.3 | Medium (verbose, but stable) |
| SwiftUI | 213 files, all views | **No direct equivalent**; use AppKit views or a webview | High (largest cost) |
| `NSHostingController` / SwiftUI interop | Popover/settings content | Not available from Rust; would need a Swift bridge | High |
| Core Animation (`CALayer`, `CAAnimation`, `CADisplayLink`) | Island transitions, smooth scroll frames | `objc2-quartz-core`; `CVDisplayLink` via `core-video-sys` | Medium |
| `NSImage`/`NSAttributedString` | status item rendering | `objc2-app-kit` + `objc2-foundation` | Low |
| `NSPasteboard` | clipboard/shelf/transient paste | `objc2-app-kit` (fidelity) or `arboard` (simple) | Low |
| `NSFileManager` Trash / bookmarks | uninstaller, shelf, wallpaper | `objc2-foundation` | Low |
| `NSWorkspace` notifications | mounts, sleep/wake, session | `objc2-app-kit` | Low |
| `NSAppleScript` / Apple Events | Finder, Music, admin prompts | `objc2` + raw Apple Events, or `osascript` | Medium |

---

## Input and window server

| Swift API | Used for | Rust crate / FFI | Risk |
|---|---|---|---|
| `CGEvent.tapCreate` / `CGEventTap` | 27 files: scroll, mouse, keyboard, switcher, quit protection, cleaning mode | `core-graphics` 0.25 (`CGEventTap`) + `core-foundation` 0.10 + own CFRunLoop thread | Medium (callback safety, ordering) |
| `CGEvent` fields/posting | synthetic keys/clicks/scroll, tags | `core-graphics` | Low |
| `CGWindowListCopyWindowInfo` | window enumeration, titles, bounds | `core-graphics` | Low |
| `CGWindowListCreateImage` / `CGDisplayCreateImage` | window capture fallback | `core-graphics` | Medium (deprecated) |
| `CGPreflightScreenCaptureAccess` / `CGRequestScreenCaptureAccess` | TCC checks/prompts | raw FFI (`CoreGraphics`) | Low |
| `CGDisplay` APIs / gamma tables | brightness fallback, display topology | `core-graphics` | Low |
| `AXUIElement` / `AXObserver` / `AXIsProcessTrusted` | window/menu/Dock/selection/typing | `accessibility` 0.2 / `accessibility-sys`, or own wrapper over `application-services` FFI | Medium (timeouts, main-thread rules) |
| `AXUIElementSetMessagingTimeout` | bound hung apps | private-ish? It is public ApplicationServices | Low |
| `CGSessionCopyCurrentDictionary` | fast user switching | raw `CoreGraphics` FFI | Low |
| `Secure event input` (`IsSecureEventInputEnabled`) | suspend keyboard features | Carbon/HIToolbox FFI | Low |

### Private window-server APIs (SkyLight)

Resolved with `dlsym(RTLD_DEFAULT, ...)` in `SpaceWindowBridge` /
`SymbolicHotKeys`:

```
CGSMainConnectionID
CGSGetWindowTags
CGSWindowIsOrderedIn
CGSCopySpacesForWindows
CGSCopyManagedDisplaySpaces
CGSMoveWindowsToManagedSpace
SLSWindowQueryWindows
SLSWindowQueryResultCopyWindows
... iterator functions
CGSSetSymbolicHotKeyEnabled
CGSIsSymbolicHotKeyEnabled
CGSGetSymbolicHotKeyValue
```

- Rust: `libc::dlsym`, `core-foundation` CF types, `#[repr(C)]` function
  signatures.
- **Risk: high.** Every symbol can disappear. Probe all of them at startup; if any
  is missing, disable the feature that needs it and use a public fallback (plain
  activation). Never crash or hang.
- Legal/App Store: private API use is a distribution risk; the app is
  direct-distributed, not sandboxed.

---

## Screen capture and media

| Swift API | Used for | Rust crate / FFI | Risk |
|---|---|---|---|
| ScreenCaptureKit `SCShareableContent`, `SCStream`, `SCScreenshotManager`, `SCContentFilter`, `SCStreamConfiguration` | screenshots, recorder, previews | `screencapturekit` 11.x (safe), `objc2-screen-capture-kit` 0.3 | Medium |
| `AVCaptureSession` / `AVCaptureDevice` | camera, microphone | `objc2-av-foundation` 0.3 | Medium |
| `AVAssetWriter` / `AVAssetReader` / `AVAssetExportSession` | recorder writer/export | `objc2-av-foundation`, `objc2-core-media` | High (timestamps/tracks) |
| `AVAudioConverter` | audio format conversion | `objc2-av-foundation` / `coreaudio-rs` | Medium |
| VideoToolbox | HEVC/H.264 encode | `objc2-video-toolbox` (or via AVFoundation) | Medium |
| Vision `VNRecognizeTextRequest`, `VNDetectBarcodesRequest` | OCR/QR | `objc2-vision` 0.3 | Low |
| ImageIO / CoreImage / Metal | image encode, thumbnails, rendering | `objc2-image-io`, `image`, `objc2-core-image`, `objc2-metal` | Medium |
| Accelerate/vDSP | audio levels/FFT | `accelerate` FFI or pure Rust FFT | Low |

---

## Audio

| Swift API | Used for | Rust crate / FFI | Risk |
|---|---|---|---|
| CoreAudio `AudioObjectGetPropertyData` etc. | device/process enumeration, volume/mute | `coreaudio-rs` 0.14, `cidre` 0.29, raw `coreaudio-sys` | Medium |
| `CATapDescription` + `AudioHardwareCreateProcessTap` | per-app mixer, recorder system audio, equalizer | `objc2` (`msg_send!`) + raw CoreAudio FFI | High (macOS 14.4+, real-time) |
| `AudioHardwareCreateAggregateDevice` | mixer re-render | raw CoreAudio FFI | High |
| `AudioDeviceCreateIOProcIDWithBlock` | real-time render | raw CoreAudio FFI | High |
| `AudioUnit` / `AVAudioEngine` | (not central in the mixer) | `coreaudio-rs`/`objc2-audio-toolbox` | Medium |
| `AudioHardware` device listeners | hotplug/priority | raw CoreAudio | Medium |
| AirPlay | `AirPlayRouteManager` via macOS | `AVRoutePickerView`/`AVAudioSession` equivalents; do not implement RAOP | Medium |

**Safety:** no allocation/locks in the IO proc; always silence output on a bail
path; destroy aggregate + tap in the right order; never leave a muted tap.

---

## IOKit, SMC, power and hardware

| Swift API | Used for | Rust crate / FFI | Risk |
|---|---|---|---|
| `IOPMAssertionCreateWithName` | keep awake | `io-kit-sys` 0.5 / `objc2-io-kit` 0.3 + FFI | Low |
| `IOPSCopyPowerSourcesInfo` | battery/power | `io-kit-sys` | Low |
| IORegistry (`IOServiceMatching`, `IORegistryEntryCreateCFProperty`) | GPU, USB, block storage, AppleSmartBattery, lid | `io-kit-sys`/`objc2-io-kit` | Medium |
| `AppleSMC` + `SMCParamStruct` | temperatures, fans | raw IOKit FFI + `#[repr(C)]` struct | High (hardware-specific, root writes) |
| `IOHIDEventSystemClient` / `IOHIDServiceClient` | mouse acceleration, device identity, keyboard light | `io-kit-sys` + `objc2-io-kit` (may need manual declarations) | Medium |
| `hidutil` (subprocess) | Super key mapping | `std::process::Command` | Medium (system mutation) |
| DDC/CI over I2C | external brightness | private `IOI2C`/`DisplayServices` FFI | High (monitor-specific) |
| `DisplayServices`/`IODisplay` | built-in brightness | private-ish FFI | Medium |
| Gamma tables (`CGSetDisplayTransferByTable`) | software dimming | `core-graphics` | Low |
| `KeyboardLightBridge` | keyboard backlight | private IOHID/IOKit | Medium |
| `IOBluetoothPreferenceSetControllerPowerState` | Bluetooth sleep | raw IOBluetooth FFI | Medium |
| CoreBluetooth / IOBluetooth | accessory batteries | `objc2-core-bluetooth`, `objc2-io-bluetooth` | Medium |

---

## Services, permissions and automation

| Swift API | Used for | Rust crate / FFI | Risk |
|---|---|---|---|
| `SMAppService` | launch at login, helper daemon | `objc2-service-management` 0.3 | Low |
| `NSXPCListener`/`NSXPCConnection` | root fan helper | `objc2-foundation` + a Rust helper; raw libxpc/`xpc-connection` (old) | Medium |
| `LaunchServices`/`NSWorkspace.open` | open apps/settings | `objc2-app-kit` | Low |
| `UNUserNotificationCenter` | alerts | `objc2-user-notifications` 0.3 | Low |
| `EKEventStore` | calendar | `objc2-event-kit` 0.3 | Low |
| `AEDeterminePermissionToAutomateTarget` | automation status | `osascript` or raw Apple Events | Medium |
| `tccutil` | reset grants | subprocess | Low |
| `AuthorizationServices` / admin AppleScript | sudoers/pmset, updates | `osascript`/`AuthorizationExecuteWithPrivileges` (deprecated) or privileged helper | Medium |
| `Security.framework` | code-sign check, helper requirement | `security-framework` 3.7 / `objc2-security` | Low |

---

## Networking and data

| Swift API | Used for | Rust crate / FFI | Risk |
|---|---|---|---|
| `URLSession` | update, feeds, Homebrew JSON, prices, lyrics, share, feedback | `reqwest` 0.13 + `tokio` 1.54 (or `ureq` for a small blocking client) | Low |
| `Network.framework` (`NWPathMonitor`) | online/offline for agents | `objc2-network` / `system-configuration` events | Low |
| `SystemConfiguration` | local IP, reachability | `system-configuration` 0.8 / raw `getifaddrs` | Low |
| `CFPreferences`/`UserDefaults` | settings | `objc2-foundation` (`NSUserDefaults`) or `plist`/`defaults` | Low |
| SQLite | read OpenCode DB | `rusqlite` 0.41 (read-only, WAL) | Low |
| FSEvents / DispatchSource | log/download watchers | `notify` 9 / `fsevents` 5 | Low |
| `mdfind` / Spotlight | uninstaller, command bar file search | `mdfind` subprocess or `objc2-core-spotlight` | Low |
| `lsof` / `ps` | ports/processes | subprocess or `libproc` FFI | Low |

---

## Shell commands observed (verified)

```
/usr/bin/perl          Now Playing adapter loader
/usr/bin/osascript     admin prompt, Finder automation, music
/usr/bin/tccutil       reset TCC grants
/usr/sbin/lsof         listening ports
/usr/sbin/system_profiler  hardware/display info
/usr/sbin/diskutil     disk metadata
/usr/bin/hidutil       Super key mapping
/usr/bin/pmset         sleep disabling
/usr/bin/mdfind        Spotlight
/usr/bin/nettop        per-process network
/usr/bin/pgrep, killall, ps, env, sudo, open
/bin/ps
/usr/bin/hdiutil, codesign (installer)
brew                   Homebrew
```

All of them should go through a **bounded runner**: timeout, output cap,
termination handler, kill after grace, no `waitUntilExit` on a shared thread.

---

## Private frameworks and tools

| Private surface | Used for | Fallback if missing |
|---|---|---|
| **MediaRemote** (`MRMediaRemote*`) | Now Playing, queue, commands, artwork | Per-app AppleScript; hide unsupported controls |
| **SkyLight** (`CGS*`, `SLS*`) | Spaces visibility, window tags, symbolic hotkeys | Public CG/AX; plain activation |
| **MultitouchSupport** (`MTDevice*`) | three-finger middle click / four-finger radial | Disable middle click/tap trigger |
| **IOHIDEventSystemClient** | mouse acceleration, HID properties | Leave acceleration alone |
| **DisplayServices / IOI2C** | external brightness | Gamma/software dimming or no brightness |
| **KeyboardLight** | keyboard backlight | Hide keyboard-light control |
| **SMC** | temperatures/fans | Hide sensors/fan control |
| **IOBluetooth power** | Bluetooth on sleep | Disable feature |
| **Accessibility notification center** | notification mirroring | Disable mirroring |

Every one needs:
- a startup capability probe (`dlsym`/`IOService`/permission);
- a feature flag that hides the UI when unavailable;
- no hard dependency from unrelated features;
- a log line explaining why it degraded.

---

## Availability (upstream)

- macOS 14.0 minimum, arm64 only.
- Audio process taps: **macOS 14.4+** (`if #available`).
- Liquid Glass / macOS 26 APIs: gated.
- Some menu bar / notification behaviours differ on macOS 26/27; the code has
  explicit version checks and comments.
- Full Disk Access cannot be preflighted reliably; probing is heuristic.

**Recommendation for the port:** keep 14.0 as the floor, but gate 14.4 audio and
26+ glass. If the mixer is a headline feature, consider raising the floor to 14.4
to simplify.

---

## Risk matrix

| Area | Port risk | Why | Mitigation |
|---|---|---|---|
| SwiftUI → AppKit | **Extreme** | 213 files, 77k lines, custom layout/animation | Slice by screen; build a small view DSL; consider webview for Settings |
| ScreenCaptureKit + AVFoundation | High | async streams, timestamps, tracks, permissions | Port writer/capture early behind a test harness; fixture media |
| CoreAudio process taps | High | real-time, aggregate devices, feedback loops | Isolated crate; pure math tests; hardware test matrix |
| SkyLight Spaces | High | private, version-dependent | Capability probe + public fallback |
| SMC/fan writes | High | root, hardware-specific, dangerous | Helper with watchdog/lock/marker; hardware tests |
| AX at scale | Medium | timeouts, deadlocks, app quirks | Bound timeouts, dedicated queues, concurrency cap |
| Event taps | Medium | ordering, feedback, session switches | Dedicated thread, synthetic tags, session handling |
| MediaRemote | Medium | signature-gated since 15.4 | Perl/dylib trick or AppleScript fallback |
| TCC/signing | Medium | identity-bound grants | Stable identity from day one; document reset |
| Localization | Medium | 59k lines, typed strings | Fluent + incremental migration |
| Private APIs | Medium | legal/distribution + breakage | Isolate, probe, document |

---

## Recommended crate set (initial)

```toml
[dependencies]
objc2 = "0.6"
objc2-foundation = "0.3"
objc2-app-kit = "0.3"
objc2-core-graphics = "0.3"
objc2-core-foundation = "0.3"
objc2-core-audio = "0.3"
objc2-audio-toolbox = "0.3"
objc2-av-foundation = "0.3"
objc2-core-media = "0.3"
objc2-screen-capture-kit = "0.3"
objc2-vision = "0.3"
objc2-image-io = "0.3"
objc2-quartz-core = "0.3"
objc2-service-management = "0.3"
objc2-user-notifications = "0.3"
objc2-event-kit = "0.3"
objc2-io-kit = "0.3"
objc2-security = "0.3"
core-foundation = "0.10"
core-graphics = "0.25"
block2 = "0.6"
dispatch2 = "0.3"
io-kit-sys = "0.5"
mach2 = "0.7"
security-framework = "3.7"
system-configuration = "0.8"
screencapturekit = "11"
accessibility = "0.2"        # evaluate; may need own wrapper
rusqlite = "0.41"
serde = { version = "1", features = ["derive"] }
serde_json = "1"
plist = "1"
reqwest = { version = "0.13", features = ["json", "rustls-tls"] }
tokio = { version = "1", features = ["rt-multi-thread", "macros", "fs", "time", "sync"] }
tracing = "0.1"
tracing-subscriber = "0.3"
```

Do not add all of these at once. Start with `objc2*`, `core-foundation`,
`core-graphics`, `serde`, and add a framework when its feature slice begins.
