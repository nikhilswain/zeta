# 10 — Reverse-engineering toolkit

The source is public, so most of this project is **static analysis**, not binary
reverse engineering. But several behaviours are only visible at runtime (private
frameworks, window server, audio graph, TCC), and the upstream binary is the best
oracle when a comment is ambiguous.

This document lists the tools and the questions they answer. It is for
interoperability/research on software you are allowed to inspect; see the legal
notes at the end.

---

## 1. Static analysis of the Swift source

| Tool | Use |
|---|---|
| `git`, `rg` (ripgrep) | history/blame, find symbols, comments, subprocesses |
| `tree-sitter-swift` / SourceKit-LSP | parse declarations, references, call graph |
| `swift-demangle` | demangle symbols from binaries/logs |
| `swift-format`/`swiftlint` | style only, not needed for understanding |
| `plutil -p` | Info.plist/entitlements/launchd plists |
| `jq`/`python` | analyze JSON resources (agent prices, fixtures) |
| `pygments`/`cloc` | size/inventory |

Scripts in this repo (`tools/analyze.py`, `service_summary.py`,
`test_index.py`) already produce:

- per-file declarations/imports/APIs (`analysis/generated/symbol-index.json`);
- per-folder summaries (`service-summary.txt`);
- API/subprocess index (`api-usage.md`);
- test inventory (`test-index.json`).

For a deeper call graph, use SourceKit-LSP or `swift-syntax` in a small script;
Swift is not trivially grep-able for dynamic dispatch, but the `*Support.swift`
files are mostly static functions and easy to follow.

---

## 2. Binary inspection (the built app)

Build the developer variant and inspect it:

```sh
./build.sh --dev
APP="build/Vorssaint (Developer).app"   # or the installed bundle
```

| Tool | Use |
|---|---|
| `file`, `lipo -info` | arch (arm64 only), Mach-O type |
| `otool -L` | linked frameworks (AppKit, CoreAudio, ScreenCaptureKit, …) |
| `otool -l` | load commands, rpaths, min OS, entitlements |
| `nm -gU` / `nm -m` | exported/undefined symbols |
| `strings -a` | log messages, private symbol names, URLs |
| `codesign -d --entitlements :-` | actual entitlements |
| `codesign -dvvv` | signing identity, hardened runtime, timestamp |
| `spctl -a -vv` | Gatekeeper assessment |
| `class-dump` | Objective-C class/protocol headers (AppKit/private frameworks) |
| `jtool2` / `dyld_info` | bindings/exports, faster than otool for big binaries |
| `Hopper` / `Ghidra` / `IDA` | decompile private framework functions when headers are missing |
| `swift-demangle` | readable names in `nm`/logs |

Because the app is Swift, most symbols are mangled; `swift-demangle` + `nm` gives
class/method names. `strings` is often enough to confirm a private symbol or
error path.

### Private framework discovery

```sh
nm -gU /System/Library/PrivateFrameworks/MediaRemote.framework/MediaRemote | rg MRMediaRemote
nm -gU /System/Library/PrivateFrameworks/SkyLight.framework/SkyLight | rg 'CGS|SLS'
nm -gU /System/Library/PrivateFrameworks/MultitouchSupport.framework/MultitouchSupport
nm -gU /System/Library/PrivateFrameworks/DisplayServices.framework/DisplayServices
```

Use `class-dump` for ObjC interfaces (`CATapDescription`, `MRNowPlayingClient`),
and Hopper/Ghidra for C functions whose signatures are not published. Cross-check
against the upstream's `dlsym` signatures in
`SpaceWindowBridge.swift`, `MiddleClickService.swift`,
`NowPlayingAdapter.swift`.

---

## 3. Runtime tracing on macOS

Run the developer app with Console/log streaming:

```sh
log stream --style compact --predicate 'process == "VorssaintDeveloper"' 
log show --last 10m --predicate 'subsystem == "com.vorssaint.utils.dev"'
```

The app logs placement, update, fan, recorder and permission events under
subsystems/categories. Use these instead of guessing.

| Tool | Answers |
|---|---|
| `sample <pid> 10 -file out.txt` | where time is spent (main thread stalls, AX, audio) |
| `spindump` | system-wide hangs (event tap timeouts) |
| `fs_usage -w -f filesys <pid>` | file access patterns, App Support writes |
| `opensnoop`/`dtrace` | file/process/network syscalls (SIP may limit) |
| `lsof -p <pid>` | open files, sockets, frameworks |
| `vmmap`/`heap`/`leaks` | memory growth (island/clipboard images) |
| `Instruments` (Time Profiler, Allocations, Leaks, Energy, File Activity, Network) | performance/energy |
| `powermetrics` (root) | CPU/GPU/ANE power, thermal |
| `pmset -g assertions` | keep-awake assertions |
| `pmset -g` | disablesleep state |
| `ioreg -l -w0` | SMC/GPU/USB/battery/lid |
| `system_profiler SPDisplaysDataType` | displays, DDC capabilities |
| `vm_stat`, `top -l`, `iostat`, `netstat -ib` | metrics sanity checks |
| `nettop -P -x -l 1` | per-process network |
| `tcpdump`/Wireshark/mitmproxy | update/lyrics/share/feedback endpoints |
| `Accessibility Inspector` | AX tree/roles/titles for switcher/layout/command bar |
| `UI Browser` (third-party) | browse AX hierarchies |
| `CGWindowList` probe (small Swift/Rust tool) | window ids/layers/bounds/titles |
| `Middle`/`MultitouchSupport` sample tools | trackpad contact layout |
| `BlackHole`/Loopback | audio routing test |
| `Audio MIDI Setup` | aggregate/process tap devices |
| `tccutil reset` | reproduce first-run permission flows |

### TCC

- `tccutil reset Accessibility com.vorssaint.utils.dev`
- `tccutil reset ScreenCapture …`
- `sqlite3 ~/Library/Application\ Support/com.apple.TCC/TCC.db` (requires Full
  Disk Access for the reading process; don't rely on it in the app).
- The upstream's FDA probe is heuristic; use it as a reference, not truth.

### Event taps

- Test with an external mouse/trackpad and a remote desktop (events posted below
  HID).
- Use `log stream` for tap disabled/timeout messages.
- Test fast user switching: the upstream hands taps back; verify the active
  session doesn't stall.

### Window server / Spaces

- `CGWindowListCopyWindowInfo(.optionAll)` from a probe; compare with
  `SpaceWindowBridge` results.
- Use Mission Control, fullscreen apps, multiple displays, Stage Manager.
- The private `SLS*` iterator API is the fragile part; log every symbol probe.

### Audio

- `sudo launchctl asuser …`? No — just run the app and use Audio MIDI Setup to see
  private aggregates/taps.
- Verify no feedback when the mixer is active and the recorder captures system
  audio (the upstream fixed this with a process tap excluding self).
- Test device unplug, sample-rate change, sleep/wake, AirPlay.

### SMC / fans

- `ioreg -l | rg -i 'fan|temp|smc'` for keys.
- Use `SMCKit`/a small read-only probe; never write fan keys until the helper's
  lock/watchdog/recovery is in place.
- Keep a known-good way to reset: `pmset`/SMC reset, and the helper's
  `restoreAutomatic`.

---

## 4. Probing private APIs safely

Pattern used by the upstream (copy it):

```swift
func symbol<T>(_ name: String, as: T.Type) -> T? {
    guard let p = dlsym(UnsafeMutableRawPointer(bitPattern: -2), name) else { return nil }
    return unsafeBitCast(p, to: T.self)
}
```

- Resolve once, cache the optional.
- If nil, disable the feature and log why.
- Use `@convention(c)` signatures that match the real ABI exactly. A wrong
  signature is worse than a missing symbol (crash/corruption).
- For ObjC classes (`CATapDescription`, `MRNowPlayingClient`), use `NSClassFromString`
  / `objc_getClass` and `msg_send!`; verify `respondsToSelector:`.
- Never call a private API from a background thread if the header says main-only.

**Rust:**

```rust
let sym = libc::dlsym(libc::RTLD_DEFAULT, c"SLSWindowQueryWindows".as_ptr());
let f: Option<unsafe extern "C" fn(...) -> ...> = sym.map(|p| std::mem::transmute(p));
```

Use `core-foundation` types for CF objects and `objc2` for ObjC.

---

## 5. Comparing the Rust port to the Swift app

Build a probe mode into the Rust binary from day one:

```
macbar --selftest                 # capabilities, permissions, versions
macbar --dump permissions         # JSON
macbar --dump windows             # CG/AX window list
macbar --dump audio               # devices, taps, default routes
macbar --dump sensors             # SMC keys/values
macbar --dump defaults            # known keys (redacted)
macbar --dump notch-geometry      # displays/menu bar/notch
```

Run the same dump against the Swift app (add a temporary probe or use
`--selftest`/`--sensors`) and diff JSON. This is the fastest way to find geometry,
routing and sensor-selection differences without a UI.

---

## 6. Legal / ethical notes

- The upstream is **GPL-3.0-or-later**. Reading and porting it is allowed; a port
  is a derivative work and must be GPL-3.0-or-later with source distribution and
  copyright notices.
- The GPL does **not** grant the Vorssaint name, logo, icon, bundle identity,
  trade dress or signing identity. Pick a new identity.
- Private APIs: using them can violate Apple's developer agreements / App Store
  review rules. The upstream is direct-distributed and unsandboxed. Assess the
  distribution risk for your port.
- Do not bypass DRM, code signing, TCC, or another app's protections. This project
  only needs APIs the user has already authorized.
- Do not collect or upload user data. The upstream's privacy promises are part of
  the behaviour; keep them.
- If you inspect third-party apps (browsers, players) for integration, only read
  what the user's own session exposes; don't extract credentials or content.
- Follow Apple's macOS EULA and your local law. This document is not legal advice.
