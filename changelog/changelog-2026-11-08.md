# Changelog — 2026-11-08

<!-- One file per day. Append only; never rewrite an earlier day. Written by tools/changelog.py. -->

## Added

- 00:45 — Added: drop pictures, links and selected text from a browser onto the island; they're saved as files in Zeta's data folder (links as .url shortcuts, text as .txt) and deleted again when you remove them. Fixed: the x on a shelf file vanished under the pointer and couldn't be clicked; the shake popup opened on any shake with the button down (now only while dragging files or pictures) and could linger after a click outside (now it closes at once).
- 01:18 — Added: Links and Music tabs in the island. Links lists the web addresses you've copied (from Clipboard history); click one to open it, or copy it again. Music shows what's playing in any app that appears in Windows' media controls, with its cover, progress and previous/play/next; while something plays, the resting pill shows its cover and moving bars. zeta --media-probe prints what's playing.
- 01:30 — Fixed: the shaken-open shelf showed Links and Music tabs it never filled (it now shows only the shelf); covers that arrive a moment after the title now show, and a track without a cover no longer asks for one every half second; saved browser drops are deleted once their item leaves the shelf; dropped names like NUL.txt and multi-line links can no longer produce broken files.
- 15:42 — Added: the island's Music card can now jump along the timeline (press or drag it), turn shuffle and repeat on or off when the playing app offers them, and set the system volume: drag or scroll the volume bar, or click the speaker to mute. zeta --media-probe also prints these.
- 15:49 — Added: when more than one app is playing, the Music card shows a switch button with the app's name; click it to follow the next app.
- 16:01 — Added: a Timer tab in the island (install Timer from Features if you don't see it). Pick Timer, Focus or Stopwatch: Timer counts down from 1 to 180 minutes, chosen on a ruler you drag or scroll; Focus runs 25-minute sessions with 5-minute breaks (every 4th break is 15) that start only when you say so; Stopwatch counts up. Pause, resume or stop it; while it runs, the resting island shows the time left. When time is up, Windows' alarm sound plays once and the island shows Time's up until you move on. A running timer survives restarting Zeta.
