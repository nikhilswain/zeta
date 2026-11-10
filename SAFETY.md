# Safety rules — read before writing platform code

These are hard constraints for this repository. They exist because the target
platform lets a small mistake change the machine, and the owner's rule is that
nothing here may do that without an explicit, informed decision.

## Hard rules

1. **Never elevate.** No UAC prompt, no `runas`, no privileged helper, no
   service account. If a test needs admin, it does not run.
2. **Never write outside our own directories.** The only writable roots are the
   repo-local `.sandbox/` (development and tests) and `%LOCALAPPDATA%\zed`
   (an installed build). No `%ProgramFiles%`, no `%ProgramData%`, no Windows
   directory, no drive root.
3. **Never modify machine-scope registry state.** `HKCU` for our own settings is
   acceptable later and will be asked for in advance; machine-scope keys are out.
4. **Never install or control services, drivers, scheduled tasks or firewall
   rules.** No `sc`, no driver loading, no `netsh`, no `bcdedit`, no `dism`.
5. **Never change another application's windows, input or audio without an
   explicit gate.** Low-level input hooks are system-wide even without admin;
   they ship only behind a feature switch the user turns on, and only after the
   approval protocol below.
6. **Ask first, then wait.** Any operation that could escape the two directories,
   change shared machine state, or affect other processes is proposed in writing
   *before* it is implemented or run. Approval is per operation, not standing.

## Sandbox

| Layer | How |
|---|---|
| Data root | `ZETA_DATA_DIR` (legacy `ZED_DATA_DIR` still read) → `<repo>/.sandbox/`. `cargo xtask run/test/selftest` set this automatically; an installed build falls back to `%LOCALAPPDATA%\zed`. |
| Unit tests | Each test creates and removes its own directory under `%TEMP%`; no test reads or writes a shared location. |
| Toolchain | Per-user Rust in `%USERPROFILE%\.cargo` and `%USERPROFILE%\.rustup`; GNU host with its own linker, so no Visual Studio install is needed. Portable WinLibs MinGW-w64 in `%USERPROFILE%\tools\winlibs-mingw64`; only its `binutils-only\` copy (dlltool, as) is put on PATH for builds. |
| Visible UI | Creating our own window or tray icon is allowed (it is our process's UI) but any test that shows something is opt-in, short-lived and cleaned up in `Drop`. |
| Machine-level isolation | **Not used.** Windows Sandbox, Hyper-V and WSL all require admin to enable, so they are out of scope by rule 1. Isolation is directory- and process-scoped, and verified by the audit below. |

## Test tiers

| Tier | Needs | Examples | Status |
|---|---|---|---|
| 1. Pure | nothing | feature catalog, availability rules, settings sanitizers, URL rules, geometry | runs anywhere, always on |
| 2. Process-local Win32 | our own process | execution-state requests, own window, own tray icon, own file writes | runs here, no approval needed |
| 3. Visible or audible | the desktop | tray smoke test (icon appears for ~1s), later a panel window | opt-in command, announced before it runs |
| 4. Shared machine state | approval | global input hooks, default audio endpoint, other apps' windows, registry writes, package installs | **blocked** until approved in writing |

Tier 4 is not "forbidden forever"; it is the list we must ask about. The pending
items we already know about:

- `SetWindowsHookExW(WH_MOUSE_LL / WH_KEYBOARD_LL)` — global input observation.
- `SetForegroundWindow` against windows we do not own (window layout, switcher).
- ~~Default audio endpoint switching (private `IPolicyConfig`).~~ Approved 2026-11-08, see the log.
- `HKCU\...\Run` auto-start, if we choose that over a Start Menu shortcut.
- `winget` operations (install/uninstall/upgrade) from inside the app.
- Deleting files for the uninstaller/cleaner (Recycle Bin only, never permanent).
- DDC/CI monitor brightness writes.

## Approval protocol

When a task reaches one of those, stop and send a request with:

1. **Operation** — the exact call, library and flags.
2. **Scope** — what it reads/writes, for which processes or files, and whether
   it survives reboot.
3. **Reversibility** — the exact revert path, and what happens on a crash
   mid-operation.
4. **Risk** — failure modes, blast radius, and what the user would notice.
5. **Test plan** — how it is proved, on what, and how it is undone afterwards.

Nothing from that list is implemented or executed before an answer.

## Approved operations

| Date | Operation | Scope | Revert | Status |
|---|---|---|---|---|
| 2026-11-04 | Layout placement: `SetWindowPos` (`SWP_NOACTIVATE` + `SWP_NOZORDER`) on the foreground window, plus `RegisterHotKey` for 14 `Ctrl+Alt` chords | one window per keypress; no elevation, no z-order or activation change, no registry, nothing persists after exit | every target's previous frame is journalled and `Ctrl+Alt+R` puts it back; a crash leaves the window where the user can drag it | approved ("alright let's build it") |
| 2026-11-06 | Download and unpack portable WinLibs MinGW-w64 (msvcrt, GCC 16.2, checksum-verified) for `dlltool`/`as` | files under `%USERPROFILE%\tools\winlibs-mingw64` only; no installer, no admin, no registry, no PATH change outside build commands | delete the folder | approved ("yeah install what it needs") |

Conditions attached to that approval:

- targets are the **foreground** window only, never our own process, never hidden
  or non-resizable windows;
- tests run against a window this process created; a foreign window is only
  touched by a keypress the owner makes;
- a chord another app already owns is reported and skipped, never forced;
- no new chord outside `Ctrl+Alt` without asking again.

| 2026-11-04 | Wheel observation: `SetWindowsHookExW(WH_MOUSE_LL)` on a dedicated thread; rewrite `mouseData` in place; exclusions by executable name | wheel messages only, no keyboard, no clicks; hook removed on disable, on quit and on drop | `UnhookWindowsHookEx` on the hook thread's exit; a killed process releases the hook | approved ("yeha approved go ahead"); the no-synthesis clause was lifted by the row below |
| 2026-11-04 | Wheel frame emission: `SendInput` with `MOUSEEVENTF_WHEEL`/`MOUSEEVENTF_HWHEEL`, every event tagged `0x5A454453` in `dwExtraInfo`, swallowed original only after the frame queue and timer are in place | wheel only, ≤30 frames per notch, queue capped at 48, per-app exclusions honoured | disabling unhooks, clears the queue and kills the timer; two consecutive emission failures stop emission until settings change | approved ("Go ahead, but make sure not to break anything") |

Conditions attached to that approval:

- the hook observes wheel messages only and never synthesises input;
- our own synthesised events carry a tag in `dwExtraInfo` and are skipped;
- the hook exists only while the feature is enabled — off means no hook;
- a per-application exclusion list must exist before any default-on.

| 2026-11-04 | Touchpad scroll direction: `RegSetValueExW`-equivalent write of `HKCU\...\PrecisionTouchpad\ScrollDirection` (0 standard, 1 reversed), the same value the Settings app writes | that one value under HKCU; no admin, no restart of the driver, no other key | the panel reads the current value before writing and flips it back on the next press; "standard" is 0 | approved ("go ahdead i gaive you permission for this") |

| 2026-11-07 | Island: polling `GetCursorPos` and the primary mouse button (`GetAsyncKeyState`) at 30 Hz (125 Hz while pressed or animating) for hover and the shake gesture; reading the foreground window's rectangle and class for monitor and fullscreen; topmost no-activate overlay windows; an OLE drag source (`SHDoDragDrop`) for shelf files | no hook, no keyboard, no input synthesis; nothing written to other windows; the shelf stores file paths in `shelf.json` and never copies, moves or deletes the user's files; pictures, links and text dropped from a browser are saved under `<data root>\shelf-drops` and only those copies are deleted when their item is removed; the shake popup opens only while the shell's drag image window (`SysDragImage`) is visible | turning the island and shake off stops the polling timer and closes the windows; removing Shelf drops the in-memory shelf | approved: the owner asked for the island and its shelf, and for shake-to-open ("shaking one seems like a good idea do that too") |
| 2026-11-08 | Island music and links: reading the current media session from Windows' media controls (`GlobalSystemMediaTransportControlsSessionManager`) on a worker thread, and sending it play/pause, next and previous when the user presses those buttons; the Links tab reads clipboard history already recorded and writes a link back to the clipboard only when its copy button is pressed | the session Windows itself shows in the volume flyout; no other app's windows or processes are touched; nothing is written outside the data root | turning the island off drops the watcher and ends the thread | approved: the owner asked for music controls and copied links in the island ("go ahead with those two") |
| 2026-11-08 | Island music controls: jumping along the timeline, shuffle and repeat on the current media session (`TryChangePlaybackPositionAsync`, `TryChangeShuffleActiveAsync`, `TryChangeAutoRepeatModeAsync`), and the system output's volume and mute through the default render endpoint's `IAudioEndpointVolume` (the same control as the taskbar volume slider), read every poll and set only when the user drags, scrolls or clicks it | the session Windows shows in the volume flyout, and the default output's master volume and mute; no other app's own volume, no output switching (still Tier 4) | the user sets the volume back with the same slider or the taskbar | approved: the owner asked for volume controls on the music card ("music one is a basic one with no volume controls") |
| 2026-11-08 | Island timer: saving the timer to `timer.json` in the data root, and playing the user's own alarm sound once (`PlaySoundW` with the `Notification.Looping.Alarm` alias, async, falling back to `Notification.Default`) when a countdown reaches zero | our own process plays a sound from the user's sound scheme; nothing else is changed | the sound ends on its own; Stop or Done clears the timer; removing the feature stops it | approved: the owner asked for a next full feature while away ("keep doing things upto one full new features whatever it is") |
| 2026-11-08 | Island sound output picker: listing active render endpoints (`IMMDeviceEnumerator::EnumAudioEndpoints`, friendly names from their property stores, read-only) and, when the user picks one, making it the default for the console and multimedia roles through the undocumented `IPolicyConfig::SetDefaultEndpoint` (`CPolicyConfigClient`), as Windows' own output picker does | the default playback device, shared machine state (Tier 4); communications default left alone; no formats, levels or visibility changed | pick the previous output in the same list, or in the taskbar's sound picker | approved: the owner said "let's do the sound output device thing" |
| 2026-11-08 | Island lyrics: the app's first network use. HTTPS GETs to lrclib.net only (`/api/get`, then `/api/search`), through Windows' own `Windows.Web.Http.HttpClient` with redirects refused, no cookies, no sign-in UI, a 1 MB reply cap and a 10 s deadline, on a worker thread | sends only the playing song's title, artist, album and length, and only while the lyrics are open and after the user allowed it (the island asks first; Settings > Island > Look up lyrics online turns it off); nothing is written to disk | switch Look up lyrics online off; closing the lyrics stops new requests | approved: the owner asked for lyrics with an online lookup that asks permission ("lyrics internet loouup with permision aksing") |
| 2026-11-08 | Island mixer: each app's volume and mute through Windows' own per-app audio sessions (`ISimpleAudioVolume`, the same control as the Windows volume mixer), the system output volume and the default mic's level; app names read from each program's version resource | user-level audio settings only, changed only by the user's own drag or click; levels are read only while the Mixer tab is open | drag the fader back, or Windows' volume mixer | approved: the owner chose the mixer and mic mute as the next feature |
| 2026-11-08 | Mic mute: Ctrl+Alt+Shift+M mutes every connected mic (`IAudioEndpointVolume::SetMute`, read back to confirm), re-mutes mics plugged in while muted, and unmutes only the mics it muted; the list of those is kept in mic.json under the data root | user-level device mute only; a mic the user muted by hand is left alone; uninstalling the feature unmutes first | press the shortcut again, or uninstall Mic mute | approved, as above |
| 2026-11-08 | Shelf: a picture dropped from a web page that the browser hands over only as a link (the picture sits inside a link) is fetched from the picture's own address, the one the page showed: one HTTPS GET per drop, through Windows' `HttpClient` with no cookies and no sign-in UI, at most 3 redirects and each to https only, a 50 MB cap and a 20 s deadline; the bytes are kept only when they really are a picture (PNG, JPEG, GIF, WebP, BMP, AVIF), otherwise the link is kept as before; inline `data:` pictures are decoded without the network | only on the user's own drop, only the dragged picture's address; the file goes under the data root's shelf-drops like every other drop | remove it from the shelf | approved: the owner asked that a photo dragged from the web be kept as a picture, not a link |
| 2026-11-08 | Island System tab: reads processor time (`GetSystemTimes`), memory (`GlobalMemoryStatusEx`), network byte counts of the adapters that are up (`GetIfTable2`), free space on the system drive, battery state, and the disk and graphics-engine performance counters Task Manager uses (PDH), once a second on one thread | read-only; runs only while one of the six monitor features is installed, nothing is written or sent anywhere | uninstall the monitor features | approved: the owner asked for the next complete feature; reading only |
| 2026-11-08 | Island System tab, more readings: every fixed and removable drive's free space and label (`GetLogicalDrives`, `GetDriveTypeW`, `GetDiskFreeSpaceExW`, `GetVolumeInformationW`, every 5 s), each graphics chip's name, temperature and fan speed as its driver reports them to Windows (`D3DKMTEnumAdapters2` / `D3DKMTQueryAdapterInfo`, the source Task Manager uses; each adapter handle closed at once), and the ACPI thermal zone temperature (PDH) | read-only, no admin, no driver installed, no other app needed; only while the Disk, GPU or CPU monitor is installed | uninstall those monitor features | approved: the owner asked for every disk and for temperatures, without depending on other apps |
| 2026-11-09 | Paste as plain text: on Ctrl+Alt+V, copies the clipboard's contents aside in memory (64 MB cap), puts the plain text in its place marked private (`ExcludeClipboardContentFromMonitorProcessing`, `CanIncludeInClipboardHistory`=0) so clipboard history and cloud sync skip it, waits for the shortcut's keys to be let go (or sends their key-ups after 1 s), sends one Ctrl+V to the window in front with `SendInput`, then 500 ms later puts the original contents back, only if nothing else changed the clipboard meanwhile | only on the user's own shortcut, only to the window already in front; nothing is written to disk or sent anywhere | uninstall Paste as plain text | approved: the owner asked for two more complete features of Zeta's choosing |
| 2026-11-09 | Island downloads: finds the user's Downloads folder (`SHGetKnownFolderPath`) and lists its top-level files once a second on one thread (names, sizes, dates; partial `.crdownload`, `.part`, `.opdownload`, `.download`, `.partial` files are shown as downloads in progress); a click on a finished file opens it with its default app, its folder button shows it selected in Explorer (`SHOpenFolderAndSelectItems`); a download in progress is measured from the file itself (its directory entry lags), one left untouched for 30 min is not shown, and for one the browser has not named yet Windows' Restart Manager is asked which app has it open (a read-only session: files registered, the list read, the session ended; nothing is restarted) | read-only: nothing in the folder is created, changed, moved or deleted, and no browser is asked anything; only while the feature is installed | uninstall Island downloads | approved: the owner asked for two more complete features of Zeta's choosing |
| 2026-11-09 | Port manager: while its settings page is open (every 2 s, and on Refresh) reads the TCP listener table (`GetExtendedTcpTable`, the one `netstat -ano` prints) and each owning process's file name (`OpenProcess` with query-only rights, `QueryFullProcessImageNameW`, handle closed at once); the copy button puts the port number on the clipboard | read-only: no process is stopped, no port is closed, nothing is sent anywhere; processes Windows will not name to a normal user show as Windows service | uninstall Port manager | approved: the owner asked for two more complete features of Zeta's choosing |
| 2026-11-09 | Scratchpad: Ctrl+Alt+N (registered only while installed) shows or hides a small notes window; its text is written half a second after typing stops, when it is put away and when it is closed, to `scratchpad.txt` in the data root (written beside, then renamed over); with Clear old notes on, text left unchanged longer than the chosen days is emptied when the pad opens; Copy all puts the text on the clipboard | writes only its one file in the data root; the window appears only on the user's shortcut or Open button | uninstall Scratchpad (the window closes; the file stays in the data root) | approved: the owner asked for two more complete features of Zeta's choosing |
| 2026-11-09 | Workspace notes and tasks: the scratchpad keeps several named pads; notes and tasks are written to `notes.json` and `tasks.json` in the data root (written beside, then renamed over) half a second after a change, when the pad is put away and at quit; the old `scratchpad.txt` is read once to become the first pad and is left in place; Clear old notes empties pads left unchanged longer than the chosen days and drops the emptied ones but one | writes only these two files in the data root (and, if one will not parse, a `.json.broken` copy of it beside it before anything is saved over it); reads the local time and UTC offset | uninstall Scratchpad (the files stay in the data root) | approved: the owner chose notes in several pads, tasks and calendar for the Workspace |
| 2026-11-09 | Island Today tab: with Scratchpad installed the island offers Today, with cards for today's tasks, the selected note and the timer; clicking one of its text fields makes the island the foreground window so it can be typed in (it stays open meanwhile), Escape hands the keyboard back to the window that had it, a click elsewhere ends it; tasks and lines added go to the Workspace files | foreground is taken only on the user's click in a field; no other window is changed | uninstall Scratchpad (the tab goes) | approved: the owner chose a Workspace tab on the island |
| 2026-11-09 | Task reminders: when a task typed with a time comes due, the island plays the timer's alarm once, its resting pill shows the task for up to a minute (or until opened) and it turns to Today; each task reminds once, and tasks already past when typed never do | reads only the Workspace's own tasks; no notification or other app is involved | uninstall Scratchpad, or tick the task off | approved: the owner chose tasks with reminders for the Workspace |
| 2026-11-09 | Calendar feeds: Settings > Scratchpad > Calendars takes private iCal (.ics) addresses the user pastes (https, or webcal turned into https); while Scratchpad is installed a worker thread GETs each one through Windows' `HttpClient` (no cookies, no sign-in UI, at most 3 redirects and each to https only, an 8 MB cap, a 20 s deadline) when the list changes, every 15 minutes and on Refresh; each feed's last good copy is written to `calendars\` in the data root under a hashed name (written beside, then renamed over) and deleted when the feed is removed; events show read-only on the island's Today tab; only the address's host is ever shown or logged | sends nothing but the GET for the address the user gave; the address is kept in settings.json like the other settings | remove the feed, or uninstall Scratchpad (the worker stops) | approved: the owner chose calendar sync through ICS links for now, with sign-in later |
| 2026-11-10 | Capture from anywhere: with Scratchpad installed and Capture on, a global hotkey (Ctrl+Alt+Space by default, set in Settings) opens the island on one add line and makes it the foreground window; Enter adds the text as a task for today, or with `n ` as a line at the end of the last-used note, and Escape cancels; either way the keyboard goes back to the window that had it | registers one hotkey (a clash is logged and skipped); writes only the Workspace's own files; foreground is taken only on the user's shortcut | turn Capture off, or uninstall Scratchpad (the hotkey is released) | approved: the owner chose capture from anywhere for the Workspace |
| 2026-11-10 | Drops onto the notch: with Scratchpad installed and Drop onto the notch on, text and links dropped on the island are added as lines to a Drops note (made if missing) in the Workspace's notes file instead of becoming shelf files; files and pictures still go to the shelf | writes only the Workspace's own notes file; nothing is read from the source app beyond what it hands over in the drop | turn Drop onto the notch off (drops go to the shelf as before), or uninstall Scratchpad | approved: the owner chose drops onto the notch for the Workspace |
| 2026-11-10 | Link titles for drops: a dropped https address is fetched once on a worker thread through Windows' `HttpClient` (no cookies, https redirects only, a 2 MB cap, a 10 s deadline) to read its page `<title>`, which is written onto the link's line in the Drops note if the line is still unchanged; failures log only the host | sends nothing but the GET for the address the user dropped; http and other schemes are never fetched | turn Drop onto the notch off, or edit the line (the title is then left off) | approved: the owner chose drops onto the notch with page titles |
| 2026-11-10 | Morning glance and evening prompt: once a day, on the first keyboard or mouse input after 4 AM (read with `GetLastInputInfo`, which only gives the time of the last input, never what it was), the resting pill shows today's task count and first meeting for 5 s; from 6 PM, once a day, it offers to move the tasks left to tomorrow, and does so only when clicked | reads the idle time and the Workspace's own tasks and calendar copies; changes tasks only on the user's click | turn Morning glance or the evening prompt off in Settings, or uninstall Scratchpad | approved: the owner chose leftovers carry over and a morning glance |
| 2026-11-10 | Recently deleted notes: a deleted note is kept in the Workspace's notes file for 30 days so it can be restored from the More menu, and dropped after that | writes only the Workspace's own notes file | restore or empty it from Recently deleted, or uninstall Scratchpad (the file stays in the data root) | approved: the owner chose delete with Undo and a Recently deleted list |
| 2026-11-10 | Color picker: with Color picker installed, Ctrl+Alt+P copies the whole desktop once into memory with GDI (`BitBlt` of the screen device context, user-scope) and shows it frozen in a full-screen, always-on-top window that takes the keyboard; clicking or Enter puts the picked color as text (HEX, RGB or HSL) on the clipboard and keeps it in a 12-color list in settings, Escape closes without copying | the screen copy stays in memory and is dropped when the picker closes; nothing is saved to disk, sent anywhere or logged except the copied color text; writes the clipboard only on a pick | Escape, or uninstall Color picker in Features (the hotkey is then released) | approved: the owner asked to carry on with the next roadmap feature |
| 2026-11-10 | Text snippets: with Text snippets installed, a low-level keyboard hook (`WH_KEYBOARD_LL`, user-scope, on its own thread) turns each key press into a character with `ToUnicodeEx` (in the mode that leaves the keyboard state alone) and keeps only the last 32 characters in memory, cleared on any caret key, shortcut or window change; when they end with a trigger it sends that many Backspaces and types the snippet as Unicode keystrokes with `SendInput`; its own keystrokes are marked injected and ignored. `{{clipboard}}` reads the clipboard text only when the snippet uses it | nothing typed is saved, logged or sent anywhere; the clipboard is never written; windows of elevated apps are not typed into (Windows blocks it) | uninstall Text snippets in Features (the hook is removed at once), or remove the snippet | approved: the owner asked for text snippets next |
| 2026-11-10 | Quick launcher: with Quick launcher installed, Ctrl+Alt+O shows a window of the pins the user added (apps, files and folders as full paths, sites as http(s) addresses) and some of Zeta's tools; choosing one opens it with `ShellExecuteW` "open", exactly as a double-click in Explorer would, or runs the Zeta tool. Pin icons are read from the shell (`SHGetFileInfoW`) when the launcher opens | runs only what the user pinned and then chose; no admin rights asked for; nothing is sent anywhere; pins are kept in settings | Esc, or uninstall Quick launcher in Features (the hotkey is released); pins are removed on its page | approved: the owner asked for the launcher next |
| 2026-11-10 | Mouse side buttons: with Mouse navigation installed and at least one app listed, a low-level mouse hook (`WH_MOUSE_LL`, user-scope, own thread) looks only at side-button (X1/X2) presses; when the foreground program is in the list, the press and its release are swallowed and Alt+Left or Alt+Right is sent with `SendInput`; every other event, and side buttons in any other app, pass through untouched | reads only which program is in front (its .exe name); nothing is stored or sent; no hook at all while the list is empty | remove the apps or uninstall Mouse navigation in Features (the hook is removed at once) | approved: the owner asked for mouse back/forward |

## Enforcement

`cargo xtask audit` scans `crates/`, `apps/`, `xtask/` and `tools/` for tokens
that indicate elevation, machine directories, service control or destructive
system commands (`xtask/audit-rules.txt` holds the list). A line that legitimately
mentions one annotates itself with `safety-allow: <reason>`; a whole file can be
exempted the same way in its first five lines. The audit is part of
`cargo xtask all`.

The guard is deliberately dumb: it cannot prove absence of risk, only that the
obvious escape hatches are not sitting in the source unnoticed.
