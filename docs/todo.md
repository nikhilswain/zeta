# To do

What is left, in order. Tick items off and move them to the changelog when
they land.

## 0.1.3

- [x] Set configurable Ctrl+Space+Left, Right and Up for monitors 1, 2 and 3. Preserve custom shortcuts on upgrade.

- [x] Make Monitor focus, Battery tracker and Window picker independently installable in Features. Keep existing preferences and count each tool once (43 total).

- [x] Open an agent card for seven daily rows with exact request and token counts and a weekly API estimate.

- [x] Add a windows-only picker inside the Command bar, including app and display search.

- [x] Add optional daily Screen time reminders for individual apps on the Island.

- [x] Show the last seven days of Screen time, with per-app totals, active-day average and day selection.

- [x] Fix Codex price estimates, local-day boundaries and missing counts on compact Agents cards.

- [x] Remember the last Island section selected from the grid, tabs or pinned buttons across restarts.

- [x] Use the Island grid and surrounding buttons by default. Keep saved menu and button choices.

- [x] Update the regular installation in place for local testing. Create a clean test copy only on request.

- [x] Monitor focus under Windows, with optional Smart focus for editable fields across apps.
- [ ] Try the monitor shortcut across two displays with a chat, a browser search page, a code editor, a multi-field form and a modal dialog. Check that existing selections and caret positions survive the round trip.

- [x] Batteries under Monitor. Show laptop power transitions, supported device levels, low alerts and a pinned battery on the island.
- [x] Island indicators for recording time and pause, Cleaner and app updates, tray volume and display brightness.

- [x] 0.1.3 installed in place and published on GitHub and the site (2027-01-01). Verified the downloads, update feed and social image.

## 0.1.2

- [x] Show active scrolling tools on Home and Mouse & keyboard and review shared page summaries.
- [x] Command bar focus dismissal, Acrylic styling and pasted paths.
- [x] Shared capture picker, app icon, compact editor and recorder actions, pause and optional system and microphone audio.
- [ ] Try both audio sources with a pause and check native transitions on each display.

## Release

- [x] Installer: `cargo xtask dist` makes `dist\Zeta-Setup.exe`. Start menu
      entry, Installed apps entry, start with Windows, uninstall that asks
      about `%LOCALAPPDATA%\Zeta`. Running a newer setup file updates.
- [x] App icon: the island with a drop on orange, in the exe, shortcut,
      Installed apps, windows and tray (`python tools/icon.py` redraws it).
- [ ] Code signing, so SmartScreen does not warn on every download.
- [ ] Release build pass on a clean account or VM: first run, Features page
      with nothing installed, every feature switched on once.
- [x] Update check: reads `zeta.zerro.dev/version.json` once a day, shows
      "Zeta X is available" on Home and General.
- [x] Website catches up with `docs/website-updates.md` (count is 40).
- [x] 0.1.0 published on GitHub Releases (2026-12-11); the repo is public.
- [x] Setup: confirm a downgrade; say so when the Start menu, Installed apps
      or start-with-Windows step fails (0.1.1).
- [x] Clipboard history: stored pictures stop at 200 MB (0.1.1).
- [x] 0.1.1 published on GitHub Releases and on the site (2026-12-11).
- [x] 0.1.2 installed in place, published on GitHub Releases and live on the site (2026-12-23). Both downloads and the update feed were verified.
- [x] Tray flyout restyled like the website's.
- [x] Tray panel redone: buttons, volume, brightness, screen time; the owner
      chooses what it shows in General.

## Island redesign (in progress)

- [x] Position: top centre, corners, sides.
- [x] Look: the pill, or a small round drop that opens from where it sits.
- [x] Open and close animation fitted to each position.
- [x] Upright pill on the left and right edges, opening sideways.
- [x] Drag the island to any of eight spots, as a water drop.
- [x] Open on hover or on click.
- [x] Border: line in a colour, or a gradient that can turn.
- [x] Explore grid of sections, and round buttons pinned around the open island.
- [x] Island page: show, hide and reorder the island's sections.
- [x] Island page: drag to reorder sections, and a live preview of the open island.
- [x] Island: buttons around it arranged by dragging on the preview, with switch actions (pin, keep awake, mute mic, record), custom names, and an adjustable width.
- [x] Pinned buttons for actions (keep awake, mic, screenshot, record), and
      on a side with room when the island sits in a corner or at the bottom.
- [x] Gestures on the closed island: scroll for volume, swipe to skip.
- [x] Live bars on the closed pill and drop, moved by how loud the sound is.
- [x] Accessories: a Bluetooth headset's battery when it connects.
- Later island extras: calendar, notifications, media queue, watch faces.

## Later (add-ons after release)

Small and useful:
- [x] Screen time: how long each app was in front, per day, as an island
      section and a settings page. Zeta's own, not in Vorssaint.
- [x] Setup lets you choose the install folder; data lives beside the
      program there, and setup can move an install with its data.
- [ ] Screen time per website in browsers.
- [ ] Quick toggles: Wi-Fi, Bluetooth, dark mode, night light.
- [x] Displays: brightness, contrast, picture mode, colour, volume and input for each screen (DDC/CI).

Windows: window maximizer, auto-quit apps with no windows left.

Mouse and keyboard: scroll to zoom, focus follows mouse, mouse acceleration,
mouse button shortcuts, middle click, click debounce, key debounce, Win-key
layer.

Sound: audio priority (which output or mic wins when devices connect).

Tools: quit several apps, cleaning mode (locks keyboard and mouse), media
tools, camera preview, radial menu, wallpaper, a winget install and search
page next to App updates.

Not coming to Windows (hidden from Features): dock previews, dock click,
spaces order, quit window protection, Finder cut/paste and rename, disk
image installer, music block, extra brightness, Bluetooth sleep, mascot,
fan control.
