# 04-01 — Windows, Spaces and Dock

Covers: `switcher`, `dockPreview`, `dockClick`, `windowMaximizer`,
`windowLayout`, `autoQuit`, `spacesOrder`.

## Shared foundations

### Four sources of window truth

| Source | Gives | Limits |
|---|---|---|
| `NSWorkspace.runningApplications` | apps, bundle id, name, activation policy, hidden, paths | No window data |
| `CGWindowListCopyWindowInfo(.optionAll)` | window ids, owner pid, bounds, layer, alpha, on-screen, title (with SR) | Missing some fullscreen/other-Space windows; titles require Screen Recording |
| Accessibility (`AXUIElement`) | role, subrole, title, frame, minimized, focused, app's window list, raise/focus | Per-app timeouts; some apps lie or omit windows; can deadlock if queried from the wrong thread |
| Private SkyLight (`CGS*`, `SLS*`) | Space membership, window tags, visible Spaces, windows per Space, move windows between Spaces | Undocumented; probe every symbol with `dlsym` and fall back |

`WindowEnumerator` merges all four. It queries `.optionAll` so minimized and
off-Space windows are included where WindowServer exposes them, then adds an AX
second pass for real app windows by id (fullscreen windows on other Spaces can be
missing from CG). Results are ordered by `WindowUseTracker` (recent use) to match
the system ⌘Tab.

Hard bounds (verified):

- minimum window size 80×60 (filters tooltips/panels);
- maximum 48 windows (thumbnail cache is sized to this);
- AX messaging timeout 0.2 s per call in the enumerator (global default 0.35 s);
- 24 concurrent AX queries, 5 s whole-batch budget;
- own windows are described from `NSApp.windows` metadata, not AX.

### Activation

`WindowActivator` is the shared "bring this exact window forward" routine:

1. Supersede any pending activation for the same pid (generation counter).
2. Unhide the app if hidden. Note: unhiding an app that is not hidden brings all
   its windows forward on macOS 27, so only call it when actually hidden.
3. If the app itself is the target, activate it and optionally open the bundle
   with `NSWorkspace.OpenConfiguration` (`activates=false`).
4. For a window: if it is minimized, deminiaturize via AX. If it lives on a
   hidden Space, hand off to `SpaceHop` (below).
5. Prepare the window (raise, make main/key), activate the app, then repeat the
   focus pass after 0.12 s; fullscreen targets retry at 0.18/0.38/0.68 s.
6. Restore the source app/window afterwards when appropriate, and avoid
   switching the user's desktop back if the source was on another Space.

### Spaces (`SpaceWindowBridge`, `SpaceHop`)

`SpaceWindowBridge` resolves these symbols dynamically from the default global
namespace (private SkyLight):

```
CGSMainConnectionID
CGSGetWindowTags
CGSWindowIsOrderedIn
CGSCopySpacesForWindows
CGSCopyManagedDisplaySpaces
CGSMoveWindowsToManagedSpace
SLSWindowQueryWindows
SLSWindowQueryResultCopyWindows
...iterator advance/id/tags functions
```

If any symbol is missing, the bridge returns nil and callers degrade to plain app
activation — no crash, no broken window list.

`SpaceHop` is a staged activation for a window parked on a non-visible Space:

1. AX raise + cooperative app activation. If the Space becomes visible, done.
2. Otherwise replay the user's own "move a space" shortcut (read from system
   preferences, honor remaps; skip if disabled), one step at a time, verifying
   the Space actually changed after each press.
3. Once visible, run the normal AX focus pass.

Arrival is detected by polling the window server every 50 ms with a 1.2 s
timeout; no fixed sleeps. A newer activation cancels the hop. Cursor warping used
to reach a menu is restored on cancellation.

**Port note:** this is the most fragile area. Put every private symbol behind a
`SpacesBridge` trait with a no-op implementation. Test the public path (CG + AX)
independently. Do not make window switching depend on SkyLight.

---

## Switcher (`switcher`)

Files: `Services/Switcher/` (13 files, 9.8k L), `UI/Switcher/` (3.2k L).

### Session model

- A global event tap takes over the configured shortcut (default ⌘Tab; ⌘` for
  current-app windows; optional ⌥Tab for all windows).
- While the modifier is held, a non-activating `NSPanel` shows:
  - a grid of app/window cards with live previews,
  - an icon row (overflow scrolling),
  - a search field (pin with `S` so typing continues without the modifier),
  - shortcut hints.
- Release commits; Esc or click outside cancels; `W` closes the highlighted
  window (second press confirms if protected), `Q` quits its app (same).
- Middle-click a card closes it; scroll navigates; hover is inert until the
  pointer actually moves.
- The panel joins every Space and fullscreen app.

### Enumeration

`WindowEnumerator.WindowList` contains `items` (filtered for the session scope)
and `sourceItems` (unfiltered context for activation/placement). `SwitcherItem`
carries: id, pid, window id/owner pid, app name, bundle id, title, frame,
isMinimized/isFullscreen/isOnScreen, icon, preview key, last-used rank.

Scope options: all windows, current app, current display, current Space; app
rules hide apps; windowless apps can be shown; simple mode avoids Screen
Recording and live previews (icons only).

### Search

- The panel has a search field; text filters by app name, window title, bundle
  id, and fuzzy subsequence matching.
- `S` pins search; letters otherwise act as commands (W/Q etc.), with a pending
  confirmation for destructive letters.
- Arrow keys / scroll move selection; the icon row reveals the selected icon.
- Recent-use ordering initially; once the user navigates, their selection wins.

### Previews

`WindowPreviewProvider` uses ScreenCaptureKit (`SCScreenshotManager`) with a
bounded cache and a `WindowServerCaptureQueue`; it pauses capture while the panel
is not visible and excludes own windows. Simple mode never captures.

### Failure modes handled

- No Accessibility → no tap, switcher unavailable (app icons only if SR-only?
  simple mode requires AX for the tap, so the feature is off).
- No Screen Recording → icons/titles fallback; previews disabled.
- Secure input enabled → the tap stops taking keys (`SecureInputWatch`).
- Session switch / screen lock / wake → give the tap back, rebuild.
- App termination while open → remove its windows live.
- Fullscreen transitions → retries with generation checks.
- Window closed/renamed during session → prune, don't commit a dead window.

### Port boundary

Pure: item ordering, search scoring, grid/icon-row layout, key routing decisions,
scope filtering, letter-confirmation state. Platform: CG/AX/SkyLight, event tap,
panel, ScreenCaptureKit.

Tests to mirror: `SwitcherModelFeatureTests` (6.9k L), `SwitcherActivationTests`,
`SwitcherAllWindowsTests`, `SwitcherFullscreenScopeTests`,
`SwitcherWindowCloseTests`, `SwitcherAccessibilitySnapshotTests`,
`SwitcherSearchLayoutTests`, `SwitcherScrollTests`.

---

## Dock Preview (`dockPreview`)

Files: `DockPreviewService` (1.8k L) + 4 support files, `UI/Switcher/DockPreviewPanelView`.

- A mouse-move/click tap watches the Dock. On hover over a Dock tile, after a
  configurable delay (default ~0.25 s), it resolves the tile to an app/window set
  and shows a panel above the Dock.
- The panel lists windows across Spaces with thumbnails, titles, close buttons,
  and actions: switch, close, minimize/restore, move to another display, snap.
- Pinned panels: click a pin to keep a panel open; multiple pins are supported.
- Autohide handling: temporarily holds the Dock's autohide so the panel is not
  dismissed while the pointer travels to it; restores the original preference
  exactly.
- Closing a window uses AX; if the app puts up a save sheet, the preview waits.
- Frame restoration: remembers window positions before moving, restores them
  after a temporary peek.
- Drag: dragging a preview can move the real window; a ghost follows the pointer.
- Exclusions: apps and windowless apps; own panels are ignored.
- Availability requires AX + SR; without SR it can still list but not preview.

Key geometry: the panel must not overlap the Dock, flips above/below depending on
Dock position (bottom/left/right), and accounts for multiple displays and menu
bar/notch. `DockPreviewSupport` holds the pure orientation/placement rules.

---

## Dock Click (`dockClick`)

Files: `DockClickService` (1k L) + support.

- Tap classifies clicks on the Dock. Only a click on the **active app's** tile is
  claimed; every other click passes through untouched.
- Configurable actions: minimize all windows, hide the app, cycle windows. A
  repeated click cycles the stored action (e.g. minimize → restore → next
  window).
- Distinguishes a real click from a drag, a right-click, a modifier-click and a
  click on a Dock stack/Trash.
- Uses the Dock's AX hierarchy to map a screen point to a tile; `DockTileResolver`
  handles the Dock's dynamic tile order and separators.
- When the app has no windows, actions degrade to activate/hide.
- `DockClickSupport` holds the repeat-decision state machine (pure).

Edge cases from tests: dragged tile, click during Mission Control, auto-hide Dock,
multiple displays, Stage Manager, click on a minimized window's tile.

---

## Window Maximizer (`windowMaximizer`)

Files: `WindowMaximizer` (0.5k L) + support.

- Replaces the green button behavior (optionally via a tap on the zoom button or
  a shortcut) with "fill the visible frame without creating a new Space".
- Remembers the previous frame per window key and restores on second toggle.
- Excludes apps/windows that cannot be resized (fixed-size dialogs, fullscreen,
  Stage Manager strips).
- Handles multiple displays, menu bar/notch, Dock, and safe areas.
- Uses AX `AXFrame` set with a settle pass; some apps clamp or animate, so it
  re-reads and retries.
- `WindowMaximizerSupport` has the pure target-frame math.

---

## Window Layout (`windowLayout`)

Files: `WindowLayoutService` (3.2k L) + `WindowLayoutSupport` (1.1k L) +
`WindowGestureSupport` (1.1k L) + `WindowStageManagerSupport`.

### Actions

Half/quarter/thirds/sixths, center, maximize, move to next/previous display,
restore previous frame, cycle sizes, grow/shrink. Each action has:
- a global shortcut (Carbon hotkey, default ⌃⌥ arrows/U/I/J/K etc.),
- optional panel buttons,
- optional edge snap zones,
- optional modifier-drag gesture.

### Geometry

`WindowLayoutSupport` computes target frames from:
- visible frame of the target display (excludes menu bar, Dock, notch safe area),
- optional gaps/margins (per-side, per-display),
- current window frame for "repeat" actions,
- multi-display coordinate space (AppKit bottom-left origin; CG top-left),
- Stage Manager / fullscreen constraints.

It also has `WindowLayoutHistory` (per-window undo stack) and a window key
(pid + window id + title?) to survive re-enumeration.

### Directional modifier gesture

Hold a configured modifier and press an arrow (or move the pointer) to place the
window; a HUD shows the target. A session starts only after a deliberate gesture,
so the tap does not do AX work on every event. Release commits; Esc cancels.

### Edge snap

- Drag a window to a screen edge/corner; after the window visibly follows the
  pointer to the top of the screen, a preview appears.
- Zones are configurable (halves, quarters, thirds; per edge).
- Disabled zones list; ignored apps list.
- The tap changes the event only after the same window has followed the pointer,
  avoiding accidental snaps.
- Release applies the frame; a cancel restores the original.

### Gesture (modifier-drag)

- Hold a modifier and drag anywhere in a window to move it; release over a zone
  to snap.
- Distinguishes window drag from text selection/other drags by hit-testing the
  title bar / AX role.
- Assistive mode: if the app doesn't respond to AX moves, fall back to synthetic
  drag events.

### Ignored apps and Stage Manager

- Per-feature app exclusion list (`WindowLayoutIgnoredApps`).
- Stage Manager: detects strip windows, avoids treating them as targets, and
  handles a window being moved into the strip.
- Fullscreen windows are not resized; the action may first exit fullscreen or
  refuse.

### Failure handling

AX frame writes can fail or be clamped. The service re-reads the frame, retries a
bounded number of times, and prunes history for dead windows. It never loops
forever. `WindowLayoutResult` reports success/failure/unavailable.

Tests: `WindowLayoutFeatureTests` (4.5k L), `WindowEdgeSnapRuntimeTests` (1.9k L),
`WindowDirectionalModifierRuntimeTests`, `WindowGestureApplyRuntimeTests`,
`WindowFocusHistoryTests`, `WindowStageManagerTests`.

---

## Auto Quit (`autoQuit`)

Files: `AutoQuitService` (1k L) + support.

- Watches every regular app's AX windows (`AXObserver` for created/destroyed/
  minimized, plus a refresh on activation).
- An app is quit only if:
  - it had at least one standard window before,
  - it now has zero standard windows,
  - it shows nothing else on screen (no panels, sheets, dialogs, menu bar extras),
  - it is not in the exception list (bundle id or executable path),
  - it is not a Dock app/agent that legitimately runs windowless.
- Quit is a normal `terminate()`, so unsaved-changes dialogs still appear.
- Close-request monitoring distinguishes a user clicking the red button from a
  programmatic close, so an app that closes its last window for an internal reason
  is not quit accidentally.
- Guest/helper apps: some windows are owned by generated helper bundles; the
  support code maps them back to the host app to honor exceptions.
- No Accessibility → feature off.

Tests: `QuitAppsRuntimeTests`, `AutoQuit` behavior in `RepositoryFeatureTests`.

---

## Spaces Order (`spacesOrder`)

Files: `SpacesOrderHold` (0.6k L).

Problem: macOS reorders Spaces by most-recent use unless
`com.apple.dock mru-spaces` is false. Toggling that preference requires restarting
Dock (disruptive).

Implementation:
- Reads/writes the Dock preference `mru-spaces`.
- Keeps a journal of the previous state and a marker so a crash does not leave
  the Dock in a modified state.
- Applies by writing the preference and restarting Dock (or asking it to reload),
  with recovery on launch/quit.
- The feature is opt-in and idle; it changes a system-wide behavior, so it is
  conservative and restores on uninstall/quit.

**Port note:** this is a good example of "system mutation with a recovery
journal". The Rust version should use `CFPreferences`/`defaults` and a
`launchctl kickstart -k system/com.apple.Dock` (or the documented `killall Dock`)
with the same journal.

---

## Rust mapping for this domain

| Need | Crate / FFI |
|---|---|
| Running apps, activation, workspace | `objc2-app-kit` (`NSWorkspace`, `NSRunningApplication`), `objc2-foundation` |
| Window list | `core-graphics` (`CGWindowListCopyWindowInfo`) |
| Accessibility | `accessibility` / `accessibility-sys`, or own `AXUIElement` wrapper via `core-foundation` |
| Private Space info | raw `dlsym` via `libc`/`objc2` + `core-foundation` CF types |
| Event tap | `core-graphics` `CGEventTap` + own CFRunLoop thread |
| Panels / previews | `objc2-app-kit` (`NSPanel`, `NSView`), `screencapturekit` for thumbnails |
| Shortcuts | `global-hotkey` (Carbon) or direct Carbon FFI |

**Order:** public CG+AX first (window layout, auto quit, maximize), then switcher
with icons, then ScreenCaptureKit previews, then SkyLight Space support, then Dock
Preview (depends on all of the above).

**Do not** build the switcher on the main run loop. Upstream explicitly moved it
to a dedicated tap thread because a keyDown tap blocks every keystroke in the
login session until the callback returns.
