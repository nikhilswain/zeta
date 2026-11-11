# Changelog — 2026-11-11

<!-- One file per day. Append only; never rewrite an earlier day. Written by tools/changelog.py. -->

## Added

- 03:15 — Agents tab: GitHub Copilot and OpenCode usage, read from their own local logs and database; cards shrink to fit four agents
- 18:26 — Shelf: dropped links become link cards at once, as Vorssaint does; selected text still goes to the Drops note
- 18:26 — Island Clipboard tab in place of Links: history with picture thumbnails, click to paste into the last window, drag out, copy, pin, delete, search, pinned filter, clear recent
- 18:26 — Agents tab: Claude's real plan limits from Claude Code's own usage check, every 5 minutes
- 18:26 — Kill process: search running processes and end one, a whole app or a process tree, each after asking; Port manager rows can stop their app; both now sit in a new Developer section
- 20:20 — Hover tooltips on every icon-only button in Settings and the island; Features page pills centred beside their button; Kill process always groups by app, with a dropdown of each app's processes to end one or all
- 20:40 — Cleaner, in Developer: finds project build folders (node_modules, Rust target, .venv, .next, .NET bin and obj, Gradle and more), tool caches (npm, pnpm, pip, uv, Cargo, NuGet, Go, Playwright and more) and winget, Chocolatey and Scoop leftovers, and deletes the ones you tick, permanently and without following links
- 20:55 — Uninstaller, in Developer: everything installed, from Windows apps (winget's included) to Chocolatey, Scoop, global npm (nvm too), cargo install, pipx and uv, with size and install date, searchable and sortable; each uninstalls its own way after asking, and Chocolatey's command is copied since it needs administrator rights
- 21:47 — Command bar, in Everyday tools: Alt+Space (settable) opens one box for every app in Start (Store apps too, with their icons), pins, Zeta's tools and pages, sums (12 * (3 + 4), 200 + 15%, 5!), unit conversions (10 km to mi, 72 f to c, 3 gb in mb) and emoji (:fire pastes where you were typing), with a web search for anything else
- 22:07 — Command bar switches to open windows: type part of a window's title (a file, a page, a project) and Enter brings it forward, restoring it if minimised; with nothing typed it lists your open windows under the pins
- 22:27 — Screen text capture, in Everyday tools: Ctrl+Alt+T freezes the monitor under the pointer, drag a box around text or a QR code and it is copied (QR codes decoded in Zeta, text read offline by Windows' own recognition in your installed languages), with a pill saying what was copied
- 22:56 — Screenshots, in Everyday tools: Ctrl+Alt+S (settable) freezes the screen, drag an area or click for all of it, then mark it up with arrow, box, pen, marker and pixelate in five colours with undo, and copy it or save it as PNG

## Changed

- 20:41 — Quick launcher's Browse dialog lists files again (its filter had lost its separators)
- 22:27 — Command bar and Screen text capture settings fill in as soon as the page opens; the refresh ran before the page switched

## Decided

- 18:26 — Price updates for the Agents tab skipped: the bundled table covers current models
