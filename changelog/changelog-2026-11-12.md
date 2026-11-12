# Changelog — 2026-11-12

<!-- One file per day. Append only; never rewrite an earlier day. Written by tools/changelog.py. -->

## Added

- 02:33 — Screen recorder, in Everyday tools: Ctrl+Alt+Shift+R (settable) records the area you drag, or the whole screen, to an MP4 in Videos\Captures at 30 frames a second with the pointer drawn in; a small pill shows the time and Stop and stays out of the video, and the finished file is copied so it can be pasted into a chat or a folder
- 17:55 — App updates: a page listing every app winget can update (read when the page opens or on Refresh), with an Update button per app that asks first and runs winget for that one app; zeta --app-updates prints the list
- 18:12 — Connected devices: a USB and Bluetooth section on the Monitor page (with its own switch there) listing what is plugged in or paired, in plain words, read only; zeta --devices prints it
- 21:14 — Island position and look: seven spots (top centre, top corners, sides, bottom corners) and a pill or small round drop look, Automatic by default; it opens from its own corner and drops hang inward

## Changed

- 02:33 — Screenshots are copied as soon as you pick the area, with a switch to turn that off; Enter in the editor still copies the marked-up version
- 04:06 — Capture from anywhere: Shift+Enter starts a new line and each line becomes its own task (or, with n first, all of them go to your note); Esc from a capture opened over the Workspace goes back to it instead of closing the island
- 04:34 — Shortcuts: click a shortcut box and press the keys (Command bar, Screenshots, Screen recorder, Workspace capture); it shows what is held, refuses Shift alone, Esc cancels, and Zeta's own shortcuts pause meanwhile so pressing one records it instead of running it
- 05:00 — Command bar: the Quick launcher is folded into it. Ctrl+Alt+O opens the Command bar too, pins are edited on the Command bar page (App or file, Folder and Website buttons, no paths to type; Esc closes the website form), and an installed Quick launcher becomes an installed Command bar. The bar is shorter (six rows at a time), and the pin rows' buttons no longer cover the names
- 05:09 — Screen text capture: reading text after the languages had been listed (as the Screen text page does) could crash Zeta; the COM apartment Windows' recognizer lives in now stays up
- 05:16 — Esc closes more things: the confirm bars on Clipboard, Cleaner, Kill process and Uninstaller answer Cancel, the Ports Stop question steps back, the calendar and snippet forms cancel (and open with the cursor in them), and a note's menu over the editor closes before the note does
