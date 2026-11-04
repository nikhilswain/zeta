# 04-04 — Energy, display and fans

Covers: `keepAwake`, `brightness`, `extraBrightness`, `bluetoothSleep`,
`fanControl`.

These features mutate state that outlives the process (sleep, display
brightness, Bluetooth, fan speed). Every one needs a **restore journal** and a
launch-time recovery path.

---

## Keep awake (`keepAwake`)

Files: `KeepAwakeManager` (1.3k L) + `KeepAwakeAutomationSupport`,
`KeepAwakeSupport`; UI `UI/MenuPanel` keep-awake card + `UI/KeepAwake*`.

### Core mechanism

- IOKit power assertions:
  - system assertion (`kIOPMAssertionTypeNoIdleSleep` / `PreventUserIdleSystemSleep`),
  - display assertion (`PreventUserIdleDisplaySleep`), optional "allow display
    sleep".
- `IOPMAssertionCreateWithName` → `IOPMAssertionID`; release on end/quit.
  Assertions are owned per process, so a crash releases them automatically — a
  good property to preserve.
- Session state: active, end date (nil = indefinite), trigger (manual/automation),
  preset minutes, running apps, active automation conditions.
- Timer ends the session at `endDate`; battery watchdog ends it below a limit.
- Recover on launch: if a previous session was left active, either resume it or
  clean up; never leave a phantom timer.

### Closed-lid mode

`pmset disablesleep 1` keeps the Mac awake with the lid shut. It needs root.

- Preferred path: a **one-time** `sudoers` rule restricted to exactly
  `pmset disablesleep 0/1` (`/etc/sudoers.d/vorssaint-clamshell`, legacy names
  migrated), so later toggles need no password.
- Without the rule: an administrator prompt via AppleScript
  (`do shell script … with administrator privileges`), serialized so two prompts
  never stack.
- A persistent marker (`vorssDisabledSleep`) records that Vorssaint changed the
  setting, so quit/crash recovery can restore it and never leaves sleep disabled.
- `clamshellPreferred` applies closed-lid mode to every session; `dimScreenOnLidClose`
  captures the built-in display brightness, sets it to zero while the lid is
  closed, and restores it on open.
- Lid state is observed through IOKit notifications; a closed lid already at
  session start is handled (`sleepIfLidAlreadyClosed`).
- Passwordless status is re-checked after settings changes and at launch.

### Automations

A session can be conditional rather than timed:

- external display connected/disconnected,
- connected to power / on battery,
- selected apps running,
- all vs. any condition (`keepAwakeAutomationRequireAll`).
- `KeepAwakeAutomationCondition` + `currentEnabledAutomationConditions` are pure
  and testable.
- Automation starts/stops the session as conditions change; a manual session is
  not stomped by automation unless configured.
- Screen lock pauses the session (optional), preserving the remaining time;
  unlock resumes. Session pause/resume is generation-guarded.

### Battery protection

- `batteryLimit` percent (0 = never); a timer watches `IOPSCopyPowerSourcesInfo`.
- Below the limit, end the session with reason `.battery` and post a
  notification.
- Low-power mode / thermal state may also end a session (fan/thermal interplay).
- The watchdog exists only while a session is active.

### Mouse jiggle

- Optional: move the pointer by a tiny amount every N minutes to defeat
  idle-based detectors (some apps ignore power assertions).
- Saves the original pointer position and returns it; a pending return is
  cancelled on user movement.
- Requires Accessibility only for this sub-option.

### Misc

- Right-click the menu bar icon can toggle keep awake (optional).
- Countdown title in the menu bar; tooltip shows end time (cached formatter).
- Start at login option (`keepAwakeAutoStart`).
- Start from last pick / default duration (0 = indefinite).
- Sessions are restored after system teardown/wake where appropriate.

Tests: `KeepAwakeCatalogTests`, `KeepAwakeClamshellTests`,
`KeepAwakeDimmingTests`, `KeepAwakeLidSleepTests`,
`KeepAwakeTimerHandoffTests`, `MenuBarBatteryWarningTests`.

---

## Brightness (`brightness`)

Files: `BrightnessService` (3.0k L), `BrightnessSupport` (0.8k L),
`BrightnessOSD`, `LidDisplayDimmer`; UI `UI/MenuPanel/BrightnessSection`.

### Routes per display

`BrightnessDisplay` chooses one of:

1. **Native** — built-in display / Apple display via
   `DisplayServices`/`IODisplay` brightness.
2. **DDC/CI** — external monitors over the display's I2C channel. Packets:
   - VCP code `0x10` (luminance), chip address `0x37`, data address `0x51`;
   - 11-byte reply, retries 4, write cycles 2;
   - pacing: 10 ms write pause, 50 ms read pause, 20 ms retry pause, and at least
     50 ms between whole commands (monitors drop signal if hammered);
   - write-only monitors are cached as such and the slider remembers the value
     for the session.
3. **Gamma / software dimming** — for connections without DDC (HDMI adapters,
   TVs): modify the display transfer table (gamma) to darken the picture.
   - Capture the unmodified gamma baseline per display; restore on quit/feature
     off.
   - Optional "extended dimming" below the monitor's minimum, at the cost of
     contrast; `setExtendedDimmingPreferred`.
   - Fallback to gamma if native/DDC is unavailable.

### Slider and keys

- One slider per display; the island's slider can follow the focused display.
- Keyboard brightness keys are intercepted by a tap when the feature uses
  half/quarter steps or the OSD; otherwise the native keys are left alone.
- `BrightnessOSD` draws a HUD; it does not activate the app.
- Keyboard backlight is a separate control (private `KeyboardLightBridge`,
  IOHID/IOKit); on/off restores the last non-zero level, steps 1/16.
- `BrightnessSupport.KeyStep` (standard/half/quarter) is sanitized and tested.
- Headless display restoration: if a display was turned off by the app, restore
  it at launch/quit even with no UI.

### Persistence/recovery

- A journal of displays the app turned off, pending writes, gamma baselines and
  DDC write-only paths.
- Pending slider writes are coalesced (`PendingWrite`, `drainPendingLevels`), so
  a drag doesn't flood I2C.
- `performHeadlessDisplayRestoration` and `restoreDisplaysLeftOff` run at launch.
- `restoreDisplaysBeforeTermination` runs at quit.
- `suspendInputTaps` before resetting permissions so a revoked grant can't leave
  a live tap.

### Extra brightness (`extraBrightness`)

- Uses the XDR/HDR headroom on supported MacBook Pro displays to exceed the
  normal max.
- Different from gamma dimming: it raises the panel's peak luminance, with a
  fallback/no-op on unsupported hardware.
- `ExtraBrightnessService` (0.5k L) + support; idle/periodic.
- Restores normal brightness on stop/quit and when the display changes.

Tests: `BrightnessStepTests`, `BrightnessKeyRoutingTests`,
`DisplayRestorationTests` (a large 2.7k-line file), `SoftwareDimmingRouteTests`,
`Display`-related tests in `Screenshot`/`RepositoryFeatureTests`.

---

## Bluetooth on sleep (`bluetoothSleep`)

Files: `BluetoothSleepService` (0.1k L) + support.

- On sleep, turn Bluetooth off so a closed laptop in a bag does not grab the
  user's headphones.
- Remember the pre-sleep state **persistently**, not in memory: a Mac shut down
  while asleep must still restore Bluetooth on the next launch.
- Restore only if Vorssaint turned it off. Bluetooth already off is never turned
  on.
- Uses `IOBluetoothPreferenceSetControllerPowerState` (private-ish) or
  `blueutil`-style APIs; no Bluetooth permission needed for the power state on
  supported macOS.
- Observers exist only while the feature is on.
- Fails quietly if the OS refuses; never toggles Bluetooth in a loop.

Tests: `BluetoothSleep` support rules (in `RepositoryFeatureTests`).

---

## Fan control (`fanControl`) — beta, hardware-gated

Files: `FanControlService` (0.7k L), `FanControlHardware` (0.4k L),
`FanControlSupport` (0.5k L), `FanControlXPC`, `FanControlHelper` (0.6k L),
`SMCClient` (0.2k L), `TemperatureSensorSelector`.

### SMC transport

- `IOServiceGetMatchingService("AppleSMC")` → `IOServiceOpen`.
- Fixed `SMCParamStruct` ABI:
  - selector 2 (`handleYPCEvent`), commands read `5`, write `6`, key-from-index
    `8`, key-info `9`;
  - enumerate keys by index, filter names, read size/type;
  - values are decoded from the key's native type (`flt `, `fpe2`, `sp78`, …)
    by `SMCValueCodec`; writes only in the key's reported type/size.
- Reads: CPU/GPU temps, fan RPM, fan min/max/target, manual mode flags.
- Writes: fan target RPM / manual mode. **Only** for keys the hardware exposes.

### Privileged helper

Because SMC writes need root:

- `FanControlHelper` is a root LaunchDaemon with a Mach service
  (`com.vorssaint.utils.fan-control`), launched on demand.
- XPC protocol (JSON in `Data`):
  `status`, `startMaximumCooling`, `applyConfiguration`, `heartbeat`,
  `restoreAutomatic`.
- The listener enforces a code-signing requirement:
  release: `anchor apple generic and certificate leaf[subject.OU] = <teamID> and
  identifier <appBundleID>`;
  dev: leaf certificate SHA-1.
- Ownership:
  - `flock` on `/var/run/vorssaint-fan-control.lock`;
  - root-owned marker `/var/run/vorssaint-fan-control.active` (0600, one link)
    written before touching fans;
  - one owner session at a time; a second app gets `alreadyControlled`.
- Watchdog (1 s):
  - heartbeat age (app died) → restore;
  - end time (max 900 s session) → restore;
  - verification failures (RPM not following target) → restore;
  - temperature read failures → restore;
  - thermal state critical → restore;
  - hardware change → restore.
- Recovery on launch: if the marker exists, assume a previous crash may have
  left manual control and restore automatic before anything else.
- `scheduleExitIfIdle`: the helper exits after 1 s with no connections and no
  active cooling.
- The helper refuses to run as non-root and ignores SIGTERM/SIGINT except to
  restore and exit.

### App side

`FanControlService`:
- checks `FanControlHardware.hasControllableFan` before offering install;
- installs/repairs the helper (SMAppService/launchd registration) and stores a
  helper version hash;
- sends configuration (manual level or curve), heartbeats while active, and
  restores on quit;
- curve mode: `FanControlCurve` points (temperature → level), evaluated in the
  helper (it has direct temperature reads) with hysteresis;
- `FanControlPolicy` validates levels/curves and defines restore reasons;
- a local probe can read fans without the helper for UI display;
- recovery keys (`fanControlRecoveryNeeded`, helper version) survive uninstall so
  a leftover manual state is always cleaned up.

**Port note:** this is the single most dangerous feature. Port it last among the
system features, keep the same lock/marker/watchdog design, and test on real
hardware with a way to force-restore automatic control. Never ship a build that
can leave fans at 0 RPM.

---

## Rust mapping

| Need | Crate / FFI |
|---|---|
| Power assertions | `io-kit-sys` + `IOPMAssertionCreateWithName` FFI, or `objc2-io-kit` |
| Power sources / battery | `io-kit-sys` (`IOPSCopyPowerSourcesInfo`) |
| `pmset` / sudoers | `std::process::Command`, `std::fs` with root helper |
| Lid state | IOKit notifications (`IONotificationPort`) |
| Display brightness | private `DisplayServices`/`IODisplay` FFI; DDC over IOKit I2C; `core-graphics` for gamma |
| Keyboard backlight | `IOHIDServiceClient` / private `KeyboardLightBridge` equivalent |
| SMC | raw IOKit + `#[repr(C)] SMCParamStruct` |
| XPC helper | `objc2-foundation` `NSXPCConnection` + a small Rust/CDylib helper; or `xpc-connection` (old) / raw libxpc |
| LaunchDaemon | `SMAppService.daemon` (`objc2-service-management`) + signed helper |
| Bluetooth power | `IOBluetoothPreferenceSetControllerPowerState` FFI |

**Safety requirements for the port:**

- Journal every system mutation before doing it; restore on launch if the journal
  is present.
- One owner for fan control; never bypass the lock/marker.
- Watchdog must be independent of the app; if the app dies, restore.
- Never write a fan value the hardware did not advertise.
- Never leave `pmset disablesleep` on or a display at zero brightness.
