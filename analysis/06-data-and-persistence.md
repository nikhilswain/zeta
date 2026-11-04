# 06 — Data, persistence and privacy classes

The upstream has **no database for its own state**. It uses two stores:

1. **`UserDefaults`** for settings and small JSON models (909 key constants).
2. **`~/Library/Application Support/<bundle-id>`** for files, images and
   archives, with 0700 directories and atomic writes.

A read-only SQLite database is used only to read OpenCode's logs. There is no
account, no telemetry, no cloud sync.

---

## `UserDefaults`

### Scale

| | |
|---|---:|
| `DefaultsKey` constants | 909 |
| Translation strings (not settings) | ~59k lines |
| Registered defaults | `Defaults.register()` |
| Complex JSON models stored as one key | snippets, radial profiles, clipboard history, shelf items, command bar usage/links/shortcuts, recorder presets, update rules, agent account lists, fan resume, etc. |

### Key families (verified by prefix/comment)

- App: `appLanguage`, `appAppearance`, `liquidGlassEnabled`, onboarding/update
  markers, `featureHubKeptFeatures`, `startupDidNotFinish`, launch at login.
- Features: `feature.<rawValue>` (availability for all 79), plus each feature's
  `*Enabled` keys.
- Keep awake: durations, battery limit, automations, shortcuts, icons,
  clamshell/dimming, recovery markers.
- Scroll/mouse/keyboard: direction, smoothing, linear, acceleration, navigation,
  buttons, middle click, debounce, snippets, super key, quit protection,
  exceptions.
- Windows: switcher rules/scope/search, Dock preview/click, layout, gestures,
  edge zones, maximize exclusions, Spaces.
- Clipboard/files: history limits/layout, ignored apps, auto-clear, shelf,
  Finder cut/paste, URL rules, disk image.
- Audio: per-app volumes/routes, hidden apps, output/input priority, headphone
  behavior, mic mute, music block.
- Display: per-display brightness, DDC write-only paths, extra brightness,
  keyboard light, gamma/restore journals.
- Monitor: section visibility/order, metric styles, alerts, sampling, fan
  control curves/recovery.
- Capture: screenshot defaults, tools/order, blur/backdrop/watermark presets,
  recorder options/presets/paths, recent captures.
- Notch: modules visibility/order, geometry, behavior, music/lyrics/agents/
  calendar/notifications/timer/downloads/watch/mascot settings.
- Command bar/radial/scratchpad/quick tools: bindings, pins, profiles, documents.
- Updates: auto-check, beta channel, rules, announcement IDs.
- Security/privacy: agent profile paths, bookmarks, exclusions.

### Registered defaults

`Defaults.register()` installs a default for every key so `object(forKey:)`
returns a value before the user touches anything. The app relies on the
**persistent domain** (`persistentDomain(forName:)`) to tell "never saved" from
"saved off" — this is how first-install enabling works.

**Rust port:** do not read `defaults` ad hoc. Define a typed `Settings` struct
with serde defaults, plus a `RawDefaults` reader for migration. Keep a table of
`key -> type -> default -> portability` so backup/import and migrations are
generated, not hand-written.

### Complex JSON models and where they live

| Model | Key | Notes |
|---|---|---|
| Snippets | `textSnippets` | JSON array; ids stable |
| Snippet library | `snippetLibrary*` | sections/order |
| Radial items/profiles | `radialMenuItems`, `radialMenuProfiles` | versioned, fail-soft decode |
| Clipboard history | `ClipboardHistory.json` file | plus images |
| Shelf items | `shelfItems` + files | 200 leaves/200k chars/depth 4 |
| Command bar usage/links/shortcuts | several keys | JSON, bounded |
| Recorder presets | `recorderEditorPresets` | JSON, portable |
| Update rules | `appUpdateRules` | bundle id + name + version |
| Agent accounts | `codexAccounts`, `claudeProfile` | paths/ids; path excluded from backup |
| Fan resume | `fanControlResume*` | JSON, recovery |
| Mouse acceleration journal | `MouseAccelerationRecovery.json` | file |

### Migrations

The code contains explicit migrations for:

- old bundle names/paths (`BundleMigration`);
- saved app volumes (gain → slider position);
- silent headphone-disconnect volume (legacy 0 → 25%);
- panel layout/section order/collapsed sections;
- feature availability splits (e.g. scroll horizontal copying vertical once);
- earlier sudoers rule names;
- Recorder preset schema and JSON shapes;
- backup format versions.

Each migration is idempotent and usually guarded by a marker key. A Rust port
that imports a user's settings must run the same migrations or refuse to import
unknown versions.

---

## Application Support layout

Container: `~/Library/Application Support/<bundle-id>/` (0700).

Verified files/directories (names from source):

```
ClipboardHistory.json              clipboard entries
ClipboardImages/                   image payloads + thumbnails
Shelf/ShelfFiles/                  shelf file payloads
Scratchpad.json                    tabs/document
Recordings/                        recorder takes: .mov + edit.json + typing.json + pointer track
RecorderPresetImages/              imported preset images
RecentCaptures/history.json        last 12 screenshots + metadata
LatestScreenshot.png               last capture (withheld marker beside it)
ScreenshotDrag-<uuid>/             temporary drag directory
Copied Screenshots/                private PNGs kept for other apps
TemporaryScreenshotLinks/records.json
TemporaryRecordingLinks/records.json
GIF Exports/                       temp GIF workspace (+ .lease)
MouseAccelerationRecovery.json     HID restore journal
AgentUsage/agent-usage.bin         cursor/archive (owner-only)
agent-prices.json                  cached price list
```

Caches (not backed up): `~/Library/Caches/<bundle-id>/AgentUsage/`,
thumbnails, recorder temp files.

The exact set matters for:
- self-uninstall (remove them all);
- backup exclusions;
- migration from the Swift app;
- privacy promises (nothing leaves the Mac).

---

## Storage formats and limits

| Data | Format | Limit / rule |
|---|---|---|
| Settings | UserDefaults plist | 909 keys; registered defaults; per-key sanitizers |
| Clipboard text | JSON | 1M chars/entry, 64 MB total, 96 MB encoded history |
| Clipboard images | files | 16 MB encoded / 64 MB raw per image; OCR scales >24 MP |
| Shelf | JSON + files | 200 leaves, 200k chars, depth 4 |
| Scratchpad | JSON | tabs, text, modified time |
| Snippets | JSON in defaults | trigger/replacement, date variables |
| Radial profiles | JSON in defaults | fail-soft decode of unknown items |
| Recorder takes | `.mov` + JSON tracks | fragmented movie, edit/typing/pointer JSON |
| Recent captures | JSON index + images | 12 items / 256 MB |
| Agent archive | binary/JSON | owner-only, 13-week horizon, paths included |
| Update rules | JSON | bundle id, name, optional version |
| Backup | JSON | versioned, portable allowlist |

All writes are atomic (`Data.write(.atomic)` / `PrivateFileStore.write`), and
sensitive directories are 0700. Symlinks are not followed for security-sensitive
operations.

---

## Backup: what travels

`SettingsBackupSupport` carries:

- every registered preference;
- feature availability;
- portable complex models (snippets, radial profiles, recorder presets, update
  rules).
- It **does not** carry:
  - folder bookmarks (Downloads, wallpaper, screenshot/recorder save folders,
    watermark logo, agent profile paths);
  - DDC write-only/forced-software paths;
  - login item/TCC state;
  - clipboard history, shelf payload files, caches, recordings;
  - machine-specific display/audio identities where not portable.

The format has a version and app version. Import validates, applies known keys,
runs migrations, and relaunches. The CLI modes run before the app so a broken
install can be fixed.

**Rust port:** define `BackupV1 { schema, app_version, settings: Map<String, Value>, availability: Map<String,bool> }`,
with a strict key allowlist and a migration chain. Test round-trip + rejection of
unknown/invalid values.

---

## Privacy classes

| Class | Examples | Handling |
|---|---|---|
| Public settings | appearance, feature switches | backup, no secrets |
| Machine-specific | folder bookmarks, DDC paths, agent profile paths, display IDs | local only, excluded from backup |
| Sensitive content | clipboard text/images, shelf files, screenshots, recordings, scratchpad | local only, never uploaded unless the user shares |
| Credentials | none | the app never reads/stores tokens; agent logs are parsed for counters only |
| Diagnostics | feedback (explicit send), logs | no analytics; `os_log` for support |
| Network | update check, speed test, Homebrew, store lookup, lyrics, price list, share links, feedback | documented endpoints, ephemeral sessions, no cookies |

The privacy doc is explicit: no analytics, no account, no hidden uploads. A Rust
port must preserve that, including the "only when the user asks" boundaries.

---

## Read-only external data

- **OpenCode** `~/.local/share/opencode/opencode.db` (+ WAL), opened read-only,
  last 13 weeks, SQL selects only metadata/token/cost/role/state fields.
- **Claude Code** `~/.claude/projects/*.jsonl`, `~/.claude.json` (plan/account
  fields only), `sessions/<pid>.json` (process/session mapping).
- **Codex** `~/.codex` / `CODEX_HOME` (`config.toml`, `auth.json` metadata only,
  session JSONL).
- **Copilot** `~/.copilot/session-state/.../events.jsonl`.
- **Claude app** `~/Library/Application Support/Claude/plan-usage-history.json`
  (time/account/percent only).
- **Browser sessions** for artwork lookup (optional; bounded, in memory).

None of this is copied; only counters/metadata are retained. A Rust port should
keep the same "read in place, never persist prompts" rule.

---

## Keychain / Security

- No user secrets or tokens are stored.
- `Security.framework` is used to inspect code signatures (helper/adapter) and
  for the uninstaller's identity checks.
- The fan helper enforces a code-signing requirement; it does not use a shared
  secret.

---

## Rust persistence design

```
crates/settings/
  src/lib.rs        typed Settings, defaults, sanitizers
  src/raw.rs        read/write CFPreferences-compatible domain
  src/migrate.rs    versioned migrations (incl. legacy Swift keys)
  src/backup.rs     allowlist export/import

crates/store/
  src/lib.rs        private container, 0700, atomic files
  src/clipboard.rs  entries + image store
  src/shelf.rs      items + payloads
  src/scratchpad.rs tabs/document
  src/archive.rs    agent cursors
```

- Use `serde` + `serde_json`; version every on-disk struct.
- Sanitize on decode (clamp numbers, drop invalid ids, bound lists) rather than
  trusting the file.
- Keep a `schema_version` and migrate forward; never silently drop user data.
- For migration from the Swift app, read the old defaults domain and App Support
  files once, behind an explicit "Import from Vorssaint" action. Do not write the
  old domain.
- Use `CFPreferences`/`UserDefaults` via `objc2-foundation` only for import; the
  new app should own a clean domain.
