# Changelog — 2026-11-09

<!-- One file per day. Append only; never rewrite an earlier day. Written by tools/changelog.py. -->

## Added

- 00:34 — Paste as plain text (Ctrl+Alt+V) is finished: it waits for the shortcut's keys to be let go (and does nothing if they are still held after 2 s), runs one paste at a time, and puts the original back marked private so clipboard history does not list it twice.
- 00:45 — Island downloads: a Downloads tab on the island lists what is downloading (size and speed) and the newest files in the Downloads folder; while something downloads the resting pill shows how much has come in. Click a file to open it, or its folder button to show it in Explorer. Works with every browser, as it reads only the folder.
- 03:54 — Fixed: the Sound settings page was empty; it now has a switch for the volume mixer, mic mute and the sound output picker, whose settings live on the island. Island downloads now shows the real size of a download in progress (Windows' folder listing lags behind), hides partial files left behind by old downloads, and names the browser downloading a file it has not named yet (Downloading in Microsoft Edge).
- 18:57 — Port manager: a page under Everyday tools lists the ports apps are listening on, with the app, its PID and whether other devices on the network can reach it; filter by port, app or PID, and copy a port. It only reads; stopping the app behind a port waits for Kill process.
- 19:09 — Scratchpad: Ctrl+Alt+N shows a small notes window and puts it away again (so does Escape). Notes are saved as you type, Copy all and Clear sit at the bottom, and a setting under Everyday tools can empty notes left unchanged for a day, a week or a month.
- 20:03 — Scratchpad keeps several named pads as tabs: add with + or Ctrl+T, double-click a tab to rename it, close asks first when the pad has text; a word count; notes move to notes.json and the old pad comes along
- 20:15 — Island Today tab: today's tasks (type call mom 5pm and the time is set), the selected note with a line field, and the focus timer, as tinted cards; with many tabs the strip shows icons and names only the open one
- 20:23 — Task reminders: a task with a time chimes when due and shows on the island's resting pill, which turns to Today
- 20:43 — Calendars: paste a Google, Outlook or iCloud iCal address in Settings and the Today tab shows today's and tomorrow's events, kept for offline and refreshed every 15 minutes
- 20:49 — Today cards: choose which cards the island shows, their order and which are wide, in Settings > Scratchpad
