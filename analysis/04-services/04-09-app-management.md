# 04-09 — App management, updates and processes

Covers: `appUpdates`, `homebrew` (summary), `uninstaller`/`cleaner`
(cross-reference), the **self-updater** (not a feature), `portManager`,
`killProcess`, `feedback`, `diskImageInstaller` (cross-reference).

---

## App updates (`appUpdates`)

Files: `AppUpdatesService` (0.9k L), `AppUpdatesSupport` (1.0k L),
`AppUpdateFeedSupport` (0.3k L), `AppUpdateFeedLoader`; UI
`UI/AppUpdates/AppUpdatesListView` + Settings + panel.

### Sources

| Source | How | What it can do |
|---|---|---|
| Package manager | `brew outdated --cask`, installed cask records | Install in place (`brew upgrade --cask`) |
| App Store | `itunes.apple.com/lookup` / `uclient-api.itunes.apple.com` with store IDs | Open the store page / `mas`-style handoff |
| Online catalog | public update feed declared in the app (Sparkle appcast, GitHub releases, custom JSON) | Open the app's own updater |

### Item model

`Item`: id (`source:token`), source, name, installed/latest version, token,
bundle path, store page, bundle id. Only package-manager rows are installable
in place; online rows are informational/opened.

### Version comparison (pure, heavily tested)

- `versionCore`: trim, drop a leading `v`, drop a package revision after a comma.
- `isUncomparable`: empty or `latest` → never report.
- `compare`: split on non-alphanumeric; numeric parts compare numerically
  (leading zeros ignored, arbitrary length); missing parts count as zero
  (`1.2 == 1.2.0`); words/numbers split into runs so `beta10 > beta9`;
  case-insensitive text tie-break; antisymmetric.
- `isNewer` uses `versionCore`.

### Finding real updates

- Package receipts can outlive an app removed by hand or be stale; a row only
  survives if the app bundle is still on disk, and the **bundle's** version is
  truth. Casks only, not pinned, not ignored; must match exactly one app bundle.
- Store candidates: only apps actually installed from the store, minus paths
  already covered by the package source, so no duplicate rows and no unnecessary
  identifiers sent.
- Online catalog entries are matched by bundle id, app name, minimum OS and
  exact OS constraints; unsupported-OS entries are not offered.
- Merge order: package manager, App Store, online; dedupe by bundle id/path.
- Update rules: skip a specific version or stop checking an app; stored as JSON
  with bundle id + display name + optional version; sanitized (non-empty id, no
  slashes/whitespace, comparable version).

### Scheduling and notifications

- Nothing runs at rest unless a background check is enabled.
- Frequencies: off/daily/weekly/monthly; next check computed; app activation or
  panel open can trigger a check sooner.
- A one-time notification per new version when Notifications is granted.
- `AppUpdatesSupport.nextCheck`/`shouldCheck` are pure.

### Install / handoff

- Selected package rows → `brew upgrade --cask <token>` with streaming output;
  cancel supported.
- Store rows → open the App Store page.
- Online rows → open the installed app (its own updater decides).
- After a managed upgrade, rescan and refresh receipts; a failed upgrade reports
  the command's output.
- Updates require App Management for apps installed by another developer;
  without it macOS blocks the write and the row explains.

### Tests

`AppUpdatesTests`, `AppUpdateRulesTests`, `AppUpdateHandoffTests`,
`AppUpdateFeed` tests, `UpdateFeatureTests` (2.2k L),
`AppManagementFeatureTests` (7.4k L).

---

## Self-updater (not a feature; `UpdateService`)

Files: `UpdateService` (0.6k L), `UpdateInstallerSupport` (0.2k L),
`UpdateServiceSupport`, `UpdateShowcaseMedia`.

### Check

- GitHub Releases API for `vorssaint/vorssaint-utils`; includes prereleases only
  if the beta channel is on (default on for beta builds).
- Compares the tag with `CFBundleShortVersionString` using the same numeric
  version comparison; picks the DMG asset; records its advertised size.
- Automatic check ~6 s after launch, then hourly; manual check anytime;
  developer builds simulate 9.9.9 instead of updating.
- Release notes (Markdown) are fetched and shown **before** download in a
  What's New preview.

### Download and install

- Bounded `URLSession` download (size cap from the release asset); progress
  state; cancel.
- Writes a temp DMG, verifies size, then launches a detached shell installer:
  1. wait for the app pid to exit (poll 0.3 s);
  2. `codesign -v --strict` the DMG against the team ID;
  3. `hdiutil attach` to a private mountpoint;
  4. find the `.app` at the root, stage a full copy **before** removing the old
     app (so a mid-copy failure never leaves no app);
  5. atomically swap the bundle, preserving the folder/name;
  6. remove quarantine, detach, delete the DMG;
  7. relaunch as the original user (not root).
- Write-ahead markers name the failing step (`fail-dmg-verify`, `fail-mount`,
  `fail-no-app-in-dmg`, …); only a finished run promotes `.progress` to the real
  result file. The app reads the marker on next launch and shows a precise error.
- If the app lives in an immutable/read-only location or the install needs
  admin, an elevated AppleScript path is used (SecurityAgent prompt attached to
  the app, brought to front).
- The installer is careful about root/symlink attacks: marker directory owned by
  the user, drop privileges before writing, `launchctl asuser` to relaunch.
- Because the signature/identity stays the same, TCC grants survive updates.

**Port implication:** this is a template for Rust self-updates. Reuse the
write-ahead marker/atomic swap design; do not `rm -rf` the old app before the new
one is staged.

---

## Homebrew manager (`homebrew`)

Files: `HomebrewManager`, `HomebrewSupport`, `HomebrewEnvironment`.

- Finds `brew`, sanitized env, no root.
- Search formulae/casks; installed/outdated; install/uninstall/upgrade; cancel;
  stream output.
- Dependency graph/order; refuses unsafe removals.
- Ownership: cask → app bundle mapping so the uninstaller can delegate.
- Popularity from `formulae.brew.sh` analytics; cached.
- Untrusted tap prompt; terminal fallback for interactive operations; shell
  configuration status/undo.

Already detailed in [04-05](04-05-files-clipboard.md#homebrew-manager-homebrew).

---

## Port manager (`portManager`)

Files: `PortManagerService` (85 L) + `PortManagerSupport`.

- Runs bounded `lsof -nP +c0 -iTCP -sTCP:LISTEN -F pcnPT`.
- Parses fields: pid, command, protocol, port, address, state.
- Resolves process start time via `proc_pidinfo` so a PID reused after refresh is
  not killed by mistake; a row only gets a kill action when its identity is
  stable across the snapshot.
- Wildcard binds (`0.0.0.0`, `::`) are not destinations; address family is
  preserved.
- Filter by port/process/pid/address; refresh on demand.
- Terminate delegates to `KillProcessService` (so protected-process rules apply).
- `lsof` exit 1 (no sockets / warnings) is a clean empty result; a negative
  status (timeout) is an infrastructure failure.
- Kill Process must be installed to terminate (port manager has no kill UI of its
  own).

---

## Kill process (`killProcess`) — beta

Files: `KillProcessService` (0.5k L) + `KillProcessSupport`; UI
`UI/KillProcess` + Settings + Command Bar rows.

- Lists processes via `ps`/`libproc` with pid, ppid, name, path, CPU%, memory,
  isRegularApp, bundle URL, start time.
- Protected processes: launchd, kernel, WindowServer, loginwindow, this app,
  system-critical helpers; cannot be killed; the UI explains.
- Identity = pid + kernel start time (microseconds), not pid alone. A stale row
  refuses to act (`stale`).
- Actions: terminate (SIGTERM), force kill (SIGKILL), kill tree (descendants),
  kill all, restart (terminate then reopen the app bundle).
- Admin-required processes → authenticated kill via AppleScript/admin shell;
  serialized.
- Grouping: fold helper processes under their responsible app
  (`ResponsibleProcess`), show a grouped count.
- Cache fresh for 3 s; refresh in background; never samples while the page is
  closed.
- Sort by CPU/memory/name/pid; stable tie-break by pid.
- Command Bar exposes the same cache (no double `ps`).
- `KillProcessSupport` defines protected names/paths and safe boundaries.

---

## Cleaner / Uninstaller

Covered in [04-05](04-05-files-clipboard.md#cleaner-cleaner) and
[04-05](04-05-files-clipboard.md#uninstaller-uninstaller). The app-management
surface is shared: the uninstaller and cleaner both reuse
`UninstallerSupport.FileIdentity`, Homebrew ownership and the Trash API.

---

## Feedback (`feedback`, part of About)

Files: `FeedbackService` (0.1k L); UI `UI/Feedback`.

- Bug/feature form; optional diagnostics: app version/build, macOS version, Mac
  model (`hw.model`), language, beta flag, update channel.
- POSTs JSON to `https://screenshots.vorssaint.com/v1/feedback` over HTTPS with
  an ephemeral session (no cookies/cache).
- Errors: unavailable, rate-limited, rejected, invalid response; the UI keeps the
  text so nothing is lost.
- No account, no automatic sending; the user presses Send.
- The exact diagnostics are shown before sending (transparency).

---

## Rust mapping

| Need | Crate / FFI |
|---|---|
| GitHub releases | `reqwest` + `serde` |
| Version compare | `semver` is too strict for these tags; port the numeric/word algorithm |
| DMG mount/eject | `hdiutil` subprocess, `codesign` subprocess |
| Bundle swap | `std::fs` + atomic rename + `open` |
| Homebrew | `std::process::Command`, streaming |
| App Store lookup | `reqwest` |
| `ps`/`libproc` | `libproc` FFI or `ps` parsing; `sysinfo` fallback |
| `lsof`/ports | `lsof` subprocess or `libproc` socket info |
| Notifications | `objc2-user-notifications` |
| Trash | `NSFileManager.trashItem` via `objc2-foundation` |

**Safety invariants:** never identify a process by pid alone; never delete an app
bundle before the replacement is staged; never trust a downloaded DMG without a
signature check; never run the installer as root without dropping back to the
user for relaunch/marker writes.
