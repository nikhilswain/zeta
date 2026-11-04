# 04-03 — Audio

Covers: `mixer`, `soundOutputSwitcher`, `audioPriority`, `micMute`,
`musicBlock`, plus the audio side of `notchLiveEqualizer` and the recorder's
system-audio tap.

## CoreAudio object model in one paragraph

Everything is an `AudioObjectID` with properties addressed by
`AudioObjectPropertyAddress { mSelector, mScope, mElement }`. Devices expose
streams, volume, mute, sample rate, transport type, UID and a name. Processes
that play audio expose `kAudioProcessPropertyPID`, `…BundleID`,
`…IsRunningOutput`, `…Devices`. macOS 14.4+ adds **process taps**: a
`CATapDescription` selects processes/devices, `AudioHardwareCreateProcessTap`
returns a tap object, and an **aggregate device** containing that tap can be
driven by an IO proc to re-render the audio. This is the foundation of the mixer.

---

## Volume mixer (`mixer`)

Files: `AppVolumeMixer` (3.8k L), `MixerRoutingSupport` (1.1k L),
`MixerRender`, `BoostLimiter`, `PreciseVolumeRollerService`, `AirPlayRouteManager`;
UI `UI/MenuPanel/MixerSection.swift` + `NotchMixerView`.

### What the user sees

A row per audio-producing app with:
- live "playing" dot (process is running output now),
- volume slider 0–200% (100% = unity passthrough),
- mute,
- output device picker (per-app routing),
- pin/reorder, hide/restore,
- optional input volume for apps that capture audio,
- a master output device/volume control and headphone-disconnect behavior.

Apps at 100% on the system default are **not tapped** and not re-rendered. Only
apps that the user turns down, boosts, mutes or routes get an engine. This keeps
the default path bit-perfect and avoids CPU/feedback costs.

### Engine architecture (verified)

For one app (one or more audio objects):

1. Build a muted process tap:
   - prefer `CATapDescription(processes:deviceUID:stream:)` to capture the app's
     stream on a specific output device, preserving channel layout;
   - fall back to `CATapDescription(stereoMixdownOfProcesses:)`.
   - `muteBehavior = .mutedWhenTapped`, `isPrivate = true`.
   - `AudioHardwareCreateProcessTap` → tap object.
   - Read `kAudioTapPropertyFormat` (ASBD) and validate channels/rate.
2. Create a **private aggregate device**:
   - main sub-device = chosen output device UID;
   - sub-device list = that device;
   - tap list = `{ kAudioSubTapUIDKey: tap UUID, kAudioSubTapDriftCompensationKey: true }`;
   - `kAudioAggregateDeviceTapAutoStartKey: true`.
3. Create an IO proc on the aggregate with
   `AudioDeviceCreateIOProcIDWithBlock`.
4. In the real-time callback:
   - validate the configuration is still renderable (format/rate/channels);
   - find the tap buffer in the input buffer list (`MixerRender.tapBufferIndex`);
   - read `gain` from an atomic float (0…2), multiply by level compensation;
   - `MixerRender.render` copies/scales into output and silences anything it
     does not fill;
   - run a **lookahead limiter** (`BoostLimiter`) so boosted peaks are turned
     down momentarily instead of clipping/crackling;
   - increment a render-cycle counter so a stalled engine can be detected.
5. `AudioDeviceStart(aggregate, ioProc)`.

Every failure path tears down in the right order: stop IO proc, destroy
aggregate, destroy tap. A partially built engine must never leave a muted tap
with no re-render, or the app goes silent.

### Gain, boost and compensation

- Gain range `0…2`; 100% is exactly `1.0`.
- `BoostLimiter`/`BoostLookaheadBufferListLimiter` preallocated per channel, no
  allocation on the audio thread; release time derived from sample rate.
- `LevelCompensationWatch` measures the tapped stream's level and applies a
  compensating multiplier when a stereo mixdown loses level on >2-channel
  outputs. Without it, a 5.1/7.1 device would sound quieter than before.
- `TapLevelRamp` smooths gain changes over host time (no zipper noise).
- `MixerRender` handles interleaved/deinterleaved, channel counts, and always
  writes silence for unfilled frames.

### Identity and persistence

`MixerRowIdentity`:
- `id` is stable while the app runs (bundle id, or name for bundle-less processes);
- `persistenceID` is the bundle id (or display name); rows without either are
  adjustable but never saved;
- volume and output device are saved per `persistenceID`;
- `MixerRoutingSupport.volume(forGain:)` / gain conversion preserves perceived
  loudness after the migration from "saved gain" to "slider position".

Hidden apps are remembered by name so they can be restored while not running.
Pinned rows and arrangement are persisted.

### Routing and device topology

- `MixerOutputDevice`: UID, name, default flags, headphones flag, can-be-default,
  priority tier, audio object id.
- `AudioPriorityService` maintains ordered output/input priority lists; when a
  preferred device appears, it becomes default.
- Per-app output route: the aggregate's main sub-device is the chosen device.
- Universal output switch: changing the system output must move all non-pinned
  apps consistently; `MixerRoutingSupport.preferencesAfterUniversalOutputSwitch`
  handles the rules.
- AirPlay: `AirPlayRouteManager` (1.1k L) discovers AirPlay routes and streams the
  selected apps' audio through macOS's own AirPlay stack. It is not a network
  client; the OS does discovery/connection.
- Device changes (unplug, sleep, sample-rate change, aggregate death) trigger
  reconciliation: rebuild engines, re-check render progress, or fail open
  (leave the app untapped at unity) if a replacement also never renders.
- Some apps (Discord/Teams screen sharing) must be bypassed or opt in to volume
  control; the mixer detects and marks `isBypassed` /
  `supportsVolumeOverride`.

### Feedback-loop avoidance

The recorder documents a real issue: if the mixer is adjusting an app,
ScreenCaptureKit's system-audio stream can hear the app twice (muted tap +
re-render ~30 ms apart). The recorder therefore uses its own process tap that
excludes this process, not the SCK audio mix. The mixer and recorder must
coordinate through shared device/process state.

### Port scope

This is a large, real-time C API project. Rust needs:
- raw CoreAudio FFI (`AudioObjectGetPropertyData`, listeners, aggregate/tap calls);
- `CATapDescription` via `objc2` (`AnyClass`, `msg_send!`) because it is an
  Objective-C class;
- a lock-free/atomic gain path and no allocation in the IO proc;
- `cidre` or `coreaudio-rs` for the easy parts, raw FFI for process taps;
- a testable pure layer for volume→gain mapping, priority, routing decisions and
  limiter math.

Do not attempt the mixer before the event-tap/keep-awake/monitor spine exists;
it is the most failure-sensitive subsystem after the recorder.

---

## Sound output switcher (`soundOutputSwitcher`)

Files: `SoundOutputSwitcher` + `AppVolumeMixer` device observers.

- Global Carbon shortcut cycles output devices (or a chosen device).
- Shows the device name/icon in a HUD.
- Optional "lower volume when headphones disconnect": on a headphone device
  removal, set the new default output to a configured percentage (default 25%);
  at 0 also mute, because some speakers are still faintly audible at minimum.
- A migration fixes a legacy bug where an untouched control saved 0 and muted
  users after the first release.
- Uses the mixer's device list/priority; no extra audio graph.
- A device that disappears while selected falls back to the system default.

Tests: `SoundOutputSwitchTests`, `MixerHeadphonesDisconnectTests`.

---

## Audio priority (`audioPriority`)

Files: `AudioPriorityService` (0.4k L) + `AudioInputDeviceManager` (0.7k L).

- Two ordered lists: output devices and input devices (max 64 entries).
- When a higher-priority device appears, it becomes the system default
  (output) or the preferred input.
- Names are stored alongside UIDs for display when a device is absent.
- A manual selection by the user in System Settings is respected/adopted; the
  service does not fight the user indefinitely.
- Uses the same CoreAudio listeners as the mixer; installing audio priority keeps
  the shared device observers alive even when the mixer is uninstalled.
- Input priority: a preferred microphone override is restored on quit; an active
  priority selection remains the system input on quit (deliberate difference).

Tests: `AudioPriorityTests`.

---

## Microphone mute / input (`micMute`)

Files: `QuickTools/MicMuteService` (0.6k L) + support.

- Choose a preferred input device; adjust its level on devices that expose it.
- Apply the device's mute or input-volume control with one shortcut/HUD.
- `MicMuteService.isMuted` drives a menu bar badge.
- The README is explicit: this is **not a privacy lock** — Siri and some apps may
  still hear you; the indicator means the feature is on, not that every app gets
  silence.
- Hardware mute is preferred; software/CoreAudio fallback where available.
- Restores the previous input/mute state when the feature is turned off.

---

## Music launch blocker (`musicBlock`)

Files: `MusicLaunchBlocker` (0.3k L) + support.

- Watches media-key events (play/pause) and prevents an unwanted Music.app
  launch after a playback-button press.
- Optional replacement app: the key opens the chosen player instead.
- Uses an event tap (Accessibility) and Apple Events only where needed.
- Does not block intentional launches from the Dock/Finder.
- Per-app exceptions and a clean stop when disabled.

---

## Live equalizer (`notchLiveEqualizer`)

Files: `NotchAudioLevelService` (0.7k L) + support.

- Reads the player's own audio output via a process tap (same System Audio
  Recording permission as the mixer).
- Computes per-band levels (FFT/vDSP) and drives the island's bars.
- Off until the user enables it; asks for audio capture on the first song.
- Stops when the island/music module is hidden, playback stops, or the feature is
  disabled.
- If permission is missing, falls back to animated bars rather than failing.

---

## Recorder system audio (cross-reference)

`RecorderSystemAudioTap` (0.7k L) is a separate process tap that:
- mixes every process **except this one**, so a mixer-routed app is heard once;
- retimes samples onto the recording clock;
- measures levels with Accelerate (`vDSP_maxmgv`) and compensates >2-channel
  downmix;
- falls back to the ScreenCaptureKit stream's audio until its own tap has heard
  sound for a whole recording;
- uses atomics for flags/host time and confines mutable state to one queue.

See [04-06-capture-media.md](04-06-capture-media.md).

---

## Rust mapping

| Need | Crate / FFI |
|---|---|
| CoreAudio object/property API | `coreaudio-rs`, `cidre`, or raw `coreaudio-sys` |
| `CATapDescription`, process taps | `objc2` (`msg_send!`) + `objc2-core-audio`; raw `AudioHardwareCreateProcessTap` |
| Aggregate devices, IO proc | raw CoreAudio FFI via `core-foundation` types |
| Real-time DSP | `accelerate`/`vDSP` FFI, or pure Rust with preallocated buffers |
| Device discovery | `cidre` / coreaudio property listeners |
| AirPlay | macOS owns it; use `AudioHardware`/`AVRoutePicker` equivalent; do not implement RAOP |
| Mic mute | CoreAudio device properties + optional hardware-specific controls |

**Testing without hardware:** the upstream's pure pieces (`MixerRoutingSupport`,
`BoostLimiter` math, priority ordering, volume mapping) are heavily unit-tested.
Port those first. The graph itself needs a Mac with audio devices and a 14.4+ OS.

**Safety invariants:**

- Never leave a muted tap without a live re-render.
- Never allocate/lock in the IO proc.
- Never mix interleaved/deinterleaved layouts blindly.
- Always silence output when a render path bails.
- Always destroy tap + aggregate on every failure and on quit.
- Never tap an app at 100%/default; preserve the passthrough path.
