# 12 — Inventory and generated indices

## Totals (reference commit)

| | |
|---|---:|
| Swift files (Sources) | 706 |
| App + helper lines | 313,427 |
| Main target lines | 311,668 |
| Test files | 250 |
| Test lines | 110,709 |
| Test assertions | ≈14,216 |
| Docs (upstream `docs/`) | ~430 MB (mostly demo GIF/PNG assets) |
| Third-party dependencies | **0** |

Line counts vary by a few hundred depending on whether blank lines/trailing
newlines are counted; use the generated `summary.json` for exact numbers.

### By layer (main target)

| Layer | Files | Lines | Share |
|---|---:|---:|---:|
| `Services/` | 374 | 158,831 | 51% |
| `UI/` | 200 | 76,758 | 25% |
| `Core/` | 114 | 67,755 | 22% |
| `App/` | 9 | 6,448 | 2% |
| `Support/` | 4 | 1,835 | <1% |
| root (`main.swift`) | 1 | 41 | — |

`Core/` is mostly strings: 79 `*Strings.swift` files = 44,915 lines, plus 13
localizations = 14,534 lines. **Actual core logic is only 8,306 lines.**

### By feature folder (services + UI)

| Folder | Files | Lines |
|---|---:|---:|
| `Services/Notch` + `UI/Notch` | 91 | 37,289 |
| `Services/QuickTools` + `UI/Screenshot` + `UI/Recorder` + `UI/Media` | 57 | 26,531 |
| `Services/Audio` | 12 | 8,703 |
| `Services/Recorder` | 32 | 11,001 |
| `Services/Switcher` + `UI/Switcher` | 16 | 11,807 |
| `Services/CommandBar` + `UI/CommandBar` | 23 | 12,091 |
| `UI/Settings` | 66 | 23,315 |
| `UI/MenuPanel` | 35 | 15,164 |
| `Services/WindowLayout` | 6 | 5,658 |
| `Services/AgentUsage` | 18 | 5,757 |
| `Services/Display` | 7 | 4,777 |
| `Services/SystemMonitor` + `Services/Metrics` | 24 | 6,487 |
| `Services/Clipboard` | 6 | 3,527 |
| `Services/Shelf` | 3 | 3,898 |
| `Services/Cleaner` + `Uninstall` + `Homebrew` + `AppUpdates` | 14 | 7,622 |
| Everything else | — | remainder |

## Largest code files (excluding string tables)

| File | Lines |
|---|---:|
| `Services/Notch/NotchService.swift` | 5,233 |
| `Services/Audio/AppVolumeMixer.swift` | 3,843 |
| `Services/CommandBar/CommandBarService.swift` | 3,717 |
| `Core/Localization.swift` | 3,561 |
| `UI/MenuPanel/MenuPanelView.swift` | 3,258 |
| `Services/Notch/NotchSupport.swift` | 3,215 |
| `Services/QuickTools/ScreenshotSupport.swift` | 3,171 |
| `Services/WindowLayout/WindowLayoutService.swift` | 3,169 |
| `Services/Display/BrightnessService.swift` | 3,024 |
| `App/AppDelegate.swift` | 2,843 |
| `Core/Defaults.swift` | 2,806 |
| `Services/Shelf/ShelfService.swift` | 2,765 |
| `Services/QuickTools/ScreenshotSelectionController.swift` | 2,209 |
| `Services/Switcher/SwitcherSupport.swift` | 2,137 |
| `Services/Switcher/AppSwitcher.swift` | 2,102 |
| `UI/Screenshot/ScreenshotEditorView.swift` | 1,952 |
| `Services/Notch/NotchWindowHost.swift` | 1,928 |
| `Services/CommandBar/CommandBarCatalog.swift` | 1,926 |
| `Services/Clipboard/ClipboardHistoryService.swift` | 1,892 |
| `Services/QuickTools/ScreenshotEditorController.swift` | 1,865 |
| `Services/Recorder/RecorderEditorController.swift` | 1,825 |
| `Services/DockPreview/DockPreviewService.swift` | 1,805 |

## Imports (top 20, verified)

```
Foundation 342, AppKit 261, SwiftUI 213, CoreGraphics 88, Combine 70,
Darwin 51, Carbon 40, ApplicationServices 35, UniformTypeIdentifiers 34,
AVFoundation 19, IOKit 18, ImageIO 17, QuartzCore 14, os 8, CoreServices 8,
CoreAudio 8, EventKit 6, CoreMedia 6, Accelerate 6, UserNotifications 5
```

Plus: ScreenCaptureKit, Vision, Security, ServiceManagement, Network,
SystemConfiguration, DiskArbitration, IOBluetooth/CoreBluetooth,
VideoToolbox, Metal, CryptoKit (dev only), SQLite3.

## Permissions (79 features → matrix)

| Permission | Feature count (approx.) | Examples |
|---|---:|---|
| Accessibility | 24 | switcher, layout, all input taps, command bar, notch, finder |
| Screen Recording | 6 | switcher, dock preview, screenshot, OCR, recorder, watch |
| System Audio Capture | 3 | mixer, recorder, live equalizer |
| Microphone | 1 | recorder |
| Camera | 1 | camera preview |
| Calendars | 1 | notch calendar |
| Files & Folders | 2 | notch downloads, cleaner |
| Notifications | 6 | keep awake, monitor alerts, updates, app updates, cleaner, watch |
| Full Disk Access | 2 | cleaner, uninstaller |
| Automation (Finder) | 3 | finder cut/paste, uninstaller, quick toggles |
| Automation (Playback) | 1 | notch |
| App Management | 3 | homebrew, app updates, disk image |
| Bluetooth | 3 | peripheral battery, notch accessories, bluetooth sleep |

The exact per-feature lists are in [03-feature-catalog.md](03-feature-catalog.md).

## Network endpoints (verified)

| Purpose | Endpoint | When |
|---|---|---|
| Self-update | `api.github.com/repos/vorssaint/vorssaint-utils/releases` | automatic check (can disable) |
| Release DMG | `github.com/.../releases/download/...` | user installs |
| App Store lookup | `itunes.apple.com/lookup`, `uclient-api.itunes.apple.com` | App updates on |
| Homebrew metadata | `formulae.brew.sh/api/...` | Homebrew actions/popularity |
| Speed test | `speed.cloudflare.com` | user starts |
| AI price list | `raw.githubusercontent.com/vorssaint/vorssaint-utils/main/Resources/agent-prices.json` | agents on + keep prices on |
| Lyrics | `lrclib.net/api/get|search` | lyrics view + lookup on |
| Music metadata | `musicbrainz.org/ws/2/...` | lyrics fallback |
| Artwork (optional) | `i.ytimg.com`, `itunes.apple.com`, `mzstatic.com` | browser cover lookup on |
| Screenshot links | `screenshots.vorssaint.com/v1/screenshots` | user shares |
| Recording links | `screenshots.vorssaint.com/v1/recordings` | user shares |
| Feedback | `screenshots.vorssaint.com/v1/feedback` | user sends |

No analytics, ads, accounts, cookies or background uploads. A port must use its
own endpoints.

## Generated analysis artifacts

All under `analysis/generated/`, reproducible with the scripts in `tools/`:

| File | Contents |
|---|---|
| `summary.json` | totals, imports, API counts, subprocesses, paths |
| `symbol-index.json` | per-file types/imports/functions/APIs |
| `module-digest.md` | per-directory digest (4,294 lines) |
| `service-summary.txt` | one-screen summary per feature folder |
| `api-usage.md` / `api-usage.json` | API area → files |
| `test-index.json` / `test-index.md` | test files, lines, suites |
| `service-heads.txt` | raw heads of the largest files (large; for grep) |

Regenerate:

```sh
python tools/analyze.py
python tools/service_heads.py
python tools/service_summary.py
python tools/test_index.py
```

`tools/` only reads `upstream/`; it never edits it.

## Upstream docs worth reading

| Doc | Why |
|---|---|
| `README.md` | product scope/feature list |
| `docs/PERMISSIONS.md` | permission matrix and user-facing rationale |
| `docs/PRIVACY.md` | network/data behaviour (excellent spec) |
| `CONTRIBUTING.md` | layering, testing, conventions |
| `docs/TROUBLESHOOTING.md` | known failure modes/permission resets |
| `TRADEMARKS.md` | branding constraints |
| `CHANGELOG.md` | feature evolution and bug history (290 KB) |
| `Resources/Info.plist` | usage strings/bundle config |
| `Resources/Vorssaint.entitlements` | hardened runtime capabilities |
| `build.sh` | real build/packaging/signing pipeline |

## Quick commands

```sh
# inventory
rg --files upstream/Sources | wc -l
cloc upstream/Sources upstream/Tests

# find a symbol
rg -n "class AppVolumeMixer|func syncWithPreferences" upstream/Sources

# find private APIs
rg -n "dlsym|PrivateFrameworks|CGS|SLS|MRMediaRemote|Multitouch"

# find subprocesses
rg -n "Shell\.run|Process\(\)|/usr/bin|/usr/sbin|/bin/"

# tests for a feature
./upstream/build.sh --list-tests | rg -i mixer
```
