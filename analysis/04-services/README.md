# Service deep dives

One document per domain. Each covers: files, data model, OS mechanisms,
lifecycle/recovery, failure modes, tests and Rust mapping.

| Doc | Features |
|---|---|
| [04-01-windows-spaces.md](04-01-windows-spaces.md) | switcher, dock preview/click, window maximizer/layout, auto quit, Spaces order |
| [04-02-input-mouse-keyboard.md](04-02-input-mouse-keyboard.md) | scroll direction/zoom/linear/smooth, focus follows mouse, mouse acceleration/navigation/buttons/middle click, debounces, snippets, super key, quit protection |
| [04-03-audio.md](04-03-audio.md) | mixer, output switcher, audio priority, mic mute, music blocker, live equalizer, recorder audio tap |
| [04-04-display-energy.md](04-04-display-energy.md) | keep awake, brightness, extra brightness, Bluetooth sleep, fan control |
| [04-05-files-clipboard.md](04-05-files-clipboard.md) | clipboard history, paste plain, Finder cut/paste/rename, shelf, URL cleaner, disk image, cleaner, uninstaller, Homebrew |
| [04-06-capture-media.md](04-06-capture-media.md) | screenshot, screen recorder, media tools, OCR, color picker, camera |
| [04-07-system-monitor.md](04-07-system-monitor.md) | CPU/GPU/memory/network/disk/power/connected devices, sensors, alerts, menu bar metrics |
| [04-08-productivity-island.md](04-08-productivity-island.md) | command bar, radial menu, scratchpad, quick launcher/toggles/quit apps, cleaning mode, Dynamic Island and modules, AI agents, wallpaper |
| [04-09-app-management.md](04-09-app-management.md) | app updates, self-update, Homebrew, port manager, kill process, feedback |
| [04-10-utilities-lifecycle.md](04-10-utilities-lifecycle.md) | launch at login, self-uninstall, bundle migration, settings backup, private files, secure input, selected text, admin shell, thumbnails |

Cross-cutting architecture is in [../02-architecture.md](../02-architecture.md);
the full feature matrix is [../03-feature-catalog.md](../03-feature-catalog.md).
