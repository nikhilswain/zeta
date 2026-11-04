# 09 — The test suite as a behavioural spec

The upstream ships **250 test files, 110,709 lines, ≈14,216 assertion calls**.
It uses a home-grown harness, not XCTest. That makes it unusually portable: the
assertions are ordinary function calls, and most suites are pure logic.

Run:

```sh
./build.sh --test
./build.sh --list-tests
./build.sh --test-suite=FeatureCatalogTests
```

## Harness (verified)

`Tests/TestSuite.swift`:

```swift
final class TestSuite {
    func expect(_ condition: Bool, _ message: @autoclosure () -> String, ...)
    func expectClose(_ actual: Double, _ expected: Double, _ label: String, tol: Double = 0.0001, ...)
    func run(_ name: String, _ body: () -> Void)
    func finish() -> Never   // exits 0/1
}
```

- Assertions record failures but do not stop the run; the runner owns the exit
  code.
- `run` prints `name: OK/FAILED (n checks, t s)` and fails a suite that executed
  no assertions.
- `expectClose` rejects NaN/infinity and negative tolerance.
- The harness itself has tests (`TestHarnessTests`), including localization
  format validation.

The build compiles `Tests/*.swift` + a selected source subset into
`build/metrics-tests`. Shell tests (`PreferenceCleanupTests.sh`,
`UninstallSpacesTests.sh`, `DeveloperInstallIsolationTests.sh`) run after the
Swift tests on a full run.

**Porting consequence:** a Rust test harness can mirror this exactly:

```rust
struct Suite { checks: usize, failures: Vec<String> }
impl Suite {
    fn expect(&mut self, cond: bool, msg: impl FnOnce() -> String) { ... }
    fn expect_close(&mut self, a: f64, e: f64, label: &str, tol: f64) { ... }
    fn run(&mut self, name: &str, body: impl FnOnce(&mut Suite)) { ... }
}
```

or use `#[test]` + `approx` for the same effect. The advantage of the custom
harness is that a single file can contain a narrative sequence with dozens of
assertions; that maps well to a `#[test] fn feature_catalog_contract()`.

## What is covered (by size)

| Test file | Lines | Domain |
|---|---:|---|
| `SwitcherModelFeatureTests.swift` | 6,864 | switcher model/activation/geometry |
| `PointerInputFeatureTests.swift` | 4,375 | scroll/mouse/keyboard taps |
| `ScreenshotFeatureTests.swift` | 4,312 | screenshot pipeline/editor |
| `NotchTests.swift` | 4,045 | island state/layout |
| `FeatureCatalogTests.swift` | 3,411 | catalog, defaults, permissions, cleaning unlock, localization |
| `CommandBarFeatureTests.swift` | 3,291 | command bar catalog/search/actions |
| `NotchAgentTests.swift` | 3,261 | agent usage |
| `UpdateFeatureTests.swift` | 2,242 | app + self updates |
| `AppManagementFeatureTests.swift` | 2,222 | uninstaller/cleaner/Homebrew |
| `RepositoryFeatureTests.swift` | 2,212 | misc/domain contracts |
| `ClipboardFeatureTests.swift` | 2,013 | clipboard/history/paste |
| `NotchHoverTests.swift` | 1,928 | island hover |
| `MixerFeatureTests.swift` | 1,717 | audio mixer |
| `UtilitiesFeatureTests.swift` | 1,633 | small tools |
| `NotchMusicHardeningTests.swift` | ~1,500 | music robustness |
| `NotchMusicExtrasTests.swift` | ~1,500 | queue/lyrics/equalizer |
| `NotchActivityTests.swift` | ~1,400 | island activities |
| `PointerInputFeatureTests` | 4,375 | input |
| `ScreenshotImageLayerTests` | ~900 | annotation model |
| `WindowLayoutFeatureTests` | ~2,700 | layout |
| `DisplayRestorationTests` | ~1,300 | brightness restore |
| `MetricsFeatureTests` | ~2,000 | samplers/formatting |
| `RecorderFeatureTests` | ~2,300 | recorder |
| `ShelfFeatureTests` | ~1,600 | shelf |
| `KeepAwakeClamshellTests` | ~600 | clamshell |
| `AgentUsageArchiveTests` | ~800 | agent persistence |

(Line counts vary slightly by empty-line counting; see
`generated/test-index.md` for the exact table.)

## High-value pure suites to port first

These have little or no AppKit/IOKit and can run on any OS:

1. **Version comparison** (`AppUpdateRulesTests`) — numeric/word/beta ordering,
   `versionCore`, `isUncomparable`, antisymmetry. A classic source of bugs.
2. **Settings sanitizers/migrations** (`PreferenceNamespaceTests`,
   `PreferencesFeatureTests`) — list dedupe, bundle-id validation, volume
   mapping, migrations.
3. **Localization format** (`LocalizationTests`, `LocalizationFeatureContractTests`)
   — placeholder identity/type, `%%`, reordering, no missing strings.
4. **Feature catalog** (`FeatureCatalogTests`) — every case has metadata,
   availability defaults, permission lists, never-used logic, presets.
5. **Geometry** (`WindowLayoutSupport`, `DockPreviewSupport`, `SwitcherSupport`,
   `NotchSupport`) — frame math, edge zones, grid layouts, hit-testing.
6. **Clipboard policy** (`ClipboardFeatureTests` pure sections) — capture
   admission, change-count, sensitive text, retention.
7. **Cleaner/uninstaller rules** (`CleanerEligibilityTests`,
   `UninstallerSupport`) — leftover matching, refusals, identity, symlinks.
8. **Agent parsers** (`AgentUsageReadTests`, `CopilotAgentTests`,
   `HarnessReaderContractTests`) — JSONL/SQLite fixtures, token/cost math.
9. **URL cleaning** (`URLCleanerMetadataTests`) — parameter matching, host
   rules, pasteboard types.
10. **Shelf persistence** (`ShelfPersistence` tests) — limits, dead paths,
    bookmarks, corrupt files.

These alone are thousands of assertions and cover the riskiest "decisions"
without needing a Mac.

## Runtime/platform suites (need a Mac)

- Switcher activation/previews, Dock preview/click, window layout edge snap,
  Spaces hop.
- Audio graph (mixer, taps, output routing, limiter).
- Screenshot selection/editor, recorder capture/writer/export.
- Brightness/DDC/display restore, SMC/fan, keep-awake clamshell, Bluetooth.
- Notch window host/geometry/animation.
- Permissions/TCC, launch at login, self-update, uninstall.

These are still useful as a **manual checklist**; port their pure portions and
recreate the runtime probes as `--selftest` modes.

## Mapping tests → docs

| Doc | Tests |
|---|---|
| 04-01 windows/spaces | `SwitcherModelFeatureTests`, `SwitcherActivationTests`, `SwitcherAllWindowsTests`, `SwitcherFullscreenScopeTests`, `SwitcherWindowCloseTests`, `SwitcherAccessibilitySnapshotTests`, `DockPreview*`, `WindowLayoutFeatureTests`, `WindowEdgeSnapRuntimeTests`, `WindowDirectionalModifierRuntimeTests`, `WindowFocusHistoryTests`, `WindowStageManagerTests`, `AutoQuit`/`QuitAppsRuntimeTests`, `SpacesOrderTests` |
| 04-02 input | `PointerInputFeatureTests`, `LinearScrollTapTests`, `ScrollHorizontalModifierTests`, `ScrollZoomFocusTests`, `SmoothScrollRoutingTests`, `KeyboardFeatureTests`, `KeyboardDebounceTapTests`, `MouseSpacesGestureTapTests`, `SuperKeyTapContract`, `QuitProtectionRoutingContract`, `ClipboardFeatureTests` (snippets), `TextSnippetExpansionTests` |
| 04-03 audio | `MixerFeatureTests`, `MixerTapConfigurationTests`, `MixerRenderContinuityTests`, `MixerOutputAdjustmentTests`, `MixerInputVolumeTests`, `MixerUniversalRoutingTests`, `MixerHeadphonesDisconnectTests`, `MixerLevelCompensationTests`, `AudioPriorityTests`, `SoundOutputSwitchTests`, `AirPlayStreamTests`, `MixerNativeDragTests` |
| 04-04 display/energy | `KeepAwake*`, `BrightnessStepTests`, `BrightnessKeyRoutingTests`, `DisplayRestorationTests`, `SoftwareDimmingRouteTests`, `FanControl*`, `M4MaxTemperatureFixtures` |
| 04-05 files | `Clipboard*`, `Shelf*`, `Cleaner*`, `Uninstaller*`, `HomebrewOwnershipTests`, `DiskImageHomebrewTests`, `URLCleanerMetadataTests`, `UninstallSpacesTests.sh` |
| 04-06 capture | `Screenshot*`, `Recorder*`, `Media*`, `CameraPreview`/`QR` tests |
| 04-07 monitor | `MetricsTests`, `MetricsFeatureTests`, `SystemMonitorCPUTests`, `SystemMonitorPlanTests`, `Network*`, `DiskCapacityTests`, `PeripheralBatteryLifecycleTests`, `MenuBarBatteryWarningTests` |
| 04-08 productivity/island | `CommandBar*`, `Radial*`, `Scratchpad*`, `Notch*` (the largest set), `Agent*`, `Snapshot`/island tests |
| 04-09 app mgmt | `AppUpdatesTests`, `AppUpdateRulesTests`, `AppUpdateHandoffTests`, `UpdateFeatureTests`, `UpdateAdminInstallTests`, `ProcessForceQuitTests`, `PortManagerRefreshTests`, `SelfUninstallTests` |
| 04-10 utilities | `LaunchAtLoginSettingsTests`, `PreferenceCleanupTests.sh`, `PreferenceNamespaceTests`, `SettingsWindowTests`, `SettingsFeatureTests`, `Localization*` |

## Gaps in the upstream suite

- It is not XCTest, so CI cannot run individual test cases or get rich reporting;
  a failure is text.
- Runtime tests often use fakes/injection (good) but some are hardware-dependent
  and skipped/limited outside CI.
- No UI automation or screenshot diffing; visual regressions are manual.
- No fuzzing/property tests for parsers (clipboard/shelf/backup/JSONL).
- Private APIs (SkyLight/MediaRemote/Multitouch) are probed, not fully simulated.
- Some tests encode implementation details (e.g. exact strings); the repo warns
  against pinning private text, but not all follow it.

**Port strategy:** translate the pure suites first, add proptest/fuzz for the
parsers, and build a `--selftest` matrix for the platform probes. Treat the Swift
tests as the oracle whenever behaviour is ambiguous.
