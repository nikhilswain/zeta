# OS API usage index

| API area | Files | Sample files |
|---|---:|---|
| SwiftUI | 213 | `AppDelegate.swift`<br>`CleaningModeManager.swift`<br>`ClipboardHistoryService.swift`<br>`ClipboardHistorySupport.swift`<br>`CommandBarService.swift`<br>`DiskImageInstallerService.swift` |
| NSWorkspace / running apps | 142 | `NowPlayingAdapter.swift`<br>`NowPlayingSelection.swift`<br>`AppDelegate.swift`<br>`ReopenRequestSupport.swift`<br>`Permissions.swift`<br>`SecureInputMonitor.swift` |
| Status bar / AppKit UI | 69 | `AppAppearanceController.swift`<br>`AppDelegate.swift`<br>`MenuBarRenderer.swift`<br>`MenuBarSpacingSupport.swift`<br>`StatusItemController.swift`<br>`AirPlayRouteManager.swift` |
| Shell / subprocess | 47 | `NowPlayingAdapter.swift`<br>`KillProcessStrings.swift`<br>`Permissions.swift`<br>`AgentCLIConversation.swift`<br>`AppUpdatesService.swift`<br>`BoundedProcessRunner.swift` |
| Accessibility (AXUIElement) | 46 | `AppDelegate.swift`<br>`Permissions.swift`<br>`MusicLaunchBlocker.swift`<br>`PreciseVolumeRollerService.swift`<br>`AutoQuitService.swift`<br>`CleaningModeManager.swift` |
| Pasteboard | 37 | `ClipboardAutoClearService.swift`<br>`ClipboardHistoryService.swift`<br>`ClipboardHistorySupport.swift`<br>`ClipboardHistoryWrite.swift`<br>`CommandBarCatalog.swift`<br>`FinderCutPaste.swift` |
| IOKit / SMC / HID | 28 | `main.swift`<br>`SecureInputMonitor.swift`<br>`SecureInputSupport.swift`<br>`SecureInputWatch.swift`<br>`BluetoothSleepService.swift`<br>`BluetoothSleepSupport.swift` |
| CGEvent tap / input synthesis | 27 | `MusicLaunchBlocker.swift`<br>`PreciseVolumeRollerService.swift`<br>`ClipboardHistoryService.swift`<br>`CommandBarExtras.swift`<br>`CommandBarService.swift`<br>`BrightnessService.swift` |
| Power / IOKit power sources | 24 | `Defaults.swift`<br>`Localization.swift`<br>`Strings+ChineseSimplified.swift`<br>`Strings+ChineseTraditionalHK.swift`<br>`Strings+ChineseTraditionalTW.swift`<br>`Strings+French.swift` |
| CoreGraphics window/display capture | 22 | `AppDelegate.swift`<br>`AssistiveKeyboard.swift`<br>`AutoQuitService.swift`<br>`AutoQuitSupport.swift`<br>`DockClickService.swift`<br>`DockPreviewFrameRestoration.swift` |
| ImageIO / CoreImage / Metal | 21 | `NowPlayingQueue.swift`<br>`ClipboardHistoryService.swift`<br>`ExtraBrightnessService.swift`<br>`ImageThumbnailer.swift`<br>`MediaService.swift`<br>`MediaSupport.swift` |
| Network.framework / URLSession | 16 | `AgentPriceSource.swift`<br>`AgentUsageService.swift`<br>`AppUpdateFeedLoader.swift`<br>`AppUpdatesService.swift`<br>`FeedbackService.swift`<br>`HomebrewManager.swift` |
| AVFoundation capture/export | 13 | `Permissions.swift`<br>`MediaService.swift`<br>`MediaVideoTargetEncoder.swift`<br>`CameraPreviewService.swift`<br>`RecentCaptureService.swift`<br>`RecorderCaptureEngine.swift` |
| libproc / sysctl | 12 | `ReopenRequestSupport.swift`<br>`AppUpdatesService.swift`<br>`ExtraBrightnessService.swift`<br>`FeedbackService.swift`<br>`KillProcessService.swift`<br>`CPUCoreSampler.swift` |
| EventKit / notifications | 10 | `AppDelegate.swift`<br>`Permissions.swift`<br>`NotchCalendarService.swift`<br>`NotchCalendarSupport.swift`<br>`Notifier.swift`<br>`CleanerView.swift` |
| Carbon hotkeys / TIS | 10 | `GlobalShortcut.swift`<br>`InputSourceSelection.swift`<br>`SoundOutputSwitcher.swift`<br>`ClipboardHistoryService.swift`<br>`HotkeyManager.swift`<br>`MouseNavigationKeys.swift` |
| ServiceManagement / launchd | 8 | `main.swift`<br>`JunkCleaner.swift`<br>`FanControlService.swift`<br>`LaunchAtLogin.swift`<br>`SelfUninstall.swift`<br>`UpdateInstallerSupport.swift` |
| Privileged helper / XPC | 6 | `main.swift`<br>`FanControlService.swift`<br>`LaunchAtLogin.swift`<br>`SelfUninstall.swift`<br>`Uninstaller.swift`<br>`GeneralSettings.swift` |
| CoreAudio / AudioUnit | 6 | `AppVolumeMixer.swift`<br>`AudioInputDeviceManager.swift`<br>`MixerRoutingSupport.swift`<br>`NotchAudioLevelService.swift`<br>`MicMuteService.swift`<br>`RecorderSystemAudioTap.swift` |
| DiskArbitration / disks | 6 | `DiskImageInstallerService.swift`<br>`DiskImageInstallerSupport.swift`<br>`DiskProtectionService.swift`<br>`DiskSampler.swift`<br>`DiskSupport.swift`<br>`UpdateInstallerSupport.swift` |
| Apple Events / Automation | 5 | `Permissions.swift`<br>`MusicLaunchBlocker.swift`<br>`NotchMusicAutomation.swift`<br>`NotchMusicAutomationSupport.swift`<br>`ShellSupport.swift` |
| Vision OCR | 4 | `MediaService.swift`<br>`BarcodeDetector.swift`<br>`ScreenshotEditorController.swift`<br>`ScreenTextService.swift` |
| FSEvents / file watching | 3 | `AgentUsageStore.swift`<br>`WhatsAppDownloadOrganizer.swift`<br>`NotchDownloadService.swift` |
| Bluetooth | 3 | `BluetoothSleepService.swift`<br>`PeripheralBatterySampler.swift`<br>`NotchAccessoryConnectionMonitor.swift` |
| ScreenCaptureKit | 3 | `ScreenshotCaptureEngine.swift`<br>`RecorderCaptureEngine.swift`<br>`WindowPreviewProvider.swift` |
| Keychain / Security | 2 | `FanControlXPC.swift`<br>`AppUninstaller.swift` |
| SQLite / persistence | 1 | `AgentOpenCodeReader.swift` |
| SMC temperature/fan | 1 | `SMCClient.swift` |

## Subprocess commands seen

```
/bin/ps
/usr/bin/env
/usr/bin/hidutil
/usr/bin/killall
/usr/bin/mdfind
/usr/bin/nettop
/usr/bin/osascript
/usr/bin/perl
/usr/bin/pgrep
/usr/bin/pmset
/usr/bin/sudo
/usr/bin/tccutil
/usr/sbin/diskutil
/usr/sbin/lsof
/usr/sbin/system_profiler
pmset disablesleep 0
rm -f \(all)
```