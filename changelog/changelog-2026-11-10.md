# Changelog — 2026-11-10

<!-- One file per day. Append only; never rewrite an earlier day. Written by tools/changelog.py. -->

## Added

- 05:08 — Tasks understand tom for tomorrow, #tags and ! for important; deleted notes wait 30 days in Recently deleted
- 05:47 — The island's Workspace tab: notes, lists and Today as a bento grid in paper colours, with pages, a board look and the next event; set in Inter
- 06:03 — Workspace tiles: right-click or ⋯ for rename, colour, size, pin, duplicate and delete; 🗑 on hover with Undo; drag to reorder; new notes from templates (checklist, meeting notes, daily log); Recently deleted and the board look under ⋯
- 13:12 — Notes open inside the island: the tile grows to fill the Workspace, the line you're on shows its marks and the rest render, Enter continues lists, a toolbar for list, checkbox, quote and heading, dots to jump between notes; Ctrl+Alt+N opens the last note there and the separate Scratchpad window is gone; word counts skip list marks
- 15:12 — Today tile: To do and Done tabs, step through days, the day's calendar events under the tasks, a task menu (edit in place, priority, move to today, tomorrow, next week or the Inbox, delete) and a bell when the add line hears a time
- 15:23 — A checkbox line with a date in a note ("- [ ] send draft tmrw 5pm") is also a task: it shows on Today with the note's colour, rings at its time, and ticking it in either place ticks both; deleting the line deletes the task
- 15:33 — Week view: an Inbox column for undated tasks, then a column per day with its calendar events and tasks; drag a task to another day (or back to the Inbox), and add straight into any column
- 15:47 — Calendar view: a month grid with a coloured dot per event (each feed its own colour, tasks green) and a collapsible panel for the picked day; a day's timed list with Now marked; a year of tiny months that brighten on busy days; Start notes on an event opens its meeting note
- 16:01 — Search across notes, tasks and events from the island's search button, grouped by kind; Enter or a click jumps to the note, the task's day or the event's day. Capture from anywhere: Ctrl+Alt+Space (settable) opens one add line; Enter adds a task for today, or with n a line to your last note
- 19:16 — Drops onto the notch: dropped text and links go to a Drops note, and links get their page title. Leftovers: from 6 PM the pill offers to move what's left to tomorrow, once a day. Morning glance: on the day's first input the pill shows the task count and first meeting for 5 seconds; clicking it opens the Workspace
- 19:33 — Settings: the Scratchpad page is now Workspace, with the look (bento grid or board columns), switches for drops, capture (with its shortcut), leftovers, the evening prompt, the morning glance and the reminder chime, and a Calendars list with a colour per feed, Refresh all, and an Add calendar form. Old notes are now cleared at start and once a day
- 19:48 — Fixes from review: an open note no longer loses lines that capture or drops added; calendar hosts never show a user name or token; feeds with the same name show their own status; events that span days show on every day; Start notes picks the exact occurrence; 29 Feb waits for a leap year; a tasks or notes file that won't load is kept aside as .json.broken
- 20:19 — Fixes: Enter makes a new line in a note again (and Backspace at a line's start joins it up); clicking or dragging a note by its text works; tasks drag between days in the Week; Enter opens the first search result. The island smoke now clicks, drags and types through 32 checks
- 20:50 — Today: drag a task up or down to reorder the day; a task carried over from an earlier day joins today where you drop it. Timed tasks keep their place by time
- 21:15 — Color picker: Ctrl+Alt+P freezes the screen and shows a magnifier under the pointer; click (or Enter) copies the color as HEX, RGB or HSL, Tab switches the format, arrows move a pixel, Esc cancels. Its settings page sets the format and keeps the last 12 colors to copy again. Install it from Features
- 21:42 — Text snippets: type a trigger like ;date in any app and it turns into its text, with {{date}}, {{time}}, {{datetime}} and {{clipboard}} filled in. Add, edit and remove them on the Text snippets page. Install it from Features
- 22:13 — Quick launcher: Ctrl+Alt+O opens a panel of your pinned apps, files, folders and websites plus Zeta's tools (color picker, new note, add a task, settings). Type to search, arrows to move, Enter to open, Esc to close. Pin things on its settings page. Install it from Features
