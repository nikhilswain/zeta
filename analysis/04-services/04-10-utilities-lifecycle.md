# 04-10 — Cross-cutting utilities and lifecycle

These are the small services that everything else depends on. They are easy to
overlook and expensive to retrofit, so they belong in the first Rust milestone.

Covers: launch at login, self-uninstall, bundle migration, settings backup,
private file store, secure input, selected text, assistive typing, transient
paste, process identity/responsibility, detached processes, Spotlight names,
system info, thumbnails, and the admin shell.

---

## Launch at login (`LaunchAtLogin`)

Files: `LaunchAtLogin` (0.1k L) + `LaunchAtLoginSupport`.

- `SMAppService.mainApp.register/unregister`.
- Stores the user's **wish** (`launchAtLoginWanted`) separately from the system
  registration, because macOS can lose or require approval for the item.
- Startup repair:
  - if the user wanted it on and the system lost it → register again;
  - if the user enabled it in System Settings → adopt as the wish;
  - never turn it off at startup.
- `requiresApproval` is surfaced as an error with a link to System Settings.
- Refuses when the app runs from a read-only/immutable location (cannot survive
  a relaunch).
- All reads/changes run on a serial background queue because Service Management
  can stall; completion returns on main.
- Turning the toggle off unregisters, but an error unregistering an already-gone
  item is not surfaced (end state is what the user asked for).

**Rust:** `SMAppService` via `objc2-service-management`. Keep the wish/registration
split and the serial queue.

---

## Self-uninstall / clear permissions

Files: `SelfUninstall` (0.3k L), `Support/Uninstaller`, `Tools/uninstall.sh`.

- "Clear all permissions" must stop every input interceptor **before** revoking
  Accessibility. If a tap is live while the grant is revoked, the callback can
  hang on an AX call and freeze input machine-wide.
- Steps:
  1. suspend input interceptors (main thread);
  2. restore `pmset disablesleep` / Spaces order;
  3. detach launch-at-login;
  4. remove the scoped sudoers rule (may show one admin prompt);
  5. `tccutil reset` every service for this bundle id (constant, not user input);
  6. refresh permissions and re-sync features.
- "Uninstall completely" additionally:
  - removes `~/Library/Preferences/<id>.plist`,
    `~/Library/Saved Application State/<id>.savedState`,
    `~/Library/Application Support/<id>`, `~/Library/Caches/<id>`,
    `~/Library/HTTPStorages/<id>*`;
  - empties the app's own TCC entries;
  - moves the app bundle to the Trash (reversible), then quits.
- Every path is built from this app's constant bundle id; nothing else is
  touched.
- A failure at any step stops before further deletion and reports why; the app
  remains usable.

**Port note:** this is the inverse of install. It must know every path and system
registration the port creates, including the helper LaunchDaemon and its plist.

---

## Bundle migration

Files: `Core/BundleMigration`.

- Older builds had a different app/bundle name. On launch, if the old bundle is
  present, the app renames it on disk (or retires it) and relaunches under the
  new name.
- Runs before preferences/services; returns true when it is quitting to relaunch.
- Uses a detached shell script (wait for pid, move, reopen) like the self-updater.
- If the rename fails, the app continues in place rather than losing data.

This matters for a Rust port only if importing settings from an installed
Vorssaint: read the old defaults domain/paths, don't rename the user's app.

---

## Settings backup (`SettingsBackup`)

Files: `Services/SettingsBackup`, `Core/SettingsBackupSupport`.

- Versioned JSON file with:
  - format version, app version;
  - all portable defaults (registered keys);
  - feature availability;
  - complex JSON models (snippets, radial profiles, recorder presets, etc.).
- Explicit **exclusions**:
  - machine-specific folder bookmarks (Downloads, wallpaper, recorder/screenshot
    save folders, watermark logo);
  - agent profile paths;
  - DDC write-only/forced-software paths;
  - login item / TCC state;
  - clipboard history content, shelf payload files, caches.
- Import validates the format, applies only known keys, re-runs migrations, and
  relaunches for a clean state.
- CLI modes `--export-settings <path>` / `--import-settings <path>` run before
  `Defaults.register()` and app launch, so a backup can be applied to a broken
  install.
- Portable JSON presets (recorder editor presets) are encoded/decoded separately
  with migration.
- Coordinated read/write; atomic replace; a malformed file is rejected without
  touching current settings.

**Rust:** `serde` structs + `serde_json`, versioned `schema_version`, a strict
allowlist, and the same CLI-before-GUI entry point.

---

## Private file store

Files: `Services/PrivateFileStore`.

- Container: `~/Library/Application Support/<bundle id>`.
- Directory permissions 0700; atomic writes; owner-only.
- `createDirectory` tightens every directory between the target and the
  container (existing dirs may have looser umask).
- No world-readable files; no symlink following for security-sensitive writes.
- Used by clipboard images, shelf payloads, scratchpad, recorder takes,
  agent archive, screenshot cache.

**Rust:** `std::fs` + `PermissionsExt::set_mode(0o700)`, `OpenOptions` with
`O_NOFOLLOW` where appropriate, `tempfile` + atomic rename.

---

## Secure input

Files: `Core/SecureInputMonitor` (0.1k L), `SecureInputSupport`,
`SecureInputWatch`.

- macOS has no notification for Secure Event Input changes; it must be polled
  (`IsSecureEventInputEnabled`).
- The monitor reports the app that was active when it turned on (the only lead),
  and can bring that app forward so the user can dismiss its password field.
- Polling only while a visible surface demands it (Settings open, a feature that
  shows the state); 2 s interval.
- `SecureInputWatch` is a smaller callback wrapper used by input features to
  suspend themselves while secure input is on (never swallow/transform
  passwords).
- No Accessibility → no holder resolution, but polling still works.

**Port:** raw Carbon/HIToolbox `IsSecureEventInputEnabled`; keep the demand-based
polling and the suspension contract for every keyboard tap.

---

## Selected text

Files: `Services/SelectedTextReader`.

- Reads the focused app's selection through Accessibility only — never copies to
  the clipboard.
- App-level `AXUIElementCreateApplication(pid)`; set a 0.35 s timeout on the app
  and the focused element (a system-wide timeout would apply to the whole
  process).
- First tries `kAXSelectedTextAttribute`; then `AXSelectedTextMarkerRange` +
  `AXStringForTextMarkerRange` for web views.
- Focused text range support for replacing a selection, with UTF-16 ranges and a
  bounded whole-value read for short fields.
- Blocking; callers run it off-main.

Used by snippets, command bar, URL cleaner, text tools.

---

## Assistive typing

Files: `Services/AssistiveKeyboard`.

- Types text at the caret by posting keyboard events (or pasting for large text),
  with the correct keyboard layout and modifiers.
- Detects whether the current process is trusted for Accessibility; caches the
  AppKit process lookup.
- Used when synthesizing shortcuts/menu actions; avoids leaving modifier keys
  down.

---

## Transient paste

Files: `Services/TransientPaste`.

- Writes to the pasteboard with a marker that says "temporary", pastes, then
  restores the previous contents.
- Clipboard history recognizes the restore (3 s window) and does not record it.
- Used by paste-as-plain-text, snippets, command bar, Finder image paste.
- Restores all original types, not just text.

---

## Process identity and responsibility

Files: `Services/ResponsibleProcess`, `Services/InstalledApps`,
`Services/SpotlightNames`, `Services/SystemInfo`.

- `ResponsibleProcess`: resolves the "responsible" app for a helper process
  using `responsible_pid`/`proc_pidinfo`; used to group mixer/CPU/network rows
  and exceptions.
- `InstalledApps`: enumerates `/Applications`, `~/Applications`, system apps;
  bundle id, name, version, icon, path; filters Apple/system/own app.
- `SpotlightNames`: `mdfind`/metadata for display names and app lookup.
- `SystemInfo`: macOS version, model identifier (`hw.model`), architecture,
  uptime, hostname.

---

## Detached process / admin shell

Files: `Services/DetachedProcess`, `Services/ShellSupport`, `SudoersSupport`.

- `DetachedProcess.spawn`: starts a process in its own session so it outlives the
  app (used by relaunch/self-update/uninstall). Waits for readiness before the app
  terminates.
- `Shell.run`: bounded subprocess via `BoundedProcessRunner` (timeout 5 s,
  output cap 4 MB, termination handler, kill after grace).
- `AdminShell`: `do shell script … with administrator privileges` through
  `osascript` or in-process `NSAppleScript`; serialized so prompts don't stack;
  brings the app forward first so the dialog is visible.
- `Sudoers`: installs a NOPASSWD rule restricted to `pmset disablesleep 0/1`;
  validates the rule, migrates old names, removes on uninstall; may prompt once.

**Port:** use `std::process::Command` with `pre_exec`/`setsid` for detached
processes; keep the bounded runner. For admin, AppleScript remains the simplest
path; a privileged helper is safer for repeated operations.

---

## Thumbnails and media helpers

- `ImageThumbnailer`: QuickLook/ImageIO thumbnails with a bounded cache.
- `VideoThumbnailer`: AVAssetImageGenerator first frame.
- `ColorValue`: sRGB ↔ HEX/RGB/HSL/SwiftUI, parsing and formatting.
- `AppKitExtensions`: small NSImage/NSColor helpers.
- `EventTimestamp`: converts CGEvent timestamps to nanoseconds/seconds.
- `OwnKeyEvent`: identifies events this app posted.
- `Notifier`: UNUserNotificationCenter wrapper with permission checks.

---

## Notifications

`Notifier`:
- Posts local notifications (keep awake end, battery, monitor alerts, updates).
- Checks authorization; never prompts from a background path.
- Uses a delegate to show banners even when the app is frontmost (optional).
- One notification per episode; identifiers prevent duplicates.

---

## Rust mapping

| Utility | Crate / FFI |
|---|---|
| Launch at login | `objc2-service-management` |
| TCC reset / removal | `tccutil` subprocess, `std::fs` |
| Settings backup | `serde`, `serde_json`, versioned schema |
| Private files | `std::fs` + `PermissionsExt`, `tempfile` |
| Secure input | Carbon `IsSecureEventInputEnabled` FFI |
| Selected text | `accessibility`/AX FFI |
| Typing | `core-graphics` `CGEvent` posting |
| Transient paste | `objc2-app-kit` `NSPasteboard` |
| Responsible process | `libproc` `proc_pidinfo` |
| Spotlight | `mdfind` subprocess or `MDQuery` |
| Detached process | `std::process` + `setsid`/`pre_exec` |
| Admin shell | `osascript` subprocess or privileged helper |
| Notifications | `objc2-user-notifications` |
| Thumbnails | `objc2-quick-look-thumbnailing`/ImageIO, `objc2-av-foundation` |

These utilities have almost no UI, so they are ideal first Rust crates and can be
tested on macOS without building the full app.
