# 04-02 — Mouse, keyboard and input taps

Covers: `scrollInverter`, `scrollHorizontal`, `scrollZoom`, `linearScroll`,
`smoothScroll`, `focusFollowsMouse`, `mouseAcceleration`, `mouseNavigation`,
`mouseButtonShortcuts`, `middleClick`, `mouseClickDebounce`,
`keyboardDebounce`, `textSnippets`, `superKey`, `quitWindowProtection`.

## The event-tap framework

All features in this document depend on `CGEvent.tapCreate`. The upstream has
converged on a set of rules that are not obvious and are worth copying exactly.

### Dedicated tap thread

`PointerTapRunLoop` owns one background thread with a CFRunLoop. Event taps are
added there, not to the main run loop. Reason (from the source): an active tap
holds each event until its callback returns, so a tap on the main run loop makes
every click/wheel in every app wait for SwiftUI drawing or Accessibility work.
That shows up as delayed clicks, and if the wait crosses the system timeout the
window server disables the tap and drops events.

The thread does nothing else: no UI, no timers, no AX. Callbacks must be
thread-safe. Sources are removed with `CFRunLoopPerformBlock` on the owning
thread; the Mach port is invalidated only after the tap is disabled.

### Tap placement and ordering

- Smooth scroll inserts at the **head** and consumes the wheel; direction
  inversion appends at the **tail** and sees what remains.
- Direction inversion checks `ScrollWheelHIDStage` to know whether a HID-level
  stage already saw the event (remote screens post below HID).
- Synthetic events carry `eventSourceUserData == syntheticTag` and are ignored by
  every tap; the process id is also compared against `getpid()`.
- A disabled tap is re-armed only while the login session is active.
  `SessionActivity` gives the tap back when fast user switching makes this
  session background, and rebuilds on return. Re-arming a handed-back tap would
  reintroduce the stall for the active user.
- Secure input (`SecureInputWatch`) suspends keyboard features while a password
  field is focused, so keystrokes are never swallowed or transformed there.
- `MouseAppExceptions` resolves the app under the pointer (or frontmost) and
  each feature keeps its own exclusion list. Resolution is cached until the
  pointer leaves that window; with empty lists it costs almost nothing.

### Common start/stop shape

```swift
func syncWithPreferences() {
    let wanted = AppFeature.x.isAvailable && defaults.bool(forKey: …)
    if SessionActivitySupport.tapShouldRun(featureWanted: wanted,
                                           accessibilityGranted: AXIsProcessTrusted(),
                                           sessionIsActive: SessionActivity.shared.isActive) {
        start()
    } else { stop() }
}
```

`start()` creates the tap, adds the run-loop source, enables it, installs
observers. `stop()` disables, removes the source, invalidates the port, clears
per-gesture state. Both are idempotent.

---

## Scroll direction (`scrollInverter`)

Files: `ScrollInverter` (0.4k L) + `ScrollWheelSupport` (0.7k L) +
`ScrollWheelHIDStage` + `HorizontalWheelScrolling`.

- Vertical and horizontal inversion are independent switches; per-app exceptions.
- `ScrollWheelSupport` classifies an event:
  - `isContinuous` (trackpad/Magic Mouse) vs. discrete mouse wheel;
  - momentum phase / scroll phase / scroll count;
  - time since the last gesture phase, to distinguish a new gesture from
    momentum tail;
  - vertical-only vs. horizontal, and axis deltas.
- Only classic mouse wheels are inverted (trackpad "natural scrolling" is left to
  macOS); drivers that report a wheel as continuous are detected and included.
- The tap rewrites the axis delta and leaves phase/momentum fields intact.
- Modifier-based horizontal (`scrollHorizontal`): while a chosen modifier is
  held, vertical wheel delta becomes horizontal. Control is special: native
  Control-wheel zoom stays zoom unless explicitly chosen for horizontal; own
  windows and excluded apps keep zoom.
- Zoom (`scrollZoom`): modifier + wheel produces a synthetic pinch
  (`magnification` events, phase begin/change/end) at the pointer location. The
  gesture is latched to the view under the pointer; moving to another view ends
  the previous pinch and starts a new one. A synthetic tag keeps other taps from
  processing the posted events.

Tests: `LinearScrollTapTests`, `ScrollHorizontalModifierTests`,
`ScrollZoomFocusTests`, `SmoothScrollRoutingTests`, `PointerInputFeatureTests`.

---

## Linear scrolling (`linearScroll`)

Files: `ScrollInverter` + `ScrollWheelSupport`.

- Makes every wheel notch scroll the same number of lines, independent of how
  fast the wheel spins. Apple's acceleration curve is bypassed.
- Applies to discrete mouse wheels, not trackpads/momentum.
- Configurable lines per notch.
- The cap is applied in `ScrollInverter` when smooth scroll is also on, because
  smooth scroll consumes the original tick first and replays pixels.

---

## Smooth scrolling (`smoothScroll`)

Files: `SmoothScrollService` (0.6k L) + `SmoothScrollSupport` (0.3k L).

Pipeline:

1. Head-insert tap swallows each mouse-wheel tick.
2. `SmoothScrollSupport.Engine` converts the tick distance into a per-axis
   velocity/position plan with ease-out, response and coast parameters.
3. A `CADisplayLink` (or `Timer` fallback) emits continuous pixel scroll events
   at display refresh, carrying the original modifiers and a synthetic tag.
4. Sub-pixel carry is preserved between frames.
5. The target event is annotated with the original window routing data and
   posted to the same receiver, so the pointer does not move and the event lands
   in the correct window/view.
6. Trackpads, Magic Mouse and momentum events pass through untouched.
7. If the input device changes mid-glide (discrete vs. continuous), the tail is
   dropped rather than mixing distance models.
8. The inverter sees the glide frames but ignores them by tag/pid, so it must not
   re-invert them; the flip is applied by smooth scroll itself when both are on.
9. Nothing exists while the feature is off: no tap, no display link, no timer.

Parameters: speed (pixels per tick), response (0–100, how soon it follows),
coast (0–100, how long it keeps gliding). Tests: `SmoothScrollRoutingTests`,
`LinearScrollTapTests`.

**Port note:** this is a good first "motion" feature because it is observable,
self-contained and has a pure engine. Rust needs `CVDisplayLink` or a
`CADisplayLink` equivalent; on macOS `CVDisplayLink`/`CGDisplayLink` is the
native choice. Do not use a 60 Hz `sleep` loop.

---

## Focus follows mouse (`focusFollowsMouse`)

Files: `FocusFollowsMouseService` (0.3k L) + support.

- Polls/evaluates the window under the pointer after a configurable delay.
- Raises/focuses only if the pointer has settled (optional "wait for stop").
- Exceptions per app; own panels stop the scan before querying AX (querying our
  own AX tree from a worker can deadlock against the main thread).
- Uses the native mouse target's app, not the topmost overlay, so a HUD above a
  window doesn't steal focus.
- No Accessibility → off.

Pure support: `FocusFollowsMouseEvaluation`, phases (waiting, eligible,
suppressed), state.

---

## Mouse acceleration (`mouseAcceleration`)

Files: `MouseAccelerationService`, `MouseAccelerationRecovery`,
`MouseAccelerationGuard`.

- Sets the per-device HID property `HIDMouseAcceleration = -1` on mice only;
  trackpads are deliberately excluded.
- Uses `IOHIDEventSystemClientCreateSimpleClient` +
  `IOHIDEventSystemClientCopyServices`, matches services by registry id and
  identity, reads/writes properties with `IOHIDServiceClientCopyProperty` /
  `SetProperty`.
- Records previous values in a journal before changing anything, so a crash or
  forced quit can restore them at next launch (`recoverPendingAtLaunch`).
- Handles device hot-plug: new mice get the setting, removed devices are dropped
  from the journal.
- Restores on feature off, app quit, and before uninstall.
- `MouseAccelerationGuard` is a CLI recovery mode used by the app at launch.

**Port note:** use `objc2-io-kit`/`io-kit-sys` for the IOHID client, or raw FFI to
the private-ish `IOHIDEventSystemClient` API. Keep the journal format compatible
if migrating users.

---

## Side buttons, wheel and gestures

### Mouse navigation (`mouseNavigation`)

- Back/Forward buttons map to the app's native Back/Forward menu command
  (`⌘[` / `⌘]` or the localized equivalent) or to the browser's web handler.
- Inspects the frontmost app's AX menu bar to find a command whose title matches
  Back/Forward and whose key equivalent is present; if found, presses it.
- Apps that handle side buttons themselves (browsers, VMs, remote desktops) get
  the untouched event; an app with no matching command gets its click back.
- `MouseNavigationKeys` maps localized menu titles and shortcuts; web-handler
  detection avoids stealing from apps that already do the right thing.
- Swallowed press/release pairing is tracked so a button never sticks.

### Mouse button shortcuts (`mouseButtonShortcuts`)

- Maps extra buttons and side-wheel directions to key shortcuts.
- The mapped button's click is consumed entirely (the app under the pointer never
  sees it).
- One button can instead hold-and-drag for Spaces/Mission Control: the press is
  held back, and if the pointer does not move before release it is replayed as an
  ordinary click.
- `SpacesGesturePress` tracks press location/time and the decision.
- No mapping + feature off → no tap.

### Middle click (`middleClick`)

- Uses the private **MultitouchSupport** framework via `dlopen`/`dlsym` to read
  raw trackpad contacts. This is the only source; every middle-click utility uses
  it. If the framework or symbols are missing, the feature simply stays off.
- A three-finger **physical click** becomes a middle click; four fingers while
  macOS three-finger drag owns three.
- Opt-in tap mode: a light three/four-finger tap fires a middle click. By
  default taps, swipes and resting fingers never click.
- Filters accidental contacts, palm rejection, drag gestures, and the system
  three-finger-drag preference (`com.apple.AppleMultitouchTrackpad` /
  `com.apple.driver.AppleBluetoothMultitouch.trackpad`).
- The same recognizer can open the radial menu on a four-finger tap, so the
  service runs if either feature needs it.
- Contact frames are delivered on the Multitouch callback thread; state shared
  with the tap is lock-protected.

**Port note:** this requires the exact `MTTouch` struct layout and private
function signatures; isolate in one module with a capability probe. If it fails,
middle click is unavailable — never crash.

### Mouse click debounce (`mouseClickDebounce`)

- Primary/secondary/middle only; extra buttons keep their existing ownership.
- A complete accidental click immediately after a healthy click is suppressed.
- Down/up pairing is tracked: a suppressed down owns exactly one suppressed up;
  every up of an accepted down passes. This prevents a stuck button.
- Never delays an up to "repair" a long press.

### Keyboard debounce (`keyboardDebounce`)

- Suppresses duplicate physical key-downs inside a short window.
- Auto-repeat from a held key is left untouched (uses `keyDown` repeat flag and
  timing).
- Per-key state, event kinds (down/up/repeat), and a key catalog for modifiers.

### Per-app exceptions

`MouseAppExceptions` + `MouseAppExceptionSupport`:
- One list per feature/scope: scroll direction, linear scroll, smooth scroll,
  mouse buttons, navigation, middle click, focus follows mouse, keyboard
  debounce, etc.
- The app under the pointer is resolved from the window under the cursor, with a
  fallback to the frontmost app; overlays/Launchpad/menus answer in place of the
  app window they cover.
- Lists store bundle ids and executable-path identities; a path identity survives
  apps without a bundle.
- Resolution is cached until the pointer leaves the window; empty lists cost
  nothing.

---

## Text snippets (`textSnippets`)

Files: `TextSnippetService` + `TextSnippetSupport` + `SnippetLibraryService`.

- A keyboard tap watches typed characters and matches triggers.
- Trigger → replacement; supports `{{date}}`, `{{time}}`, `{{datetime}}`,
  `{{clipboard}}` with configurable date formats.
- A clipboard-based insertion path is used to type text at the caret without
  synthesizing every key; the original clipboard is restored.
- Searchable snippet library (menu/panel) inserts without typing the trigger.
- Per-app exceptions and secure-input suspension.
- Snippets persist as JSON in defaults; ids/raw values are stable.
- The tap, observers and snippet cache exist only while the feature is on.

Tests: `TextSnippetExpansionTests`, `ClipboardFeatureTests` (snippet sections).

---

## Super key (`superKey`)

Files: `SuperKeyService` (0.9k L) + support + `SuperKeyMappingGuard`.

Problem: Caps Lock is a lock, not a holdable key; no software above the driver
sees down/up. Solution: remap the source key to **F18** via the HID keyboard
mapping table (`hidutil`), then a keyboard tap treats F18 as the Super key and
adds the user's chosen modifiers to other keys while it is held.

- Sources: Caps Lock, right Command/Option/Control/Shift (HID usages).
- Mapping table is read/written with `hidutil`, with readback verification.
- Refusals are explicit: foreign mapping in the way, system refused, keyboard tap
  refused. The feature never leaves the source key dead.
- The mapping is removed when the feature goes off or the app quits; a guard CLI
  recovers a mapping left by a crash.
- Solo tap action: none / Caps Lock / input source / Escape.
- Per-app exceptions; secure input suspends.
- A held-key watchdog cancels a stuck modifier state.

**Port note:** `hidutil` is a subprocess; keep the bounded runner and the
readback check. This is a good example of a feature that mutates system state and
therefore needs a recovery journal.

---

## Quit protection (`quitWindowProtection`)

Files: `QuitProtectionService` (0.7k L).

- Guards only ⌘Q and ⌘W. Every unrelated event passes through without consulting
  the main app or AX.
- Per-app settings and modes: hold to confirm, double press, extra modifier.
- Shows a non-activating HUD with progress; the target app never loses focus.
- Distinguishes the native app switcher (⌘Tab) and other system shortcuts;
  never blocks them.
- Handles key-up/flags-changed correctly so a modifier cannot stick.
- Selection confirmation (e.g. "save changes?" sheet) is detected and the
  protection stands down.
- Requires Accessibility.

Tests: `QuitProtectionRoutingContract`, `QuitProtectionHUDChecks`.

---

## Global shortcuts (Carbon) and system takeover

Not every shortcut needs an event tap. Carbon `RegisterEventHotKey` works
without Accessibility and is used for keep awake, shelf, clipboard, sound output,
switcher defaults, brightness keys, window layout, quick tools and radial menu.

`HotkeyManager` pattern:

- One `InstallEventHandler(GetEventDispatcherTarget())` handler per registrar.
- Hot key identity uses a four-char signature + id; the handler filters both,
  otherwise ids repeat across registrars and one feature hijacks another's key.
- Returning `eventNotHandledErr` lets the dispatcher continue to other handlers.
- Registration failure is surfaced, not silent.
- `SystemShortcutTakeover` claims/releases macOS symbolic hotkeys (e.g. ⌘Tab)
  through SkyLight `CGSSetSymbolicHotKeyEnabled`, with a recovery marker.

`GlobalShortcut` stores `"control+option+command:49"` (modifiers + key code),
validates that a modifier is present (except printable key capture), maps to
Carbon/CG flags, produces key caps, and labels keys according to the current
keyboard layout (`TISCopyCurrentKeyboardInputSource` + `UCKeyTranslate`).

`ShortcutRecordingTap` captures a shortcut for the recorder UI without stealing
it permanently; `ShortcutCapture` handles the field state.

---

## Rust mapping

| Need | Crate / FFI |
|---|---|
| Event taps, event fields | `core-graphics` (`CGEvent`, `CGEventTap`) |
| Run loop | `core-foundation` (`CFRunLoop`) |
| Accessibility | `accessibility`/`accessibility-sys` or own wrapper |
| HID properties | `objc2-io-kit` / `io-kit-sys` + raw IOHID FFI |
| Multitouch | raw `dlopen`/`dlsym` + `#[repr(C)]` touch struct |
| Carbon hotkeys | `objc2-carbon` or direct `RegisterEventHotKey` FFI |
| Keyboard layout | `TISCopyCurrentKeyboardInputSource` + `UCKeyTranslate` via Carbon FFI |
| `hidutil` | `std::process::Command` with timeout/output cap |
| Per-app resolution | `NSWorkspace` + `CGWindowListCopyWindowInfo` |

**Recommended order:** scroll direction → linear → smooth → debounces → focus
follows mouse → mouse acceleration → buttons/navigation → super key → snippets →
quit protection → middle click. Each is independently testable and the first four
share the scroll event model.

**Pitfalls to encode in Rust:**

- Never block the tap callback on a mutex held by the main thread.
- Never post an event without a synthetic tag.
- Never leave a tap disabled-but-installed after the feature is off.
- Never re-arm a tap that was handed back for a session switch.
- Never swallow a key while secure input is active.
- Never assume a window/app lookup is fast; cache and bound it.
