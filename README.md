# Zeta

Small tools for Windows 11 in one tray app: an island at the top of the
screen, window snapping, clipboard history, screenshots and screen recording,
a command bar and more. Each tool is installed or removed on its own.
Website: <https://zeta.zerro.dev>

## Download

Get `Zeta-Setup.exe` from the
[latest release](https://github.com/nikhilswain/zeta/releases/latest). It
installs for your account only, without administrator rights. Setup is not
code-signed yet, so Windows SmartScreen asks first: choose More info, then
Run anyway. `release-notes.md` says what each version brings.

The rest of this file is for people working on the code.

## Rust port workspace

This folder is the working home for a **Rust equivalent of
[`vorssaint/vorssaint-utils`](https://github.com/vorssaint/vorssaint-utils)** —
a 79-feature, macOS-only menu bar toolkit written in Swift/SwiftUI (v3.4.3,
~313k lines of app code, ~111k lines of tests).

Nothing here is a blind translation. The goal is to **reverse-engineer the
behaviour, the macOS surface area, and the safety rules**, then rebuild them in
Rust feature by feature with tests that pin the same contracts.

```
zeta/
├─ upstream/                  read-only reference clone (GPL-3.0-or-later)
├─ analysis/                  the reverse-engineering dossier  ← start here
│  ├─ 00-executive-summary.md
│  ├─ 01-repo-and-build.md
│  ├─ 02-architecture.md
│  ├─ 03-feature-catalog.md
│  ├─ 04-services/            per-domain deep dives (10 docs)
│  ├─ 05-ui-and-shell.md
│  ├─ 06-data-and-persistence.md
│  ├─ 07-os-api-map.md        Swift API → Rust crate/FFI
│  ├─ 08-rust-port-plan.md
│  ├─ 09-test-suite.md
│  ├─ 10-reverse-engineering.md
│  ├─ 11-risks-and-licensing.md
│  ├─ 12-inventory.md
│  ├─ 15-porting-checklist.md
│  ├─ 16-windows-target.md    Windows target: minimal slice, verdicts, risks
│  └─ generated/              machine-generated indices (do not hand-edit)
├─ changelog/                 one append-only file per day (see its README)
├─ tools/                     analysis, generator and changelog scripts
├─ Cargo.toml                 Rust workspace (resolver 3, LTO release profile)
├─ rust-toolchain.toml        pinned GNU host (own linker, no Visual Studio)
├─ crates/core/               79 feature ids + groups + availability (OS-neutral)
├─ crates/layout/             window-layout geometry (41 actions, pure, tested)
├─ crates/settings/           typed settings, sandbox-aware store, sanitizers
├─ crates/ui/                 Slint settings window + tray flyout, page view-models (tested)
├─ crates/win/                the only Win32 crate: tray, backdrops, monitors, windows, hotkeys
├─ apps/zeta/                 `zeta` binary: tray host, settings/flyout wiring, CLI probes
├─ xtask/                     `cargo xtask fmt|check|test|clippy|selftest|ui-smoke|audit|gen`
├─ .sandbox/                  development state root (gitignored)
├─ SAFETY.md                  hard rules: no elevation, no system writes, sandbox
└─ README.md                  this file
```

## Facts pinned for this pass

| | |
|---|---|
| Upstream | `github.com/vorssaint/vorssaint-utils` |
| Reference commit | `a5da7633e09d0ebbf5b5607c0434ded28a239469` (2026-10-29) |
| Version | 3.4.3 (build 105), `LSMinimumSystemVersion` 14.0 |
| Language | Swift 6, SwiftUI + AppKit, no third-party dependencies |
| Targets | `Vorssaint` (702 files), `FanControlHelper`, `NowPlayingAdapter` (dylib), plus C shims |
| App code | 313,427 lines / 706 files (311,668 in the main target) |
| Tests | 250 files, 110,709 lines, ~14,216 assertions, custom runner |
| Licence | GPL-3.0-or-later; name/logo/bundle id are **not** licensed |
| Platform | macOS 14+, Apple Silicon only |

## Environment (no admin, no system writes)

The toolchain is per-user and links without Visual Studio Build Tools:

```powershell
winget install --id Rustlang.Rustup -e      # or rustup-init.exe -y --no-modify-path
rustup default stable-x86_64-pc-windows-gnu  # GNU host: ships its own linker
. .\tools\env.ps1 -Sandbox                  # PATH + .sandbox for this session
```

`rust-toolchain.toml` pins `stable-x86_64-pc-windows-gnu`; the MSVC host is not
used because building with it would need a machine-scope Visual Studio install.
The UI toolkit (Slint) pulls in `windows` 0.62, which links through `raw-dylib`
and so needs GNU `dlltool` plus an assembler. They come from a portable WinLibs
MinGW-w64 build (msvcrt, checksum-verified) unpacked to
`%USERPROFILE%\tools\winlibs-mingw64`; `tools\binutils-only.ps1` copies just
`dlltool.exe`, `as.exe`, `windres.exe` (it puts the icon and version details
into `zeta.exe`) and their DLLs into `binutils-only\`, and only that folder
goes on PATH (`tools\env.ps1` and every `cargo xtask` command add it). Never put
the full `mingw64\bin` on PATH: its gcc/ld would replace Rust's self-contained
linker. Two shortcuts that do not work: renaming `llvm-ar` to `dlltool` (builds,
but binaries crash at load) and the toolchain's bundled `dlltool` alone (no
assembler). `crates/win` itself still uses `windows` 0.58.

Use `-Sandbox` or `cargo xtask` for throwaway development state. The
installed app keeps data under `%LOCALAPPDATA%\Zeta` or in `Data` beside
the executable if you chose a custom folder.
See [SAFETY.md](SAFETY.md) for the hard rules and the approval protocol.

## Local updates and clean tests

The regular Zeta shortcut opens the installed build with its existing data.
From PowerShell, use `.\tools\Switch-Zeta.ps1` with one of these commands.

| Command | What it does |
| --- | --- |
| `Status` | Shows the running and installed paths and compares the installed file with the local build and the package in `dist`. |
| `UpdateLocal` | Builds and self-tests the working tree, then updates the installed app in place. Keeps the existing profile. Publishes nothing. |
| `Local` | Opens the installed app. |
| `Preview` | Runs the installed binary with a new profile for a first-run check. |
| `Package` | Runs the existing `dist\Zeta-Setup.exe` as an app with a new profile. Check the package version before comparing it to a public release. |

Finish captures before updating or testing. A clean test makes a temporary
copy only when requested. Leave the terminal open and quit the test copy
from its tray menu to return to the installed app. The script removes the
test executable. It prints the test data folder under `.sandbox\checks`
so you can review and remove those files when finished. The system
clipboard and files you choose to edit are shared across all builds.

## Commands

```sh
cargo xtask all          # fmt check, clippy -D warnings, tests, selftest, audit
cargo xtask test         # workspace tests in the sandbox
cargo xtask selftest     # catalog + settings + screen + execution-state probes
cargo xtask tray-smoke   # create the tray for ~1.5s and remove it (visible)
cargo xtask ui-smoke     # PNG of every settings page in .sandbox/ui-smoke (takes no focus)
zeta --ui [PAGE]           # settings: home, features, general, keep-awake, window-layout,
                           #   clipboard, clean-url, scrolling
zeta --layout-smoke        # place our own window through every action (visible)
zeta --hotkeys             # print the layout shortcut table
zeta --features            # list the implemented modules and install state
zeta --feature-remove ID   # stop/uninstall one module; settings are preserved
zeta --feature-install ID  # reinstall it and restore its saved settings
cargo xtask audit        # fail on elevation / system-directory references
cargo xtask gen          # regenerate the feature enum and Windows scope listing
```

Note on scrolling: the wheel hook sees physical mouse wheels and injected wheel
input. Windows delivers precision-touchpad scrolling to the target window without
a low-level mouse event, so touchpad direction uses Windows' touchpad-parameters
API (with a pre-24H2 per-user fallback), not the mouse hook.

## What to read first

1. **[00-executive-summary.md](analysis/00-executive-summary.md)** — the shape of
   the app and the recommended porting strategy in two pages.
2. **[02-architecture.md](analysis/02-architecture.md)** — how the app boots,
   how features are installed/uninstalled lazily, and the four cross-cutting
   mechanisms (event taps, permissions, settings, localization).
3. **[03-feature-catalog.md](analysis/03-feature-catalog.md)** — all 79 features
   with defaults, permissions and service/UI owners.
4. **[07-os-api-map.md](analysis/07-os-api-map.md)** — every macOS API area and
   its Rust binding, including private frameworks.
5. **[08-rust-port-plan.md](analysis/08-rust-port-plan.md)** — workspace layout,
   milestone order and the first vertical slice.

## Ground rules

- **Licence:** a Rust port is a derivative work of GPL-3.0-or-later code. It must
  stay GPL-3.0-or-later and keep copyright notices. See
  [11-risks-and-licensing.md](analysis/11-risks-and-licensing.md).
- **Branding:** do not ship the Vorssaint name, icon, bundle identifier, update
  feed or signing identity. Pick a new identity before the first bundle is built.
- **Do not edit `upstream/`.** It is the reference oracle. Add patches only as
  documented deltas under `analysis/`.
- **Log every day.** Work goes into `changelog/changelog-YYYY-MM-DD.md` as it
  happens (same day appends to the same file); earlier days are never rewritten.
  Use `python tools/changelog.py add "..."` and put proof under `Verified`.
- **Confidence:** docs mark claims that are read from code as *verified*; claims
  inferred from names/comments are marked *inferred*. No behaviour has been
  exercised on a Mac in this pass (this machine is Windows).

## Status

- [x] Full source inventory, architecture, feature catalog and OS API map
- [x] Test suite indexed as a behavioural oracle
- [x] Rust crate/FFI strategy and phased plan
- [x] Windows target research: 79/79 features classified, minimal slice defined
- [x] Daily changelog convention (`changelog/`, `tools/changelog.py`)
- [x] Use own Win32 controls as the temporary diagnostic UI; defer the product UI stack
- [x] Install a per-user Rust toolchain (GNU host, no admin)
- [x] Scaffold the workspace, tray shell, settings store and 79-feature catalog
- [x] Keep-awake feature with an RAII execution-state guard
- [x] Safety contract + `cargo xtask audit` guard
- [x] Window-layout geometry ported pure (41 actions, upstream oracle values)
- [x] Layout wired to Win32: monitor flip, DPI awareness, hotkeys, journal/restore
- [x] Clipboard history + URL cleaner with live listener and tray actions
- [x] Scroll inverter/horizontal/smooth/linear on one tagged Win32 hook thread
- [x] Touchpad direction through the supported Windows API with verified read-back
- [x] Feature availability starts/stops all eight implemented Windows modules
- [ ] Validate touchpad direction on real Precision Touchpad hardware
- [x] Replace the diagnostic panel with a Windows 11 settings window (Mica) and tray flyout (Acrylic)
- [ ] Choose product identity (name, icon, bundle id, update feed)
