# Changelog — 2026-12-08

<!-- One file per day. Append only; never rewrite an earlier day. Written by tools/changelog.py. -->

## Changed

- 21:09 — Scroll without a wheel: letting go of the trigger button after a drag that scrolled nothing no longer clicks it (no more Back in the browser after a straight drag in Circle); a click with a slightly unsteady hand still clicks.
- 21:09 — Clipboard history: copying or pasting an entry from the island, the tray or Settings no longer records it again as a new copy.
- 21:14 — Scroll without a wheel: the Ctrl+Alt trigger lifts Ctrl and the left Alt for other apps while it scrolls, so the scroll is plain scrolling and Windows no longer takes it for Ctrl+Alt+wheel (Magnifier). A keyboard hook, there only while that trigger is chosen, gives the keys back for shortcuts. The right Alt (AltGr) no longer triggers it.
- 21:26 — Scrolling: smooth and reverse scrolling no longer start one more frame timer with every wheel notch (they piled up, used the processor and could end with scrolling passing through unchanged).
- 21:26 — Clipboard history: a text copy is no longer missed when another app holds the clipboard for a moment right after the copy.
- 21:26 — Color picker: the release of the click that picks or cancels no longer reaches the app underneath.
- 21:26 — Setup writes a fresh copy of the program beside the old one and swaps it in, so a failed update leaves the old copy whole and the installed copy does not carry the downloaded-file mark.
- 21:26 — Release 0.1.0 prepared: release notes, tools/release.ps1 (setup file, zip, SHA-256 sums), a Download section in the README, a Releasing section in the handoff.
