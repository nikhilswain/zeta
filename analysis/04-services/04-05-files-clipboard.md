# 04-05 — Files, clipboard and text

Covers: `clipboardHistory`, `pastePlain`, `finderCutPaste`, `finderRename`,
`shelf`, `urlCleaner`, `diskImageInstaller`, `cleaner`, `uninstaller`,
`homebrew`, and the text-snippet storage side (behaviour is in 04-02).

These features all touch user data. The upstream's rule is consistent:
**review before acting, Trash instead of delete where possible, never follow
symlinks, bind every decision to an observed file identity, and keep a journal.**

---

## Clipboard history (`clipboardHistory`)

Files: `ClipboardHistoryService` (1.9k L), `ClipboardHistorySupport` (1.2k L),
`ClipboardHistoryWrite`, `ClipboardAutoClearService`, `ClipboardIgnoredApps`.

### Data model

`ClipboardHistoryEntry` (Codable):
- id, kind (`text` / `image` / `files`), text, file paths, image file name,
  timestamp, source app bundle id/name, pinned, paste count, maybe rich parts.
- `EncodedHistory` is the on-disk JSON wrapper with a format version.
- Caps (verified):
  - text: 1,000,000 characters per entry, 64 MB stored UTF-8 total;
  - encoded history: 96 MB;
  - preview: 2,000 chars; tooltip 200; row visible 500;
  - image: 16 MB encoded (64 MB raw before encoding); thumbnails bounded;
    OCR recognition scales pictures above 24 MP;
  - recent limit configurable; pinned entries never expire; `0` keeps all.

### Capture policy

- Opt-in feature; records text and (optionally) images/files.
- Excludes:
  - concealed/transient pasteboard types (`org.nspasteboard.ConcealedType`,
    transient types, remote clipboard),
  - password-manager markers,
  - apps on the ignore list,
  - copy operations that are part of a paste-and-restore (dictation apps).
- Optional sensitive-text detection (regex for password/secret/token/API key/
  authorization assignments) — off by default.
- A `ClipboardHistoryCaptureState` generation token admits one read at a time;
  stop/start/expire cannot deliver a stale read.
- Change-count handling survives a pasteboard server restart (count can drop to
  near zero): `accepted(read:since:last:)` accepts a lower count only when it
  was lower before the read was queued.
- Dictation/paste-restore: an explicit temporary write marks the next 3 s of
  clipboard return as not-a-new-copy.

### Storage

- History JSON in the app's private Application Support folder.
- Image payloads stored as files next to it, referenced by name; thumbnails
  generated lazily.
- Writes are debounced/coalesced and flushed before termination.
- A corrupted/oversized file is rejected/trimmed, never partially applied.

### UI

- Two layouts: list (default) and cards (bottom shelf of cards).
- Search with folded/diacritic-insensitive matching, highlight, cached results.
- Pin/unpin; preview sidebar; image/file preview; batch selection and batch paste.
- Quick panel at the cursor (Ctrl-Opt-Cmd-V default) and a full history window.
- Keyboard: arrows, Return to paste, Cmd-1…9 quick pick, Esc, space preview,
  Cmd-delete, pin shortcut.
- Paste restores the previous clipboard after delivery when needed; a paste
  mode chooses plain/rich.
- Auto-clear: clear the system clipboard after a delay, on sleep or lock, while
  keeping saved history.

Tests: `ClipboardFeatureTests` (2k L), `ClipboardCaptureRestoreTests`,
`ClipboardHistoryAccessTests`, `ClipboardHistoryImageEditorTests`,
`ClipboardHistoryWriteTests`, `ClipboardSensitiveTextPreferenceTests`.

---

## Paste as plain text (`pastePlain`)

Files: `QuickTools/PastePlainService` (0.2k L) + `TransientPaste`.

- Shortcut reads the clipboard, strips formatting to plain text, pastes at the
  caret, then restores the original clipboard content.
- Uses a transient pasteboard write with a marker so clipboard history knows the
  restore is not a new copy.
- Requires Accessibility (to press ⌘V / post the paste).
- If the pasteboard has no text, the shortcut is a no-op (not a beep).
- Per-app exceptions; secure input suspension.
- Works with rich text, HTML, RTF, images (image is left unchanged or converted
  only when configured).

---

## Finder cut/paste (`finderCutPaste`)

Files: `FinderCutPaste` (0.8k L), `FinderPasteImageSupport`,
`CutPasteProgressSupport`, `CutPastePrivilegeSupport`.

- Global tap claims ⌘X and ⌘V **only while Finder is frontmost** and no text
  field is being edited (AX role check).
- ⌘X stores the selected file URLs + a mark; ⌘V moves them into the current
  folder using `FileManager` (or Finder Apple Events where needed).
- Name collisions: prompt/skip/replace per the configured policy.
- Cross-volume moves copy+delete with progress; cancellation leaves a consistent
  state.
- Shows a floating HUD with the marked items and move progress.
- Copying an image in Finder then ⌘V in a file list can write it as PNG
  (`finderPasteImageAsFile`).
- Requires Accessibility + Automation→Finder (first use prompts).
- Never intercepts text editing; `CutPastePrivilegeSupport` detects unwritable
  destinations and asks for the right action.

Tests: `FinderCutPaste` scenarios in `ClipboardFeatureTests`, `UtilitiesFeatureTests`.

---

## Finder rename (`finderRename`)

- One key combo → Finder's native Rename command (menu item or Return), so the
  user gets Finder's own inline editor.
- Tap is live only while the feature is on and Accessibility is granted.
- Does not rename by itself; no filesystem mutation, so no journal.

---

## Shelf (`shelf`)

Files: `ShelfService` (2.8k L), `ShelfSupport` (0.9k L), `ShelfFilePromiseTransfer`;
UI `UI/Shelf`.

### What it is

A floating strip that holds files, images, text and links while you drag them
between apps. Summoned at the cursor by a shortcut or by shaking the mouse during
a drag. Items survive relaunches.

### Model

`ShelfPersistedItem`:
- id, kind (`file`, `text`, `url`, `image`, `group`), title, text, url, path,
  bookmark, children, pinned.
- Limits: 200 leaves, 200,000 chars text, depth 4.
- File bookmarks let a moved/renamed file be found again; a dead path is healed
  once via bookmark, otherwise dropped with its payload.
- Images/GIFs stored as files in Application Support; pasted text stored in the
  item.
- Payload files owned by the shelf are pruned when the item is removed; `retire`
  vs. `discard` distinguishes "keep for drag" from "delete".

### Drag behaviour

- Passive global mouse monitor detects a drag; a shake gesture opens the shelf at
  the cursor.
- Edge trigger: drag to a screen edge and dwell 0.15 s within 200 pt; retreat
  330 pt closes.
- Dock trigger: hover the Dock shelf chip; a watchdog closes it.
- File promises: a destination app may request the file asynchronously; the shelf
  keeps the payload alive until the promise resolves.
- Multi-select and batch drag; item drags use AppKit `NSDraggingSession`.
- Auto-hide with interaction grace; pin keeps it open.

### Persistence

- JSON in defaults; payload files in the private folder.
- A corrupt list is left untouched, and its payload files are not swept.
- On launch, missing payloads are pruned, bookmarks healed, depth/leaf limits
  enforced.

Tests: `ShelfFeatureTests` (1.7k L), `ShelfDragCompletionTests`,
`ShelfDropRoutingTests`, `ShelfFilePromiseTests`, `ShelfPersistence` checks.

---

## URL cleaner (`urlCleaner`)

Files: `URLCleanerService`, `Core/URLCleaning` (0.35k L), `URLCleanerLinkMetadata`.

- Removes tracking parameters from links:
  - global: `utm_*` (wildcard), `fbclid`, `gclid`, `dclid`, `gbraid`, `wbraid`,
    `msclkid`, `yclid`, etc.;
  - per-host rules (e.g. Amazon, YouTube, Twitter/X) with their own names;
  - user custom names and disabled names.
- Preserves duplicate parameters and fragments; a parameter is removed only when
  its decoded name matches, including the `utm_` prefix rule.
- `Result`: original/clean URL, removed names, changed flag, not-a-URL.
- Manual mode: clean the clipboard/current link; auto mode: clean copied links
  when the pasteboard holds a safe URL type.
- Rewrites only pasteboard types it understands; never touches files/rich data.
- Metadata preview (title/favicon) is optional and local/network as documented.

Tests: `URLCleanerMetadataTests`, `URLCleaner` pure tests.

---

## Disk image installer (`diskImageInstaller`)

Files: `DiskImageInstallerService` (0.5k L) + support.

- Observes `NSWorkspace.didMountNotification`; only mounted disk images are
  inspected. Homebrew's own cask images are excluded while a brew operation runs,
  so the app doesn't double-install.
- Finds the `.app` at the image root; checks whether it is already installed
  (same bundle id/version).
- Prompts: Install / Keep mounted / Cancel. Copies to `/Applications` (or asks),
  removes quarantine as appropriate, ejects the image, optionally trashes the
  downloaded DMG.
- Failure modes: copy failed, already installed, unmount failed, download
  cleanup failed; each reported without leaving a half-installed app.
- Needs App Management for writes to `/Applications`.
- Runs on a serial work queue; one prompt at a time.

---

## Cleaner (`cleaner`)

Files: `JunkCleaner` (0.8k L), `CleanerSupport` (0.4k L), `CleanerScheduler`,
`CleanerPolicy`, `WhatsAppDownloadManager/Organizer/Scheduler`.

### Categories (verified)

`leftovers`, `loginItems`, `caches`, `logs`, `developer`, `trash`,
`deviceBackups`, `screenshots`.

### Safety model (from source comments)

1. **Review first** — every item shows full path + size; uncertain finds start
   unchecked.
2. **Trash, not delete** — every removal is a reversible move to Trash (the
   Trash category is the explicit exception).
3. **Never guess against a living app** — a leftover needs a bundle-shaped name
   whose owner is not installed, not running, not Apple, and not related to any
   installed identifier (dot-boundary family match), or container metadata that
   names the owner. Shared wrappers/plain names are never proof.
4. **Scoped roots** — fixed known junk locations + top level of screenshot
   folders, where only files macOS marks as screen captures are considered.
   Never enter another app's support tree; never follow symlinks; bind each item
   to its observed file identity.

### Scans

- Serialized; a second scan while one runs is ignored.
- `attended: false` (scheduled/background) skips the screenshot search, which
  reads user folders and can prompt.
- Items carry a `recommended` flag; safe categories start selected, optional ones
  unchecked.
- Cleaning re-validates each file identity before moving; a swapped/replaced path
  is skipped.
- Scheduling: off/daily/weekly/monthly, optional notification, last-run contract.
- WhatsApp organizer: watches only top-level Downloads, waits for file
  stability, verifies macOS attributes/ownership, moves to a chosen folder,
  computes SHA-256 for exact duplicate detection, keeps undo records. It never
  reads WhatsApp's container.

Tests: `CleanerEligibilityTests`, `CleanerScanFlowTests`, `CleanerLayoutTests`,
`CleanerLastRunContract`, `CleanerSchedule` tests, `WhatsApp*` tests.

---

## Uninstaller (`uninstaller`)

Files: `AppUninstaller` (1.1k L), `UninstallerSupport` (0.8k L);
UI `UI/Uninstall` + `UI/MenuPanel/PanelUninstallerView`.

### Target selection

- App picker or drag-and-drop; only real `.app` bundles (or opted-in executables
  in specific lists) are accepted.
- Refusals: not an app, system app, shared bundle identifier, app inside another
  app, this app, symlink, unidentified. Each has a user-facing reason.
- Trusted install roots (`/Applications`, `~/Applications`) enforced.

### Leftover discovery

Categories: `app`, `support`, `caches`, `preferences`, `containers`, `logs`,
`state`, `other`.

- Searches fixed Library folders (user/shared/system) with per-folder specs:
  Application Support, Caches, Preferences, Logs, Containers, Group Containers,
  Saved Application State, LaunchAgents/Daemons, PreferencePanes, Plugins,
  Receipts, etc.
- Matching uses the bundle id and related tokens:
  - exact bundle-id match;
  - related/vendor-family match (dot-boundary), with confidence;
  - Spotlight metadata (`mdfind`) as an additional source;
  - shared group containers only with an exact group match.
- Never constructs a path by concatenating a display name; names are compared
  against existing directory listings.
- Symlinks are not followed; each candidate is bound to a file identity
  (device/inode) and checked again before removal.
- Full Disk Access improves reach into protected folders; without it, the scan
  still works in accessible locations.

### Removal

- Ordinary files → Trash (reversible).
- Homebrew-managed app → extra confirmation, then `brew uninstall` (or cask),
  then remaining leftovers to Trash.
- The app bundle itself → Trash; the user can restore.
- Progress and failures per item; freed space reported.
- "Uninstall Spaces" (shell test) verifies no leftover Space/desktop entries.

Tests: `UninstallerFlowTests`, `UninstallerCommandBarCleanupTests`,
`AppManagementFeatureTests` (7.4k L), `UninstallSpacesTests.sh`.

---

## Homebrew manager (`homebrew`)

Files: `HomebrewManager` (0.8k L), `HomebrewSupport` (1.0k L), `HomebrewEnvironment`.

- Finds `brew` in the usual paths (Apple Silicon `/opt/homebrew`, Intel
  `/usr/local`) and runs it with a sanitized environment.
- Search formulae/casks; installed/outdated lists; install, uninstall, upgrade.
- Dependency graph and safe ordering; prevents removing a package another
  installed package depends on.
- Streams output; parses progress; supports cancel.
- Ownership: knows whether an installed cask is managed by Homebrew, so the
  uninstaller can delegate instead of trashing files under brew's feet.
- Popularity badges from `formulae.brew.sh` aggregate analytics (cached).
- Untrusted third-party taps → prompt to trust; terminal fallback for operations
  that need an interactive TTY.
- Shell configuration helper (PATH setup) with a status/undo.
- No root; never captures passwords.

Tests: `HomebrewOwnershipTests`, `DiskImageHomebrewTests`,
`AppManagementFeatureTests`.

---

## App updates (`appUpdates`)

See [04-09-app-management.md](04-09-app-management.md). Summary: unifies App
Store (`itunes.apple.com`/`uclient-api`), Homebrew (`brew outdated`), and
developer feeds (Sparkle appcast/GitHub releases); conservative version rules;
managed updates install or hand off; nothing runs at rest unless a schedule is on.

---

## Rust mapping

| Need | Crate / FFI |
|---|---|
| Pasteboard types/reading/writing | `objc2-app-kit` `NSPasteboard` (fidelity) or `arboard` (simple) |
| File ops, bookmarks, Trash | `std::fs`, `objc2-foundation` `NSURL` bookmarks, `NSFileManager.trashItem` |
| Finder selection / Apple Events | `objc2` `NSAppleScript` or raw Apple Events; `osascript` fallback |
| Spotlight metadata | `mdfind` subprocess or `MDQuery` FFI |
| Disk images | `hdiutil` subprocess, `NSWorkspace` mount notifications |
| Homebrew | `std::process::Command`, streaming stdout |
| URL parsing | `url` crate + custom rules |
| Persistence | `serde_json`, `rusqlite` (optional), `blake3`/`sha2` |
| File identity | `std::os::unix::fs::MetadataExt` (dev/ino) |
| Symlink safety | `symlink_metadata`, `O_NOFOLLOW` |

**Port order:** clipboard → paste plain → URL cleaner → snippets storage →
Finder rename → Finder cut/paste → shelf → cleaner → uninstaller → Homebrew →
disk image. The first three have no privileged filesystem risk and give an
end-to-end vertical slice.
