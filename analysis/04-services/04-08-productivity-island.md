# 04-08 — Productivity, Dynamic Island and agents

Covers: `commandBar`, `radialMenu`, `scratchpad`, `quickLauncher`,
`quickToggles`, `quitApps`, `cleaningMode`, `notch` + its 12 extensions,
`notchAgents`, `wallpaper`.

This is the most UI-heavy document. The services are large partly because they
encode interaction state machines, not because the OS APIs are exotic.

---

## Command Bar (`commandBar`)

Files: `CommandBarService` (3.7k L), `CommandBarCatalog` (1.9k L), `Math`,
`Units`, `Emoji`, `Dates`, `Links`, `FileSearch`, `Menus`, `SystemSettings`,
`ScriptRunner`, `Preferences`, `QueryMemory`, `RowShortcuts`, `Support`;
UI `UI/CommandBar`.

### Behaviour

- A global shortcut opens a floating field. The panel **never activates**, so
  the app the user was in keeps focus; typing/pasting lands at the existing
  caret.
- Closed, it keeps one prepared hidden panel with no polling/observers.
- Modes: search, argument (e.g. a command asking for a number), confirm
  (destructive), uninstall review, Homebrew uninstall confirm, row actions,
  naming, shortcut capture.
- Results are grouped with section titles; pinned rows first; one line preview
  of the selection.
- Key handling: arrows, Return, Tab, Cmd-1…9, Esc, Cmd-K actions, Cmd-P pin,
  Cmd-H hide, Cmd-R rename, Cmd-Delete forget; every row can have its own
  shortcut.
- Input source borrowing: if the user's current input source would turn
  shortcuts into symbols (e.g. ⌥ on some layouts), the bar temporarily switches
  to a Latin layout and restores it on close/quit.
- Search covers:
  - apps (installed + running), windows, files (Spotlight/`mdfind` + a local
    index), clipboard history, snippets, app menu commands, system settings
    panes, quick toggles, feature settings pages;
  - math (expression parser), unit/currency conversion, dates/times, emoji by
    name, colors, URLs, scripts saved by the user;
  - app actions (quit, hide, uninstall, reveal, copy path).
- Row actions: run, open, pin, name/alias, hide, forget, record shortcut,
  uninstall (with leftover review), reveal in Finder.
- Fuzzy scoring: prefix > word-start > subsequence; recency/frequency boost;
  query memory persists usage.
- Destructive actions always confirm; uninstall flows reuse the uninstaller
  service and its leftover checklist.
- Script runner executes user scripts with a bounded process runner and shows
  output; no shell injection from query text.
- File search is bounded and cancellable; results stream in.
- Menus: reads the frontmost app's AX menu bar, flattening items and shortcuts;
  requires Accessibility; yields while the switcher is open.

### Catalog

`CommandBarEntry`:
- id, title, subtitle, icon (SF symbol/app icon/clipboard image/file path/color),
  section, keywords, action, shortcut, `Trouble` (needs setup/permission).
- `CommandBarCatalog.toggleEntries`, `uninstallEntries`, `settingsEntries`,
  `openURL`, `runScript`, `applyBrightness` etc.
- Entries are gated by `AppFeature.isAvailable`; a hub uninstall immediately
  removes its rows/pins (no dangling ids).

### Property to preserve

The panel's non-activating behavior is the whole point. On macOS this requires
an `NSPanel` with `.nonactivatingPanel`, `becomesKeyOnlyIfNeeded`/custom key
handling, and a global event tap/monitor. A normal window would steal focus and
break the "type where you were" contract.

---

## Radial Menu (`radialMenu`)

Files: `RadialMenuService` (1k L), `RadialMenuSupport` (1.2k L),
`RadialNowPlayingService`; UI `UI/RadialMenu`.

### Model

`RadialMenuProfile`:
- id, name, accent color (12 choices), shortcut, mouse button trigger, items,
  preset origin, trackpad-tap flag.
- Multiple profiles; one shortcut/mouse button/trackpad tap opens one wheel.
- Duplicating a profile clears its triggers (one owner per trigger).

`RadialMenuItem` kinds:
- app, file, folder, URL, shortcut (key combo), tool (screenshot, OCR, etc.),
  quick toggle, media key, Now Playing action, submenu.
- Each has title, icon, color, action payload; invalid payloads are dropped on
  decode (`FailableRadialMenuItem`).

### Interaction

- Summoned at the pointer by shortcut, mouse side button, or four-finger
  trackpad tap (shared with middle click).
- Activation mode: press-and-hold (release on the slice to run), toggle (click
  to open, click to run), or both.
- A glass disc with one chip per action, a highlight wedge under the pointer,
  and a hub that names the selection or leads back.
- Submenus open as a second ring/page.
- At rest: only the Carbon hotkey and a pre-warmed hidden panel. Event monitors
  exist only while a wheel is on screen.
- Keyboard: arrows/letters select, Return runs, Esc closes.
- Now Playing integration: play/pause/next/prev/seek/volume, using the
  MediaRemote adapter; availability degrades if unavailable.

Pure: geometry (slice hit-testing), profile sanitization, item validation,
activation-mode decisions. Tests: `RadialFilePickerTests`, `RadialMenu` tests in
`UtilitiesFeatureTests`.

---

## Scratchpad (`scratchpad`)

Files: `ScratchpadService` (0.6k L), `ScratchpadStore`, `ScratchpadSupport`;
UI `UI/Scratchpad`.

- A floating pad for short-lived text; multiple named tabs.
- Autosaves every edit (debounced) to a small document; JSON + text payloads in
  the private folder.
- Markdown preview, supported inline formatting, task checkboxes; export.
- Two presentations: floating panel and inside the island.
- Shortcut toggles; if visible but unfocused, the shortcut focuses instead of
  closing (so one press always lands the caret).
- Pinned mode floats over other apps; otherwise steps aside on outside click.
- Cmd-W closes the selected tab with confirmation when dirty.
- Save failure is surfaced (`saveFailed`) and retried; edits are not silently
  lost.
- No work at rest; one hotkey + hidden panel.

---

## Quick Launcher (`quickLauncher`)

Files: `QuickLauncherService` (0.5k L); UI `UI/QuickLauncher`.

- A floating palette of favorite tools, apps, files and actions.
- Edit mode: add/remove/reorder; flow layout.
- Search/filter; Return runs the first match.
- Esc closes the card before leaving edit mode.
- On-demand; no polling.

## Quick Toggles (`quickToggles`)

Files: `QuickTogglesService` (0.5k L) + support; UI `UI/MenuPanel/QuickTogglesSection`.

Actions (verified order): dark mode, keyboard light, mic mute, empty Trash, quit
all apps, eject disks, hidden files, desktop icons, lock screen, display off,
screen saver.

- Read current state on demand (never observe): appearance via the WindowServer
  switch, Finder flags via `defaults`, etc.
- Each action reports running/failed/needsPermission; the row turns into a
  permission prompt when Automation consent is missing.
- Empty Trash and some Finder actions need Automation→Finder.
- Eject uses DiskArbitration/`NSWorkspace`; quit all uses the quit-apps flow.

## Quit Apps (`quitApps`)

Files: `QuickTogglesService` + `QuitAppsPanelController`; UI panel.

- Lists every open app; quit one/all/all but front.
- Exceptions list; unsaved-change dialogs still appear (normal terminate).
- Two global shortcuts: quit all, quit all except front.
- On-demand panel; no background work.

## Cleaning Mode (`cleaningMode`)

Files: `CleaningModeManager`, `CleaningUnlockCounter`,
`CleaningMouseReleaseGate`; UI `UI/CleaningMode`.

- Locks the keyboard via a HID-level event tap that swallows key events
  (including brightness/media/volume), so the user can wipe the keyboard.
- Mouse remains usable; an overlay explains the state.
- Unlock: press Escape five times in a row (auto-repeat ignored, other keys
  reset, long pause resets), or click Unlock on the overlay.
- If Accessibility is missing, the tap cannot be created, so it refuses to lock
  (never strand the user).
- `CleaningUnlockCounter` is a pure state machine; `CleaningMouseReleaseGate`
  prevents a click that started before the lock from unlocking accidentally.
- Avoids locking during a system modal/secure input; screen lock/watchdog
  releases the lock.

Tests: `KeyboardFeatureTests`, `CleaningMode` tests in `UtilitiesFeatureTests`.

---

## Dynamic Island (`notch` + extensions)

Files: `Services/Notch/` (50 files, 22.4k L) + `UI/Notch/` (41 files, 14.9k L).
This is the largest subsystem in the app.

### Window host

`NotchWindowHost` + `NotchPanel`:
- A borderless, non-activating `NSPanel` at a high level, transparent, no shadow,
  dark aqua, never released on close.
- `collectionBehavior` uses the "stationary overlay" combination so it stays put
  when the desktop is revealed (files can be dropped on it) and slides with the
  desktop between Spaces; it joins all Spaces/fullscreen apps.
- Geometry:
  - on a notched Mac, wraps the physical notch and uses the menu bar band;
  - on other Macs, a simulated notch with configurable width/height;
  - per-display geometry, menu bar height, safe areas;
  - the panel is sized to the transition bounds; Core Animation moves the
    silhouette independently of SwiftUI layout and the run loop.
- States: resting (small pill), expanded (activity), hover, fullscreen, Mission
  Control hidden, screen locked, display asleep, capturing.
- Mission Control: detects the overview, hides/conceals the panel, restores
  afterwards (polls the window server; no fixed sleeps).
- Fullscreen: hides when a fullscreen app owns the screen (configurable).
- Multi-display: moves to the active display; hides on the non-active one.
- Frame changes while visible are done by ordering the panel out, moving, then
  ordering in, to avoid the window server sliding pixels.
- The island is deliberately excluded from its own captures; visible island
  content can appear in user screenshots if the preference allows.

### Modules (verified `NotchModule`)

`controls`, `mixer`, `music`, `clipboard`, `captures`, `files`, `system`,
`tools`, `calendar`, `notifications`, `timer`, `camera`, `downloads`,
`scratchpad`, `agents`, `watch`.

Each module is gated by its feature's availability and a hidden-modules string
(`notchHiddenModules`). The resting island shows a chosen activity; the expanded
island pages through sections with keys/shortcuts.

- **controls**: brightness, volume, keyboard light, mic, keep awake, etc.
- **mixer**: the volume mixer rows in the island.
- **music**: now playing, artwork, progress, queue, shuffle/repeat, output;
  MediaRemote adapter; optional lyrics and live equalizer.
- **clipboard**: recent entries, search, paste.
- **captures**: recent screenshots/recordings, quick capture buttons.
- **files**: shelf/files drop target, recent files.
- **system**: CPU/GPU/memory/network/disk/power compact readouts.
- **tools**: quick launcher/toggles/scratchpad shortcuts.
- **calendar**: upcoming events/month (EventKit).
- **notifications**: mirrors banners via AX; can open the original action/hide.
- **timer**: countdowns, alarms, multiple timers.
- **camera**: camera preview.
- **downloads**: chosen Downloads folder watcher with progress.
- **scratchpad**: scratchpad inside the island.
- **agents**: AI usage/limits/live sessions.
- **watch**: OCR watch on a chosen screen area.

### Music pipeline

- `NotchMusicService` polls/observes the system Now Playing session through the
  `NowPlayingAdapter` dylib loaded by perl (MediaRemote private API).
- It normalizes title/artist/album/duration/elapsed/rate/artwork, settles the
  playback position across player updates, and exposes supported commands.
- Queue: `MRMediaRemoteRequestNowPlayingPlaybackQueueForPlayerSync` and friends.
- Playback commands: MediaRemote where possible; per-app AppleScript for players
  that require Automation; only declared commands are used.
- Preferred player selection, browser video support, artwork caching (bounded,
  in-memory), Firefox/Zen artwork lookup (optional network).
- Lyrics: local import + optional LRCLIB/MusicBrainz lookup (bounded, in-memory,
  cancelled on hide/change).
- Equalizer: process tap (audio) → FFT bands → animated bars.

### Notifications mirroring

`NotchNotificationReader` reads the Notification Center AX hierarchy:
- new banners, app, title, body, actions;
- can press the original action and optionally hide the original banner;
- requires Accessibility; no Notification permission for reading.
- deduplicates, respects Focus/Do Not Disturb where readable, and never stores
  content beyond the session.

### Calendar

- EventKit full access (read-only use), next events, month view, all-day events,
  calendars selection; permission requested on demand; content stays local.

### Timers

- `NotchTimerService`: countdowns with pause/resume, multiple timers, local
  notification on completion, ruler UI, persistence across relaunch.

### Downloads

- A security-scoped bookmark to a chosen folder; watches top-level changes;
  shows progress/completed items; never scans other folders.
- Requires Files & Folders; bookmark excluded from backups.

### Watch

- Select a screen area; periodically capture (Screen Recording) and compare;
  notify on change; optional OCR (`NotchWatchService` + Vision); stops when
  hidden/disabled.

### Mascot

- Animated companion drawn with Core Animation; blinks, visits, reacts to
  activity; positioned around the island; can hide during captures; no network.

### Attachments/accessories

- Bluetooth accessory connection/battery alerts (`NotchAccessory*`).
- File drop on the island (shelf integration).
- Quick access container for hover controls.

### Port warning

The island is not a single feature; it is a windowing/animation framework plus
16 modules, each with its own feature gate. Port it **last**, after the menu
panel, capture, audio, clipboard and monitor exist. Start with a static notch
pill and one module (timer or music), then grow.

---

## AI agents (`notchAgents`)

Files: `Services/AgentUsage/` (18 files, 5.8k L).

### Providers

`AgentProvider`: Claude Code, Codex, GitHub Copilot, OpenCode.

### Sources (all local, read-only)

- **Claude Code**: `~/.claude/projects` (or `~/.config/claude/projects`), or a
  user-selected profile folder; JSONL session logs. Reads only token counts,
  model names, timestamps, session ids, recorded costs, project folder names.
  Prompts/replies/tool output are never decoded into stored data.
- **Codex**: `~/.codex` (or a separate `CODEX_HOME`), JSONL events; token usage,
  model, plan limits, banked resets.
- **GitHub Copilot**: `~/.copilot/session-state/.../events.jsonl`; session
  context, turn boundaries, cumulative model counters; ignores content.
- **OpenCode**: `~/.local/share/opencode/opencode.db` (SQLite, read-only, plus
  WAL), last 13 weeks; the SQL selects only role/state/type/token/cost fields so
  message content never leaves SQLite.

### Incremental reading

- `AgentLogCursor` stores path + byte offset + checksum in a private cache file
  (path includes home/project paths).
- File watcher (FSEvents/DispatchSource) + a 2 s poll for logs open in the last
  30 min; a 30 s tick for live state; publish coalesced at 1 s; progress saved
  every 5 min and on quit/pause.
- On launch, only bytes appended since the cursor are read. A corrupt/changed
  file resets its cursor and is read from the start.
- OpenCode is re-read each launch, in memory only; its rows are not archived.

### Model

- `AgentTokens` (input excluding cache, output including reasoning, cache
  read/write, total).
- `AgentUsageRecord`: date, model, project, session, requests, tokens, cost,
  savings, reportedCost.
- `AgentLimits` / `AgentLimitWindow` (session/weekly/other, percent, reset time,
  source).
- `AgentLiveSession`: a turn currently working, with tokens/cost/project.
- `AgentUsageSnapshot`: aggregated day buckets (13 weeks), totals, plan, limits,
  live sessions, per-provider breakdown.

### Pricing

- Bundled `Resources/agent-prices.json` + optional daily fetch from this
  project's raw GitHub (only while "keep prices up to date" is on).
- Cost = tokens × list price; provider-reported cost wins when present.
- Unknown models: OpenCode's recorded cost is used; otherwise no cost.
- Requests use an ephemeral session, no cookies, reject redirects.

### Plan limits

- Claude: runs Claude Code's own CLI briefly (discovered from common paths),
  asks for account limits; only percentages/reset times are kept. Honors the
  profile's proxy/opt-out env. Backoff up to 30 min on failure; nothing offline.
- Codex: limits from session logs / server; banked resets can be used.
- Copilot: no plan limits; token totals update when shutdown metrics arrive.

### Privacy invariants

- Never read prompts/replies/tool output/file contents into stored data.
- Never use a sign-in, token or keychain item.
- Account identifiers/emails are not written to the archive.
- Turning the section off deletes the cache file; Time Machine excludes it.
- Only a whitelist of environment variables is passed to the Claude CLI.

Tests: `AgentClaudeServerTests`, `AgentCodexResetTests`, `AgentUsageArchiveTests`,
`AgentUsageReadTests`, `AgentUsageSummaryCacheTests`, `CopilotAgentTests`,
`HarnessReaderContractTests`, `NotchAgentTests` (3.3k L).

**Port note:** this is a self-contained data pipeline with no privileged APIs.
It is a good candidate for an early Rust crate (SQLite + JSONL + serde + pricing)
that can run and be tested on any OS with fixture logs.

---

## Wallpaper (`wallpaper`)

Files: `WallpaperService` (0.7k L), `WallpaperStore`, `WallpaperSupport`; UI
`UI/MenuPanel/WallpaperSection`.

- Sources: Apple's built-in stills + user bookmarked images/folders.
- Gallery with thumbnails; filters (light/dark, colors, resolution), exclusions.
- Apply to all displays or one; sets the desktop picture via `NSWorkspace`.
- `WallpaperAgent` store: applying "all" writes the system wallpaper store, not
  just the current Space.
- Security-scoped bookmarks for own images; start/stop accessing; excluded from
  backups.
- Thumbnail cache bounded; scans publish only while the gallery is open and only
  the latest scan wins.
- Cloud-only images can require a download; handled without blocking.
- Restores nothing on quit (wallpaper is a user choice, not a temporary state).

---

## Rust mapping

| Need | Crate / FFI |
|---|---|
| Non-activating panels / overlays | `objc2-app-kit` (`NSPanel`, `NSWindow`, `NSView`) |
| Core Animation | `objc2-quartz-core` (`CALayer`, `CAAnimation`) |
| Menu bar / status item | `objc2-app-kit` |
| AX menu reading / typing | `accessibility`/`accessibility-sys` + `core-graphics` for key posting |
| Clipboard/images | `objc2-app-kit` `NSPasteboard`, `image` |
| Files/search | `std::fs`, `mdfind` subprocess, `notify`/`fsevents` |
| SQLite (OpenCode) | `rusqlite` (read-only, WAL) |
| JSONL logs | `serde_json` + `bstr`/`memchr` streaming |
| FSEvents | `notify`/`fsevents` |
| Network (prices/lyrics) | `reqwest` + `tokio` |
| EventKit / notifications | `objc2-event-kit`, `objc2-user-notifications` |
| Wallpaper | `objc2-app-kit` `NSWorkspace.setDesktopImageURL` |
| MediaRemote | private dylib + perl trick, or per-app AppleScript |
| Lyrics | `lrclib`/MusicBrainz HTTP + `serde` |

**Order:** command bar (search/catalog is pure and testable) → scratchpad →
quick toggles → radial menu → agent usage → island shell + one module → the rest
of the island. The island's window host is the hardest part; do not start there.
