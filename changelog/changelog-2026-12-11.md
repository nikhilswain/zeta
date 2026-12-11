# Changelog — 2026-12-11

<!-- One file per day. Append only; never rewrite an earlier day. Written by tools/changelog.py. -->

## Added

- 15:13 — 0.1.1 published: release v0.1.1 on GitHub (setup, zip, checksums) and the site at 0.1.1 (site commits 274a30d, 6d4ccbe).

## Changed

- 04:55 — Website backlog closed: every entry in docs/website-updates.md is live except the island demo's pinned buttons in corners
- 05:26 — Clipboard history: stored pictures stop at 200 MB in total, the oldest unpinned going first; picture files no entry points at are removed when the app starts
- 05:26 — Setup asks before an older setup file replaces a newer version (and refuses with --quiet), and tells the person when the Start menu shortcut, the Installed apps entry or start at sign-in could not be set
- 05:26 — Side buttons and Scroll without a wheel share the Back button: hold and move scrolls, a plain click goes Back in a listed app (SAFETY.md row 2026-12-11)
- 05:26 — Tray panel: an Island switch as its first button, a darker tint over Acrylic, and no Windows-drawn close button in the corner (the panel and the command bar lose their system menu)
- 17:07 — Website: the island demo's Workspace now opens notes, has the calendar's Day and Year views and side panel, search, and the menus (site commits 6e229fc..2ae1b0c).

## Verified

- 04:21 — 0.1.0 is on GitHub Releases and the repo is public; the website offers the download, lists 40 tools and serves version.json, and zeta --update-check reads it
- 05:26 — Version 0.1.1 with its release notes; not published yet. cargo xtask all passes
