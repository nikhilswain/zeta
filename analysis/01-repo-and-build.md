# 01 — Repository, build and packaging

## Repository facts

| | |
|---|---|
| Upstream | `https://github.com/vorssaint/vorssaint-utils` |
| Description | "Free and open-source macOS menu bar toolkit" |
| Default branch | `main` |
| Reference commit | `a5da7633e09d0ebbf5b5607c0434ded28a239469` (2026-10-29) |
| Version | 3.4.3 / build 105 (`Resources/Info.plist`) |
| Licence | GPL-3.0-or-later |
| Language | Swift 6.0.3 (CI), Swift 6.4-friendly build flags |
| Dependencies | **None** — no SPM packages, no CocoaPods, no Carthage |
| Minimum OS | macOS 14.0, arm64 only (`TARGET=arm64-apple-macosx14.0`) |
| Tests | custom harness, no XCTest |

`Package.swift` exists only for editor indexing; it declares the two C shim
targets and one executable. The real build is `build.sh`, a hand-written zsh
script that invokes `swiftc` directly. This matters for the port: there is no
SwiftPM dependency graph to translate, and the build is already a plain
"compile sources → assemble bundle → sign" pipeline that Cargo can mirror.

## Targets (verified)

| Target | Kind | Files | Purpose |
|---|---|---:|---|
| `Sources/Vorssaint` | executable | 702 | The app |
| `Sources/FanControlHelper` | executable (root XPC service) | 1 | SMC fan control helper |
| `Sources/NowPlayingAdapter` | dynamic library | 3 | Reads MediaRemote for the Dynamic Island, loaded by `/usr/bin/perl` |
| `Sources/HIDEventSystem` | system-library shim | 1 header | Imports private-ish `IOHIDEventSystemClient` APIs |
| `Sources/VMStatisticsCompat` | system-library shim | 1 header | C layout of `vm_statistics64` rev3 for newer SDKs |

### HIDEventSystem

```c
#include <IOKit/hid/IOHIDUsageTables.h>
#include <IOKit/hid/IOHIDManager.h>
#include <IOKit/hidsystem/IOHIDEventSystemClient.h>
#include <IOKit/hidsystem/IOHIDServiceClient.h>
```

Used for per-device HID properties (mouse acceleration, device identity) and
keyboard backlight. The header is public SDK surface, but `IOHIDEventSystemClient`
is not wrapped by high-level frameworks. Rust equivalent: `io-kit-sys` /
`objc2-io-kit`, plus manual declarations if a symbol is missing.

### VMStatisticsCompat

Defines `vorssaint_vm_statistics64_rev3_t` (248 bytes, 8-byte aligned) and
`vorssaint_read_vm_statistics64`, because the macOS 15 SDK's
`vm_statistics64_data_t` predates the tagged-storage fields added later. Compile-
time static asserts pin offsets against Apple's struct. Port note: define the
same `#[repr(C)]` struct in Rust, or call `host_statistics64` with a buffer of
the newer size; this is a version-compatibility shim, not business logic.

## Build pipeline (`build.sh`)

1. Parse flags `--dev`, `--install`, `--test`, `--test-suite=NAME`,
   `--list-tests`.
2. Pick SDK: prefer `/Library/Developer/CommandLineTools/SDKs/MacOSX26.sdk`
   when present (macOS 27 SDK breaks SwiftUI macro loading in CLT), else
   `xcrun --show-sdk-path`.
3. Compile all `Sources/Vorssaint/**/*.swift` with:
   `swiftc -O -incremental -enable-batch-mode -j $(sysctl -n hw.logicalcpu)`,
   `-target arm64-apple-macosx14.0`, C shim include paths, optional
   `-D VORSSAINT_DEVELOPMENT`.
4. Compile the fan helper separately with a fixed source subset (so it does not
   link AppKit), run its `--selftest`.
5. Compile the Now Playing dylib with `-emit-library` and a subset of sources.
6. Generate the icon (`Tools/MakeIcon.swift`, `actool` when available).
7. Assemble the `.app` in a temp dir, copy resources and localizations, stamp
   the helper version hash, add `PkgInfo`.
8. Sign in preference order: Developer ID Application (hardened runtime +
   entitlements + timestamp) → local self-signed "Vorssaint Utils Signing" →
   ad-hoc.
9. With `--install`, re-run as a child process, then re-sign the installed bundle
   after a short delay (the running app can otherwise invalidate the signature).

### Tests

`--test` compiles a **selected subset** of sources plus `Tests/*.swift` into
`build/metrics-tests` and runs a custom harness (`Tests/TestSuite.swift`). It is
not XCTest:

```swift
suite.run("name") { suite.expect(condition, "message") }
```

The test binary supports `--suite=NAME` and `--list`. It exits non-zero on the
first failing run at the end. Shell tests cover preference cleanup, uninstall
paths, and developer/official install isolation.

**Porting consequence:** the test suite is not tied to XCTest, so its assertions
can be mechanically translated into Rust `#[test]` functions or a table-driven
harness. That is a large advantage.

## Bundle layout (verified)

```
Vorssaint.app/
└─ Contents/
   ├─ Info.plist
   ├─ PkgInfo
   ├─ MacOS/Vorssaint
   ├─ Frameworks/libVorssaintNowPlaying.dylib
   ├─ Library/
   │  ├─ LaunchServices/com.vorssaint.utils.fan-control   (root helper)
   │  └─ LaunchDaemons/com.vorssaint.utils.fan-control.plist
   └─ Resources/
      ├─ AppIcon.icns / Assets.car / MenuBarIcon*.png / BrandMark.png
      ├─ CHANGELOG.md / agent-prices.json / now-playing.pl
      ├─ Gifs/*.gif / Images/*
      └─ *.lproj/InfoPlist.strings
```

The root helper is registered as a **LaunchDaemon** with a `MachServices` entry
and launched on demand via XPC. `FanControlService` talks to it over
`NSXPCConnection` using a JSON-encoded request/response protocol; the listener
enforces a code-signing requirement (`anchor apple generic` + team ID in release,
leaf certificate hash in development). See
[04-services/04-04-display-energy.md](04-services/04-04-display-energy.md#fan-control-fancontrol--beta-hardware-gated).

## Info.plist and entitlements

Usage strings cover: Apple Events, audio capture, Bluetooth, microphone,
calendars, camera, Downloads/Desktop/Documents/network/removable volumes.
`LSUIElement=true` makes the app an accessory (no Dock icon). There is **no app
sandbox**; entitlements only enable hardened-runtime capabilities:

```xml
com.apple.security.automation.apple-events
com.apple.security.device.camera
com.apple.security.device.audio-input
com.apple.security.personal-information.calendars
```

No App Sandbox means the app can read `~/Library`, run subprocesses, install a
LaunchDaemon and use Accessibility. A Rust port that shipped sandboxed would lose
most of these features. Expect to ship unsandboxed and notarized, like upstream.

## Signing and TCC

macOS binds Accessibility and Screen Recording grants to the code signature.
Ad-hoc rebuilds change the hash and silently orphan grants (System Settings still
shows them as on). Upstream therefore:

- creates a stable local self-signed identity when none exists
  (`Tools/setup-signing.sh`);
- uses Developer ID + hardened runtime + timestamp for releases;
- re-signs an installed bundle after the install child exits;
- documents `tccutil reset Accessibility <bundle-id>` for stale grants.

**Port implication:** the Rust binary's bundle identifier and signing identity
must be stable from the first build. Do not ad-hoc sign during development on a
machine where you want to keep permissions.

## Helper / adapter details worth copying

### Fan control helper

- Runs as root via launchd, `MachServices` + `NSXPCListener`.
- Refuses to run unless `geteuid() == 0`.
- Accepts only a code-signing requirement matching the app.
- Takes a `flock` on `/var/run/vorssaint-fan-control.lock`, writes a root-owned
  `vorssaint-fan-control.active` marker (0600, one link) before touching fans.
- Watchdog restores automatic fan control on: lost heartbeat (app died), thermal
  state change, 15-minute expiry, verification failures, hardware change.
- Refuses to start if another process already controls the fans; on crash it
  recovers abandoned control at the next launch.
- This is the single most safety-critical subsystem in the app.

### Now Playing adapter

Since macOS 15.4, `MRMediaRemoteGetNowPlayingInfo` returns nothing unless the
caller carries Apple's signature. The app cannot read it in-process, but
`/usr/bin/perl` can. `Resources/now-playing.pl` loads
`libVorssaintNowPlaying.dylib` with `DynaLoader` and calls
`vorssaint_now_playing_get`; the app runs perl through `BoundedProcessRunner` and
parses one JSON line. The dylib is signed separately with its own identifier.

This is a **deliberate private-API workaround**. A Rust port can either:

1. replicate it (build a `cdylib`, load from perl), or
2. use `MRMediaRemote` from the app process and accept that it may be empty on
   newer macOS, or
3. fall back to per-app scripting (Music/Spotify AppleScript) and MediaRemote
   only where it works.

Do not assume option 2 works. Test on macOS 15.4+ before designing around it.

## CI and release

- `.github/workflows/ci.yml`
  - `compatibility`: macOS 15, Xcode 16.2 (Swift 6.0.3, SDK 15.2), build,
    selftest, tests.
  - `build`: macOS 26, build, selftest, DMG, tests.
- `.github/workflows/release.yml`: signed tag → build → Developer ID sign →
  notarize → DMG → immutable GitHub release.
- `Tools/make-dmg.sh`, `Tools/notarize.sh`, `Tools/setup-signing.sh`,
  `Tools/uninstall.sh`.

## Rust equivalent

| Swift build step | Rust equivalent |
|---|---|
| `swiftc` over a glob | `cargo build --release --target aarch64-apple-darwin` |
| C shim headers | `build.rs` + `bindgen`, or hand-written `extern "C"` |
| `Package.swift` (indexing only) | Cargo workspace + `rust-analyzer` |
| `.app` assembly in zsh | `cargo-bundle` or a small `xtask` (recommended: own `xtask` for full control) |
| `codesign` + entitlements | same `codesign`, driven by `xtask` |
| LaunchDaemon plist | same plist, installed by `SMAppService.daemon` or a signed helper |
| Custom test harness | `cargo test` + insta/proptest for pure logic; a `--selftest` binary for platform probes |
| `--dev` variant | Cargo feature `dev` + a second bundle id |

Do **not** use `cargo-bundle` as the only packaging path: it cannot express the
root helper, the dylib trick, the launchd plist, notarization or the post-install
re-sign. A small `xtask` crate that mirrors `build.sh` is clearer.
