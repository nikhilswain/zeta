# Website updates

Changes in the app that the website (`E:\Projects\zeta-hq\site`) does not show
yet. The website session reads this file, updates the site, then moves the
entries it handled to **Done** with the site commit.

Facts here come from the app as built. Keep the site's rules: no invented
features, product claims only from `src/content/features/*.md`, name only in
`site.config.ts`, and run `npm run build` (the SEO check) before pushing.

The site's feature count and the demo's `IMPLEMENTED` list should match the
app's `IMPLEMENTED` in `crates/core/src/lib.rs`. The 0.1.3 catalog
has **43** tools. Count unique IDs in available feature pages when building
the homepage and social image.

## To do

The local update and clean-profile test commands are developer tools.
Keep them out of public downloads and feature counts.

## Done

### 2027-01-01 · Monitor shortcuts, battery alerts and window search (0.1.3)

Site commit `84c8489` updates the downloads, version feed, changelog, feature
pages and Settings demo. The new social preview draws the System panel and
an accessory battery reading. The tool count comes from the catalog at build
time. The demo and installed app both list the same 43 tool IDs.

#### Feature catalog

- The 43 tools include Monitor focus under Windows, Battery tracker under Monitor and Window picker under Everyday tools. Each can be installed or removed separately. When only Window picker is installed, the Command bar shortcut opens the window list directly.

#### Monitor focus

- Windows > Monitor focus can switch the keyboard to another display without moving the mouse. Off until enabled. Ctrl+Alt+F cycles nonempty displays. Optional direct shortcuts for the first three screens use Ctrl+Space with Left, Right and Up respectively. A standalone Ctrl+Space tap passes through on release in the original window. All four shortcuts are configurable.
- Choose last active or frontmost window and exclude executables. Optional Smart focus works across apps that expose editable fields through Windows accessibility. It keeps the current typing position, can pick a single field or a main editor alongside search, and leaves focus alone when the choice is unclear. It never types or sends anything.

#### Batteries

- Settings > Monitor > Battery tracker is opt-in. Use Battery for PC power and Connected devices for accessories. The System tab shows a Batteries card when readings are available. Open it for individual levels. A pinned battery appears on the resting island when other activity permits.
- Optional alerts cover PC power and charging changes, device connections with a reported level, and low charge (10%, 20%, 30% or Off). The devices list shows Bluetooth connection state and reported battery levels where available. No universal accessory charging or time-to-full claim.

#### Island layout

- New profiles start with Grid and Buttons around the island enabled. Explore opens a grid of sections. The defaults put Explore and Timer on the left, Settings and Mixer on the right, and Music below when space allows. Existing profiles keep their saved options.

#### Island activity

- Three independent switches in Island settings show recording time and pause state, Cleaner and app update activity, or the volume and brightness set through Zeta's tray and Displays. Each starts off.
- Cleaner shows the current item number and the total. A scan or app update displays its status without guessing how much time remains. The drop and upright pill show a compact percentage or icon.

#### Remembered Island section

- Selecting a section from Explore, the header or a pinned button makes it the one Zeta reopens. File drops, reminders and other temporary views keep the previous choice. Hidden or unavailable sections stay out of view.

#### Agents

- The Island shows today's token and request counts on compact cards too. API estimates cover GPT-6.3 Astra, GPT-6.2 Astra and GPT-6.2 Sol, with cached tokens and long requests priced separately at standard rates. A subscription bill can differ.
- An unknown rate shows “No rate” and the chart uses tokens. Local day totals also account for half-hour and quarter-hour time zones.

#### Screen time

- Week in the Island shows the last seven local dates including today. The total, most-used apps and average for days with activity all use the same period. Pick a bar to see one day. Pick it again or select Week to restore the summary.
- Screen time settings shows the weekly total, active days and most-used app. Excluded apps stay out of the figures.

#### Daily reminders

- In Screen time settings, select a recently used app under Daily reminders. Start at one hour and adjust it from five minutes to four hours, or choose Off to remove the reminder. Each app has its own daily progress.
- Only time already counted by Screen time counts toward reminders. Apps left out of tracking are paused. The resting Island shows a short notice when a threshold is crossed. Apps keep running. The Island must be enabled.

#### Window picker

- Open the Command bar, then choose Windows or press Ctrl+Tab. Search across open windows by title, program name or display number. Display numbering matches Monitor focus on multi-display setups. Ctrl+Tab returns to all results with the query intact.
- An empty search puts the previous foreground window last. Tab and Shift+Tab cycle, Enter switches, and Esc closes. Windows mode omits web search and app launches. The system Alt+Tab shortcut stays unchanged.

#### Agents history

- Select an agent in the Island for the last seven local dates, newest first. Each row shows request counts, token counts and the API estimate for that provider. The last row sums the week. The back arrow returns to all agents.
- Days without activity show a dash for the estimate. If any price is unavailable, the affected day and weekly total show “No rate” while counts remain available.

### 2026-12-23 · Settings, command bar and capture (0.1.2)

Site commit `4dac04c` updates the downloads, update feed, release notes,
feature pages and Settings demo. Two tests cover scrolling status.

- Home and Mouse & keyboard name active scrolling tools. The tray button is called Wheel tweaks. Island no longer assumes a position, and Clipboard can show Paste as plain text on its own.
- Command bar closes on focus loss, with rounded corners, Acrylic where available and six complete rows. Paste a drive path, including Explorer's quoted paths, and press Enter to open it. Missing paths stay in the bar.
- Screenshot and recording shortcuts open a shared selector with the requested mode selected. When both features are available, pick Screenshot or Record before dragging. Click or press Enter for the whole screen. The editor uses icon buttons with tooltips.
- Record offers system audio and microphone switches. Both start off each time. System audio includes other programs playing on the default output. Both sources mix into one audio track. Pause, Resume and Stop are icons on the timer.

Everything below went live on 2026-12-11 with these site commits
(`nikhilswain/zeta-site`):

- `2eee1c1` feature pages, guides and topics: five new tools, the Quick
  launcher folded into the Command bar (with a redirect), 40 tools, released
  wording.
- `1e0668b` demo: the new Settings pages, the tray panel, pins and
  press-to-record shortcut boxes, the app icon.
- `36d4d77` release 0.1.0: downloads from GitHub Releases with checksums,
  Download and About rewritten for the installer and the update check,
  `/version.json` (made from the site's config and checked by the build),
  the release note, and a social image address that changes with the count.
- `1c6bb8c` island demo: eight spots, drag, look, border, Explore, round
  buttons, sound bars, scroll on the closed island, Screen time, and its
  Settings page.
- `edab750`, `a0105ae` Screen time on the home page's island tabs; blur
  behind the demo's panels.
- `8210af0` island demo: the Screenshot round button; the buttons already
  moved to the far side in corners (now tested for every spot).

The island demo's Workspace caught up with the app on 2026-12-11 (site
commits `6e229fc`, `26ead33`, `83ecc09`, `2ae1b0c`): notes open and can be
edited, the calendar has Day, Month with its side panel and Year, search,
the More and New menus with Board columns, the note and task menus with
Undo, and the Today tile's day arrows. Dragging followed (`21b385b`,
`6a589e5`, `454f800`): note tiles, tasks between the Week's days, and the
Today tile's order. Not in the demo: Capture, and text dropped onto the
island going to a Drops note. Since `e89b775` the demo starts with the
gradient border, the Grid menu and the round buttons, by the owner's wish;
a new install still starts with a line, tabs and no buttons.

0.1.1 went live on 2026-12-11 with site commits `274a30d` (the tray panel's
Island switch in the demo, and the wording for the four entries below) and
`6d4ccbe` (version, downloads and checksums, the release note, the demo's
"What's new" list):

### 2026-12-11 · Tray panel: an Island switch
- A seventh button, first in the grid: **Island** (glyph E8BD), a switch for
  the island itself, the same setting as Settings > Island > Island. Shown
  when the island is installed, on unless the island was turned off, and it
  has a chip under Settings > General > Tray panel like the others.
- The panel's background is darker (a strong tint over Acrylic).
- For the site: `src/demos/settings/pages/tray-data.ts` BUTTONS, the
  `tileOn` and `tileSay` tables in `src/demos/os/os.ts`, and the "up to six"
  sentence in `src/content/features/island.md` (now up to seven).

### 2026-12-11 · Clipboard history: pictures stop at 200 MB
- Stored pictures are capped at 200 MB in total. Past that, the oldest
  unpinned pictures go; pinned ones and the newest stay. Text is unaffected.
  `clipboard-history.md` says how much is kept ("It keeps 200 entries...").

### 2026-12-11 · Side buttons and Scroll without a wheel share the Back button
- With the Back side button as the scroll trigger and the same button set to
  Back in a listed app: hold and move scrolls, a plain click goes Back.
  Before, one of the two stopped working. `side-buttons.md` and
  `scrolling.md` can say so.

### 2026-12-11 · Setup
- Running an older setup file over a newer install asks first ("Go back to
  the older version?"); with `--quiet` it refuses and changes nothing.
- If the Start menu shortcut, the Installed apps entry or start at sign-in
  could not be set, setup says so at the end instead of only logging it.
  `download.astro` lists what setup does.

### 2026-11-24 · Pinned buttons in corners, and a Screenshot button (demo)
- The island demo lacked the Screenshot button; done in `8210af0`.

For the next release: set `version`, `release.date` and the downloads'
`sha256` and `sizeBytes` in the site's `src/site.config.ts` and add a note in
`src/content/releases/`. `version.json` follows the config.


### 2026-12-08 · Release 0.1.0: downloads and version.json
- Downloads are on GitHub Releases of `nikhilswain/zeta` (public from
  0.1.0). Links that always give the newest release:
  - setup: `https://github.com/nikhilswain/zeta/releases/latest/download/Zeta-Setup.exe`
  - release page: `https://github.com/nikhilswain/zeta/releases/latest`
  - the zip is named per version (`Zeta-0.1.0-windows-x64.zip`), so link it
    from the release page or update the link each release.
- The site cannot host the setup file itself: it is about 30 MB and
  Cloudflare's static assets stop at 25 MB a file.
- Publish `public/version.json` so the app's update check works (until then
  General says "Could not check for updates"). Exactly:
  `{"version":"0.1.0","url":"https://zeta.zerro.dev/download"}`.
  `url` must start with `https://zeta.zerro.dev/` or the app falls back to
  the home page; it is the page the app opens, so it should exist and hold
  the download button. Bump `version` with every release.
- Download buttons and any "coming soon" wording can go live. Say it is
  not code-signed yet: SmartScreen shows More info, then Run anyway.
- Source is public now: link the repo where the site mentions GPL.

### 2026-12-08 · Scroll without a wheel, fixes
- The Ctrl+Alt trigger is now **Ctrl and the left Alt** (the right Alt is
  AltGr on many keyboards). While it scrolls, Zeta lifts those keys for other
  apps so the scroll is a plain scroll, not Ctrl+Alt+wheel (which Windows
  reads as Magnifier zoom and browsers as zoom). It starts after the mouse
  has moved 10 px. Pressing another key gives the keys back, so shortcuts
  still work.
- This uses a keyboard hook that exists only while the Ctrl+Alt trigger is
  chosen and looks only at Ctrl and Alt. If `about.astro` lists the hooks,
  add it.
- Letting go of a trigger button after a drag that scrolled nothing no
  longer clicks it (it used to send Back in a browser with the Back side
  button and the Circle gesture). A click with a slightly unsteady hand
  (within 24 px) still clicks.

### 2026-12-08 · Clipboard history
- Copying or pasting an entry from the island, the tray panel or Settings no
  longer records it again as a new copy; the entry keeps its place and time.

### 2026-11-29 · New tray panel

The panel that opens with a click on Zeta's tray icon was redone. Any
screenshot or description of the old one (three tiles and a long "Recent
clipboard" list) is out of date.

- **Header**: "Zeta" and a gear that opens Settings (the wide "Open
  settings" button at the bottom is gone).
- **Buttons**, three to a row, up to six: Keep awake, Mute mic, Screenshot,
  Record screen, Clean links, Reverse scroll. Switches light up when on;
  Screenshot and Record screen close the panel and start at once (Record
  reads "Stop recording" while one runs). Only installed features show.
- **Sliders** in one card: **Volume** (new; the speaker icon mutes) and
  **Brightness** for each screen.
- **Screen time today**: the day's total and the two most used apps
  ("3h 12m", "Visual Studio Code 1h 45m · Chrome 52m"); a click opens the
  Screen time page.
- **Recent clipboard** is now optional and off by default; when on it shows
  the last three entries.
- **You choose what it shows**: Settings > General > Tray panel has a chip
  for each button and section.
- Suggested site copy: "One click on the tray icon: your switches, volume,
  brightness and today's screen time."
### 2026-11-25 · Displays page keeps up

- Fix: the Displays page showed an old brightness after leaving it and
  coming back, and did not notice a change made in the tray panel. It now
  asks the screens again each time it is opened.

### 2026-11-24 · Pinned buttons in corners, and a Screenshot button

- **Pinned buttons no longer vanish when the island sits in a corner or at
  the bottom.** A side with no room sends its buttons to the far side (a
  second column there); with the island at the bottom of the screen, the
  bottom row sits above it.
- New pinned action: **Screenshot** (camera icon). It closes the island and
  starts a screenshot, as the shortcut does. Shown only when Screenshots is
  installed.
### 2026-11-24 · Scroll on the closed island

- **Scroll up or down on the closed island** to change the volume; the pill
  shows the new level ("62%") for a moment. Works whether or not anything
  is playing.
- **Swipe sideways** with two fingers on a touchpad (or tilt the wheel) for
  the next or previous track; the pill says "Next" or "Previous".
- While you scroll, the island stays closed instead of opening on hover.
- New switch: Settings > Island > **Scroll on the closed island** (on by
  default).
### 2026-11-24 · Live bars on the closed island

- While something plays, the bars on the closed pill now **move with the
  sound**: they jump on a beat and sink in a quiet passage (four bars, was
  three moving on their own).
- The **drop** and the upright pill on a side edge show the same bars in
  their middle while something plays; before they showed nothing.
### 2026-11-24 · Choose where Zeta is installed

- **Setup asks where to put Zeta.** The first box offers the usual folder
  (Yes) or "choose another folder or drive" (No), which opens Windows'
  folder picker; Zeta goes in a `Zeta` folder inside the one picked. Still
  no administrator rights.
- **In a chosen folder, everything is kept there**: settings, clipboard
  history, shelf, notes and Screen time live in `Data` beside the program,
  so nothing is kept on C. In the usual folder nothing changes.
- **Moving an install**: run setup again, answer No to "update it there",
  pick a folder; the program and its data move together.
- **Uninstall** only removes Zeta's own file and, when asked, its data;
  anything else in the folder stays.
- For scripts: `Zeta-Setup.exe --install --quiet --dir D:\Apps`.
- Download and FAQ copy that says "installs to your user folder" should now
  say you can choose the folder.

### 2026-11-24 · Screen time (new feature, not in Vorssaint)

- New feature **Screen time** (`screenTime`, Everyday tools; the count is
  now 40). It shows how long each app was in front, per day. It is Zeta's
  own: the macOS app has nothing like it, so the feature list needs a new
  entry rather than a renamed one.
- **Island section "Screen time"** (clock icon, indigo tile in Explore):
  on the left the day's total ("4h 11m"), a line under it ("7 apps · you
  average 4h 15m a day", or "1h 2m more than your average" for another
  day), a Day/Week switch, and bars: the day's 24 hours, or the last seven
  days (click a day to see it). On the right the apps, most used first,
  each with its icon, its time and a bar in the icon's own colour.
- **Settings page** (Everyday tools > Screen time): today's total and apps
  ("1h 50m · opened 12 times") with Leave out on each, Away after (1, 2, 3,
  5 or 10 minutes; 3 by default), Keep counting while sound plays (on by
  default: a video, call or game in the front app counts with no input),
  the apps left out with Count again, and Delete history.
- For the privacy text: it notes only which program is in front, every two
  seconds. No window titles, web addresses or keystrokes; nothing leaves
  the PC. The lock screen, sleep and time away are not counted. 90 days
  are kept in `usage.json` in Zeta's data folder.
- Not built: per-site time in browsers, app limits and reminders, a weekly
  report. Do not claim them.

### 2026-11-23 · Update check (the site must publish a file)

- **The site needs a new file: `https://zeta.zerro.dev/version.json`.**
  Zeta reads it at most once a day (and on Check now in Settings >
  General) and shows "Zeta X is available" on Home and General when the
  version in it is higher than the installed one. Until the file exists
  the General page says "Could not check for updates". Shape:
  `{"version": "0.1.0", "url": "https://zeta.zerro.dev/download"}`.
  `version` is three numbers (a leading `v` is allowed); `url` is the page
  Get it opens and must start with `https://zeta.zerro.dev/`, otherwise
  Zeta opens the front page. Keep it under 16 KB, served without a
  redirect, and bump it with each release (put it in `public/`).
- For the privacy text: the check sends nothing but that one request (no
  version, id or settings), downloads and installs nothing, and has a
  switch (Check once a day, on by default).

### 2026-11-23 · Tray flyout restyled like the site's first demo

- The app's flyout now matches the look the owner liked on the site: the
  title "Zeta" with no gear, three large tiles per row (104 x 96, icon top
  left, label bottom left; on is a filled tile in the opposite of the
  theme: near-black in light, near-white in dark), brightness sliders,
  a "Recent clipboard" heading, and a full-width Open settings button at
  the bottom. The demo's flyout can go back to that design.

### 2026-11-23 · App icon

- Zeta has its own icon: the site's mark (the island with a drop) on the
  site's orange `#ff4a1c`, with the drop redrawn as a liquid teardrop that
  hangs from the island by a smooth neck, and a paper-coloured dot. The
  master is `apps/zeta/assets/zeta.svg` in the app repo (drawn by
  `tools/icon.py`). The site's `public/brand/mark.svg`, favicon and any
  app screenshots that show a title bar, taskbar or tray icon can follow
  it. The tray icon is the shape alone: white on a dark taskbar, black on
  a light one.

### 2026-11-22 · Installer

- Zeta now has an installer. `Zeta-Setup.exe` installs for the
  current Windows account with no administrator prompt: the app goes in
  `%LOCALAPPDATA%\Programs\Zeta`, with a Start menu shortcut and an entry
  in Installed apps. It starts with Windows by default (switch in Settings >
  General). Running a newer setup file updates in place and keeps settings.
  Uninstall asks whether to also delete the data. The download page can
  now offer a setup file; it is not code-signed yet, so SmartScreen warns.

### 2026-11-18 · Island: choose and order its sections

- The Island page has a Sections list: every section (Workspace, Shelf,
  Clipboard, Music, Timer, Mixer, System, Downloads, Agents) with a switch
  to show it and arrows to move it up or down. The island's tabs, the
  Explore grid and the round buttons follow it. A hidden section keeps
  working; it only loses its tab, tile and button.
- 2026-11-19: the list is now compact rows with a tick box, a coloured icon
  and arrows; rows also drag to reorder. Beside it is a live preview: a
  picture of the open island on the section you click, drawn with your
  menu style, border, section order and round buttons, using sample
  content. A hidden or not-installed section shows dimmed. Good material
  for a site screenshot of the Island page.
- 2026-11-19: tiles in the island's Explore grid drag to reorder the
  sections (same order as the list in Settings). Explore tiles now carry
  the same coloured icons as the Settings list, so older Explore
  screenshots are out of date. The animated gradient border turns once
  every three seconds (was eight).
- 2026-11-19: the round buttons around the island are now arranged on the
  Island page's preview: drag a button to the left, right or below, add
  one with the plus on a side, click one to change what it opens or
  remove it. The nine dropdowns are gone.
- 2026-11-19: buttons around the island can also be switches: Pin open
  (the island stays open until unpinned), Keep awake, Mute mic and Record
  (start or stop a screen recording); the last three show only when their
  feature is installed, and a switch that is on has a brighter ring. Each
  button can be given its own name (its tooltip). The open island's width
  is adjustable from 520 to 660, by a slider on the Island page or the
  handle on the preview; the Workspace keeps its own width.

### 2026-11-17 · Island: Explore grid and buttons around the island
- New "Menu" choice on the Island page: Tabs (as before) or Grid. With
  Grid, the header shows an Explore button; Explore lists every section
  (Workspace, Shelf, Clipboard, Music, Timer, Mixer, System, Downloads,
  Agents) as tiles, five to a row, with a tick on the one last open.
- New "Buttons around the island" switch: round buttons to the left, the
  right and below the open island, up to three a side, each opening
  Explore, Settings or a section. Chosen per slot on the Island page.
  Defaults: Explore and Timer on the left, Settings and Mixer on the right,
  Music below. A side with no room on screen shows none.
- Both are off by default.

### 2026-11-17 · Scroll without a wheel
- Holding Shift while pressing the trigger button leaves the button to the
  app, so right-button drags (chess arrows, mouse gestures) still work.
- A click on the trigger button that moves a little is still a click.

### 2026-11-16 · Displays (new feature, app id `brightness`)
- A Displays page (Energy & display) with a card per screen: brightness
  and contrast sliders, picture mode, colour temperature, speaker volume
  and mute, and input (HDMI, DisplayPort...), so the monitor's own buttons
  are not needed.
- Works over DDC/CI, the control channel in the video cable; each monitor
  gets only the controls it says it supports. A laptop's own screen gets
  brightness.
- Picture modes the monitor does not name in a standard way show as
  "Mode 1", "Mode 2"...
- Switching input asks first, because the monitor then stops showing the PC.
- The tray flyout has a brightness slider for each screen.
- Picture modes can be given names (monitors do not report what they call
  them); the mode last picked is remembered.
- Nothing runs in the background: screens are read when the page or the tray flyout opens, or
  on Refresh, and a change is sent only when a control is moved.
- The feature count is now 39.
- Site work: `src/content/features/displays.md` (`appIds: ["brightness"]`),
  the demo's `IMPLEMENTED`/`PAGES`; a guide like "change monitor
  brightness from Windows without the buttons" fits.

### 2026-11-14 · Scroll without a wheel (Scrolling page)
- For a mouse with a broken or missing wheel: hold a trigger and move the
  mouse to scroll. The pointer stays where it is while you scroll.
- Hold: right button (default), middle button, back side button, or Ctrl+Alt.
  A plain click of the button still works as a click.
- Movement: Swipe (drag the page like a touchscreen, up, down or sideways)
  or Circle (turn the mouse clockwise to go down, the other way to go up;
  about 30 degrees a notch, so small circles scroll forever).
- Speed (slow, normal, fast) and Reverse direction.
- Off by default. It is a switch on the Scrolling page, not a feature of its
  own, so the feature count does not change.
- Site work: a section on the scrolling feature page; a guide like "scroll
  without a mouse wheel on Windows" fits.

### 2026-11-13 · Island position, look, drag and click
- The island can sit in eight spots: top centre (as before), top left, top
  right, left side, right side, bottom centre, bottom left, bottom right.
  Spots other than the top centre keep clear of the taskbar.
- Drag the island to move it (when open, by the small bar at its top): it
  turns into a drop of water that stretches into a teardrop as it is
  pulled and gathers back when still, and when let go it glides to the
  nearest spot.
- With several screens it follows the app in front; dragging it to a screen
  keeps it there (the "Follow the app in front" switch turns that back on).
- Two looks: the pill, or a small round drop. "Automatic" (the default)
  shows the pill on the four edges and the drop in the corners. On the left
  and right edges the pill stands upright and the panel opens sideways
  from the edge.
- Border, so it shows on dark backgrounds: Off, Line (default, in white,
  blue, purple, green, orange or pink) or Gradient, which can turn slowly
  around the island ("Animate the gradient").
- Opens on hover (default) or on click; on click it closes when you click
  anywhere else.
- Opening springs out like a droplet; closing is quicker than before.
- All of it is on the Island settings page (Position, Look, Border, Opens, Follow the app in front).
- Site work: a line or two on the island's feature page, and the demo could
  show a corner drop and the drag.

### 2026-11-12 · Connected devices (new feature, `connectedDevices`)
- A "USB and Bluetooth" section on the Monitor page: each device plugged in
  over USB and each paired Bluetooth device, with a plain kind (Input,
  Camera, Audio, Storage, Wireless adapter...) and maker when Windows knows
  it. Hubs and a device's internal parts are left out.
- Turned on with its own switch in the Monitor page's Readings list (or in
  Features). Refreshes every few seconds while the page is open.
- Read only, from Windows' device list; nothing changes and nothing is sent.
- Bluetooth devices show as "Paired": Windows lists paired devices, not
  whether each is connected this second.
- Site work: `src/content/features/connected-devices.md`
  (`appIds: ["connectedDevices"]`), and the demo's `IMPLEMENTED`/`PAGES`
  (it lives on the Monitor page, like the readings).

### 2026-11-12 · App updates (new feature, `appUpdates`)
- A settings page (Everyday tools) listing every app winget can update:
  name, id, source (winget or msstore) and "current → available" version.
- The list is read when the page opens and on Refresh, by running the
  user's own `winget upgrade` hidden. Nothing runs in the background.
- **Update** on a row asks first (Esc cancels), then runs
  `winget upgrade --id <id> --exact` for that one app; an installer that
  needs admin rights gets Windows' own prompt. No "Update all".
- Zeta sends nothing itself (winget talks to its own sources), never accepts
  agreements for the user, and can't roll an update back.
- Needs winget (App Installer), which Windows 11 has.
- Site work: `src/content/features/app-updates.md` (`appIds: ["appUpdates"]`),
  add it to the demo's `IMPLEMENTED`/`PAGES`, and `about.astro` if it lists
  programs the app runs (it runs winget). A guide like "update all apps on
  Windows 11 with winget" could lead with the built-in `winget upgrade --all`.

### 2026-11-12 · Quick launcher folded into the Command bar
- The Quick launcher is no longer a feature of its own. It is gone from the
  Features page, and an old install of it becomes an install of the Command bar.
- **Ctrl+Alt+O** now opens the Command bar, as a second shortcut next to the
  settable one (Alt+Space by default). It is skipped when the settable
  shortcut is already Ctrl+Alt+O.
- Pins live on the Command bar's settings page: **App or file…** and
  **Folder…** use the Windows pickers, and **Website** opens a small form
  (address and an optional name; Enter adds it, Esc cancels). Pins can be
  moved up or removed, and a pin whose file is gone shows "Not found".
- Before anything is typed, the bar shows pins first, then open windows and
  Zeta's tools (unchanged).
- The bar is shorter: six rows show at once instead of seven or eight.
- Site work: remove or redirect `src/content/features/quick-launcher.md`
  (`/features/quick-launcher` → `/features/command-bar`), move its pin facts
  and Ctrl+Alt+O into `command-bar.md`, drop `quickLauncher` from the
  demo's `IMPLEMENTED` and `PAGES` in `src/demos/settings/pages.ts`, and fix
  the mentions in `color-picker.md` ("Quick launcher" in `where` and the
  body), `topics/mac-apps-for-windows.md` and the 0.1.0 release note (leave
  the release note as history, or add a line).

### 2026-11-12 · Screen recorder (new feature, `screenRecorder`)
- **Ctrl+Alt+Shift+R** (settable) starts it: drag an area, or click for the
  whole screen; Esc cancels the pick. Press the shortcut again, or click the
  pill, to stop.
- Records an MP4 (H.264) to `Videos\Captures`, with the pointer drawn in
  (a switch turns that off).
- A small pill shows the time and stops the recording; it stays out of the
  video.
- When it stops, the video file is put on the clipboard so it can be pasted
  into a chat or a folder (a switch, on by default).
- Local only: nothing is sent anywhere. The settings page has the shortcut,
  the two switches and Open folder.
- Default Ctrl+Alt+Shift+R because Ctrl+Alt+R belongs to Window layout's
  Restore.
- Site work: a new `src/content/features/screen-recorder.md` (seoTitle ≤60,
  seoDescription ≤160, `appIds: ["screenRecorder"]`), add it to the demo's
  `IMPLEMENTED`/`PAGES`, and a line in `about.astro` if it lists what the app
  writes (it writes video files to Videos\Captures).

### 2026-11-12 · Screenshots
- The picked area is copied to the clipboard as soon as it is picked
  ("Copy each screenshot right away", on by default); Enter in the editor
  copies the marked-up version over it.
- Pen and marker draw smooth curves.
- The shortcut is set by pressing it (see Shortcut boxes).

### 2026-11-12 · Shortcut boxes
- Settable shortcuts (Command bar, Screenshots, Screen recorder, Workspace
  capture) are set by clicking the box and pressing the keys, not by typing.
  It shows what is held, needs Ctrl, Alt or Win (Shift alone is refused),
  and Esc cancels. Zeta's own shortcuts pause while a box listens.
- A shortcut another app already holds never reaches Zeta; after two seconds
  the box says another app may own it.

### 2026-11-12 · Workspace capture
- In the capture box (Ctrl+Alt+Space), **Shift+Enter** starts a new line and
  each line becomes its own task. Starting with `n ` sends everything to the
  note instead.
- Esc over an open Workspace goes back to it instead of closing the island.

### 2026-11-12 · Clipboard history
- Pinned items come first, in the island's Clipboard tab and in Settings, as
  they already did in the tray.

### 2026-11-12 · Esc closes things
- Confirm questions (clear clipboard, Cleaner delete, Kill process, Uninstall)
  answer Cancel on Esc; the calendar, snippet and pin website forms cancel on
  Esc. Probably not worth a site line on its own; fold into pages if useful.
