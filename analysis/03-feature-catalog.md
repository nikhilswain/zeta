# 03 — Feature catalog (79 features)

Source of truth: `Sources/Vorssaint/Core/FeatureCatalog.swift`,
`Core/FeaturePresets.swift`, `App/FeatureRuntime.swift`,
`docs/PERMISSIONS.md`.

## Abbreviations

**Permissions** — `AX` Accessibility · `SR` Screen Recording · `FDA` Full Disk
Access · `FF` Files & Folders · `N` Notifications · `AF` Automation→Finder ·
`AP` Automation→Playback · `AC` System Audio Capture · `Mic` Microphone ·
`Cam` Camera · `Cal` Calendars · `AM` App Management · `—` none.

**Default** — `●` installed by default on a Mac that never chose; `○` opt-in.
An update preserves an existing availability choice; a clean install starts from
the Essential preset instead (see below).

**Energy** — what stays alive while the feature is on:
`idle` (nothing at rest) · `mouse` (mouse event tap) · `kbd` (keyboard tap) ·
`inputs` (both / multiple) · `periodic` (timer or log watcher) · `dyn` (depends on
sub-options). Verified from `FeatureEnergyProfile`.

## Hub presets

| Preset | Installs | Also enables |
|---|---|---|
| `essential` | mixer, keep awake, CPU/GPU/memory/network/disk/power | — |
| `windows` | switcher, window layout, Dock preview, Dock click, window maximizer | switcher, dock preview, dock-click minimize, maximize |
| `battery` | CPU, memory, power | — |

A clean install (no onboarding, step 0) starts from **Essential** before any
service binding runs. Applying a preset uninstalls everything else but keeps all
settings; reinstalling restores them.

## Rules that apply to every feature

1. **Availability is above the feature's own switches.** Uninstalled → no UI, no
   service, no observers/taps/timers, no instantiation at next launch.
2. **First install turns on the feature's primary control only if it was never
   saved before.** A deliberate "off" survives uninstall/reinstall.
3. **Uninstall mid-session stops work immediately**; an already-created
   singleton is only unloaded at the next launch.
4. **New features ship opt-in** (`installedByDefault == false`) unless deliberately
   placed in the default list. Splitting a feature requires a migration that
   copies the parent's availability.
5. **Hardware-gated features** (currently fan control) never install on a Mac
   that cannot run them, but an existing install is never revoked.
6. **Beta** flags: fan control, kill process.

---

## Windows and Dock (`windowsDock`)

| Feature | Default | Permissions | Energy | What it does / owner |
|---|:--:|---|---|---|
| `switcher` | ● | AX, SR | inputs | App/window switcher: live previews, search, display filter, simple mode without SR. Owns a CGEvent tap, AX window enumeration, SkyLight Space hops, native ⌘Tab suppression. `Services/Switcher/*` (13 files, 9.8k L), `UI/Switcher/*` |
| `dockPreview` | ● | AX, SR | mouse | Hover a Dock icon → panel of that app's windows across Spaces; switch/close/move/snap. Dock hit-testing, autohide hold, pinned panels. `DockPreviewService` (1.8k L) |
| `dockClick` | ● | AX | mouse | Clicking the active app's Dock icon minimizes/hides/cycles its windows; normal behavior for other clicks. `DockClickService` |
| `windowMaximizer` | ● | AX | mouse | Green button / shortcut fills the screen without creating a Space; remembers and restores frames. `WindowMaximizer` |
| `windowLayout` | ● | AX | dyn | Snap layouts, move between displays, restore history, shortcuts, edge snap, modifier-drag gestures. Pure geometry in `WindowLayoutSupport`; platform in `WindowLayoutService` (3.1k L) |
| `autoQuit` | ● | AX | inputs | Quit an app when its last standard window closes; exceptions, dock apps, unsaved-change dialogs preserved. `AutoQuitService` |
| `spacesOrder` | ○ | — | idle | Re-applies the user's fixed Spaces order after macOS rearranges by recent use; journal + recovery. Uses Dock `mru-spaces` preference and restarts Dock. `SpacesOrderHold` |

**Port note:** the switcher/Dock/Spaces trio is the deepest private-API area
(SkyLight `CGS*`/`SLS*`). Build them after the public-API features and keep a
"no private symbols" fallback path.

## Mouse and keyboard (`mouseKeyboard`)

| Feature | Default | Permissions | Energy | What it does / owner |
|---|:--:|---|---|---|
| `scrollInverter` | ● | AX | mouse | Invert vertical/horizontal mouse wheel independently; per-app exceptions. `ScrollInverter` + `ScrollWheelSupport` |
| `scrollHorizontal` | ○ | AX | mouse | Turn vertical wheel into horizontal while holding a chosen modifier. `ScrollInverter` |
| `scrollZoom` | ○ | AX | mouse | Modifier + wheel ⇒ zoom; posts synthetic pinch/scroll. `ScrollInverter` |
| `linearScroll` | ○ | AX | mouse | Every notch scrolls the same number of lines, regardless of wheel speed. `ScrollInverter` |
| `smoothScroll` | ● | AX | mouse | Pixel glide with speed/response/coast; consumes the wheel and posts animated frames with synthetic tag. `SmoothScrollService` |
| `focusFollowsMouse` | ○ | AX | mouse | Raise/focus the window under the pointer after a delay; exceptions; waits for pointer stop option. `FocusFollowsMouseService` |
| `mouseAcceleration` | ● | — | idle | Sets per-device `HIDMouseAcceleration = -1` for mice (not trackpads); journal restores previous values, crash recovery. `MouseAccelerationService/Recovery` |
| `mouseNavigation` | ● | AX | mouse | Back/Forward side buttons → the app's Back/Forward menu command or ⌘[ / ⌘]; web-handler detection. `MouseNavigationService` |
| `mouseButtonShortcuts` | ● | AX | mouse | Map extra buttons/side wheels to key shortcuts, or hold-drag for Spaces/Mission Control. `MouseButtonShortcutService` |
| `middleClick` | ● | AX | mouse | Three-finger physical click (or opt-in tap) → middle click; MultitouchSupport private framework; also opens radial menu on four-finger tap. `MiddleClickService` |
| `mouseClickDebounce` | ● | AX | mouse | Drops a complete accidental click right after a healthy one; never delays normal down/up. `MouseClickDebounceService` |
| `keyboardDebounce` | ● | AX | kbd | Suppresses duplicate key-downs inside a short window; auto-repeat untouched. `KeyboardDebounceService` |
| `textSnippets` | ● | AX | inputs | Trigger → expansion with `{{date}}`, `{{time}}`, `{{datetime}}`, `{{clipboard}}`; searchable library. `TextSnippetService` + `SnippetLibraryService` |
| `superKey` | ● | AX | inputs | Caps Lock/right modifier becomes a Super key; remaps source to F18 via HID, tap adds modifiers, separate tap action, exceptions. `SuperKeyService` |
| `quitWindowProtection` | ● | AX | kbd | Hold/double-press/extra modifier required for ⌘Q/⌘W, per app; HUD progress. `QuitProtectionService` |

**Port note:** all of these depend on a correct, low-latency event-tap thread and
on **not** fighting each other. Preserve the ordering and synthetic-event tag
conventions before adding features.

## Clipboard, files and links (`clipboardFiles`)

| Feature | Default | Permissions | Energy | What it does / owner |
|---|:--:|---|---|---|
| `clipboardHistory` | ● | — | periodic | Opt-in history of text/image/files, search, pins, preview, quick panel, batch paste; excludes confidential pasteboard types; optional sensitive-text guessing; auto-clear. `ClipboardHistoryService` (1.9k L) + `ClipboardAutoClearService` |
| `pastePlain` | ● | AX | idle | Paste without formatting, then restore the original clipboard. `PastePlainService` |
| `finderCutPaste` | ● | AX, AF | kbd | ⌘X marks Finder selection, ⌘V moves it; text editing untouched; image copy → PNG. `FinderCutPaste` |
| `finderRename` | ● | AX | kbd | One key combo → Finder's native Rename. `FinderRenameService` |
| `shelf` | ● | — | mouse | Floating file/text/link shelf, summoned at cursor or by mouse shake; persists payloads; drag out to any app. `ShelfService` (2.8k L) |
| `urlCleaner` | ● | — | periodic | Strips tracking parameters from links, manually or automatically; metadata preview. `URLCleanerService` |
| `diskImageInstaller` | ○ | AM | idle | Detects a mounted DMG, offers to install the app and eject, optional download cleanup. `DiskImageInstallerService` |

## Sound (`sound`)

| Feature | Default | Permissions | Energy | What it does / owner |
|---|:--:|---|---|---|
| `mixer` | ● | AC, AX | dyn | Per-app volume 0–200%, mute, boost, per-app output routing, AirPlay, input volume; CoreAudio process taps + aggregate devices. `AppVolumeMixer` (3.8k L) + `MixerRoutingSupport` + `MixerRender` + `BoostLimiter` |
| `soundOutputSwitcher` | ● | — | idle | Global shortcut to switch output devices; lower volume when headphones disconnect. `SoundOutputSwitcher` + mixer device observers |
| `audioPriority` | ○ | — | idle | Ordered priority lists for output/input devices; auto-switch when a preferred device appears. `AudioPriorityService` + `AudioInputDeviceManager` |
| `micMute` | ● | — | idle | Preferred input, input level, mute/volume controls via hardware or CoreAudio; indicator is not a privacy lock. `MicMuteService` |
| `musicBlock` | ● | AX | kbd | Prevents unwanted Music launches after playback-button presses; optional replacement app. `MusicLaunchBlocker` |

**Port note:** audio process taps require macOS 14.4+ and the System Audio
Recording grant. The mixer is the largest single non-UI service; treat it as its
own project.

## Energy and display (`energyDisplay`)

| Feature | Default | Permissions | Energy | What it does / owner |
|---|:--:|---|---|---|
| `keepAwake` | ● | AX | idle | Timed/indefinite keep-awake via IOKit power assertions; closed-lid mode via `pmset disablesleep` (+ one-time sudoers rule); battery limit, external display/power/running-app automations, screen-lock pause, mouse jiggle, dim on lid close. `KeepAwakeManager` (1.3k L) |
| `brightness` | ● | AX | dyn | Per-display brightness: native, DDC/CI for external monitors, gamma fallback, software dimming below minimum, keyboard keys/OSD, half/quarter steps, restore after crash/quit. `BrightnessService` (3.0k L) + `BrightnessSupport` |
| `extraBrightness` | ● | — | periodic | Uses XDR/HDR headroom to exceed the normal max on supported MacBook Pro displays. `ExtraBrightnessService` |
| `bluetoothSleep` | ● | — | idle | Turns Bluetooth off during sleep, restores only if Vorssaint turned it off; state persisted across shutdown. `BluetoothSleepService` |

## Tools (`tools`)

| Feature | Default | Permissions | Energy | What it does / owner |
|---|:--:|---|---|---|
| `quickLauncher` | ● | — | idle | Floating palette of favorite tools/files/apps. `QuickLauncherService` |
| `quickToggles` | ● | AF | idle | Appearance, hide desktop icons, eject disks, empty Trash, lock screen, etc. `QuickTogglesService` |
| `quitApps` | ○ | — | idle | List all open apps, quit one/all/all but front. `QuickTogglesService` + `QuitAppsPanelController` |
| `colorPicker` | ● | SR | idle | Magnified screen color picker → HEX/RGB/HSL/SwiftUI, keyboard control. `ColorSamplerService` + `ScreenCaptureService` |
| `screenOCR` | ● | SR | idle | Offline text recognition of a screen area or QR code. `ScreenTextService` + Vision |
| `cleaningMode` | ● | AX | idle | Locks keyboard via HID tap while cleaning; unlock with Escape ×5 or on-screen button; mouse stays usable. `CleaningModeManager` |
| `mediaTools` | ● | — | idle | Compress/edit video, batch-convert images, watermark, GIF, extract text — all local. `MediaService` + `MediaVideoTargetEncoder` |
| `cleaner` | ● | FDA, FF, N | idle | Scans caches/logs/leftovers/Trash/forgotten screenshots; review every path; move to Trash; schedule; WhatsApp download organizer. `JunkCleaner` + `CleanerScheduler` + `WhatsApp*` |
| `uninstaller` | ● | FDA, AF | idle | Finds app leftovers (caches, prefs, logs, containers, plugins), review + Trash; Homebrew delegation. `AppUninstaller` (1.1k L) + `UninstallerSupport` |
| `homebrew` | ● | AM | idle | Search/install/uninstall formulae & casks, updates, dependency graph, streaming progress, terminal fallback. `HomebrewManager` + `HomebrewSupport` |
| `appUpdates` | ● | N, AM | periodic | Unifies App Store, Homebrew and developer feeds; installs managed updates or opens the app's updater. `AppUpdatesService` |
| `screenshot` | ● | SR | idle | Area/window/screen/scrolling capture; annotate/crop/redact/backdrop/watermark; pin, share, expiring link. `ScreenshotService` + 8 files (~9k L), `UI/Screenshot` (~3.2k L) |
| `cameraPreview` | ● | Cam | idle | Floating mirror or island camera preview; stops on close/lock/feature off. `CameraPreviewService` |
| `radialMenu` | ● | AX | dyn | Configurable wheel of apps/files/shortcuts/tools around the pointer; profiles, submenus, mouse/trackpad triggers, Now Playing integration. `RadialMenuService` + `RadialMenuSupport` |
| `scratchpad` | ● | — | idle | Autosaved tabbed notes, Markdown preview, export, floating window or island. `ScratchpadService` + `ScratchpadStore` |
| `commandBar` | ● | AX | idle | One field to search/run apps, windows, files, clipboard, snippets, menus; math, units, emoji, scripts. `CommandBarService` (3.7k L) + 20 files |
| `screenRecorder` | ● | SR, AX, AC, Mic | idle | Area/window/display recording, system + mic tracks, trim/cut/zoom/blur, GIF/MP4 export, expiring link. 32 files (~11k L), `UI/Recorder` |
| `wallpaper` | ○ | — | idle | Apple stills + bookmarked own images; apply all; exclude/filter; thumbnail cache. `WallpaperService` |
| `killProcess` | ○ | — | idle | Live process list with kill/force-kill/kill-tree/restart, grouping by responsible app. `KillProcessService` |
| `portManager` | ○ | — | idle | Processes listening on ports; stop them (via Kill Process). `PortManagerService` |

## Dynamic Island (`dynamicIsland`)

The island is one feature plus twelve extensions. Extensions do nothing without
the island; uninstalling it offers to take them along. First install includes all
extensions except mascot and agents (separate choices).

| Feature | Default | Permissions | Energy | What it does / owner |
|---|:--:|---|---|---|
| `notch` | ● | AX, AP | periodic | The Dynamic Island panel: music, notifications, calendar, timers, downloads, controls, files, clipboard, camera, system stats, quick access; custom NSPanel/geometry/animation. `NotchService` (5.2k L) + `NotchWindowHost` (1.8k L) + 50 files |
| `notchCalendar` | ● | Cal | periodic | Upcoming events/month view. `NotchCalendarService` |
| `notchNotifications` | ● | AX | idle | Mirrors visible notification banners, can open the original action/hide banner. `NotchNotificationService` + `NotchNotificationReader` |
| `notchGestures` | ● | — | idle | Hover/scroll/click gestures on the island; no global input permission. `NotchGestureSupport` |
| `notchTimer` | ● | — | idle | Countdown timers and alarms. `NotchTimerService` |
| `notchAccessories` | ● | — | periodic | Bluetooth accessory battery/connection alerts. `NotchAccessoryService` + `NotchAccessoryConnectionMonitor` |
| `notchLyrics` | ● | — | periodic | Synced lyrics, local import, optional LRCLIB/MusicBrainz lookup. `NotchLyricsService/Support` (940 L) |
| `notchQueue` | ● | — | idle | Upcoming playback queue from the local player. `NotchMusicService` + `NotchQueueSupport` |
| `notchLiveEqualizer` | ● | AC | periodic | Live audio bars from the player's output; asks for audio capture on first song, stays off until enabled. `NotchAudioLevelService` |
| `notchDownloads` | ● | FF | idle | Watches a chosen Downloads folder (security-scoped bookmark), shows progress. `NotchDownloadService/Observer` |
| `notchAgents` | ● | — | periodic | Claude Code/Codex/OpenCode/Copilot usage: plan limits, tokens, API value, models, projects, live work; local logs + optional price list. 18 files (5.8k L) |
| `notchWatch` | ● | SR, N | idle | Watches a chosen screen area and alerts on change. `NotchWatchService` |
| `notchMascot` | ○ | — | periodic | Animated companion that reacts to island activity. `NotchMascotSupport` + `UI/Notch/NotchMascotView` |

## Monitor (`monitor`)

One feature per metric family. Temperatures live with their parent metric
(CPU temp with CPU, battery temp with power).

| Feature | Default | Permissions | Energy | What it does / owner |
|---|:--:|---|---|---|
| `monitorCPU` | ● | N | periodic | CPU usage, per-core matrix, load, temperature, energy-hungry apps. `SystemMonitor` + `CPUCoreSampler` + `ProcessUsageService` |
| `monitorGPU` | ● | — | periodic | GPU utilization/ANE via IOKit. `SystemMonitor` |
| `monitorMemory` | ● | N | periodic | Memory pressure, wired/compressed/swap, per-app memory. `SystemMonitor` + VM stats shim |
| `monitorNetwork` | ● | — | periodic | Live up/down rates, session totals, local IP, speed test. `NetworkSampler` + `NetworkAddressService` + `SpeedTest` |
| `monitorDisk` | ● | N | periodic | Capacity, activity, per-volume metadata, health warnings. `DiskSampler` + `DiskProtectionService` |
| `monitorPower` | ● | N | periodic | Battery health/time/power draw, adapter, battery temperature, alerts. `PowerSampler` + `MaxCapacityProbe` |
| `connectedDevices` | ● | — | periodic | USB/Bluetooth peripherals and battery levels. `USBDeviceSampler` + `PeripheralBatterySampler` |
| `fanControl` | ○ (beta) | — | idle | Manual fan speeds or temperature curves; live RPM; root XPC helper with watchdog/recovery. `FanControlService` + `FanControlHardware` + `FanControlHelper` |

## Feature-specific permissions and dynamic rules

The static `permissions` list is only "what the feature can use". The live
portal uses `AppFeature.activeFeatures(using:)`, which adds rules such as:

- switcher: no Screen Recording in `switcherSimpleMode`;
- notch: Accessibility only if volume/keyboard-light/clipboard modules are on,
  and Playback automation only if the music module is visible;
- notchWatch/notchNotifications/notchDownloads/notchCalendar/notchLiveEqualizer:
  only while the island itself is available/enabled and the module is not hidden;
- keepAwake: Accessibility only for mouse jiggle;
- mixer: Accessibility only for precise volume roller;
- brightness: Accessibility only for brightness keys/OSD/non-standard step;
- monitor alerts: Notifications only while the specific alert is on;
- screenRecorder: audio/mic only when those tracks are enabled;
- radial menu: Accessibility only if a profile needs key/media actions or a
  mouse trigger is configured;
- cleaner: Files & Folders only for WhatsApp downloads; Notifications only for a
  schedule/WhatsApp notification;
- appUpdates: Notifications only while a schedule + notify are on.

This logic is testable pure code in the upstream. Port it as a function
`active_features(permission, settings) -> Vec<Feature>` with a settings trait.

## Hardware gating and beta

- `fanControl`: `FanControlHardware.hasControllableFan`; without it the hub shows
  "no fans" and refuses install, but an existing install is never revoked.
- `killProcess` and `fanControl` show a beta badge.
- `FanControlService` has a separate recovery path even when the feature was
  uninstalled mid-session (`fanControlRecoveryNeeded` / helper version keys).

## "Never switched on" nudge

The hub can offer to uninstall features that were installed but never turned on.
Candidate list (verified): dockPreview, dockClick, windowMaximizer, autoQuit,
scrollInverter, linearScroll, focusFollowsMouse, mouseAcceleration,
mouseNavigation, mouseButtonShortcuts, middleClick, keyboardDebounce,
mouseClickDebounce, superKey, finderCutPaste.

It excludes features other features depend on (island, shelf, radial menu,
switcher/snippets feeding the command bar), and treats a saved-but-off switch as
"used" unless it is the migration-saved horizontal-scroll key.
