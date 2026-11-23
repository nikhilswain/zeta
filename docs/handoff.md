# Handoff

Where Zeta stands on 2026-11-23, what is left, and how to carry on in a new
session. Update this file when the picture changes.

## Read first

1. `PRODUCT.md`: what Zeta is and who it is for.
2. `SAFETY.md`: the owner's rules. Anything that touches other processes,
   shared machine state or paths outside Zeta's own folders is proposed in
   writing and approved before it is built, then logged there.
3. `DESIGN.md`: how the UI should look and behave.
4. `docs/todo.md`: the list of what is left, in order.
5. `docs/website-updates.md`: every user-facing change is logged here for the
   website. Add to it with each feature.
6. `changelog/`: one file per day, written with `tools/changelog.py`.

`upstream/` holds the source of Vorssaint, the macOS app Zeta ports. Read
how it does a thing before building the Windows version.

## Where things are

- `apps/zeta`: the program. `main.rs` (arguments, tray), `ui_host.rs`
  (settings window), `island_host.rs` (the island), `setup.rs` (install,
  update, uninstall), `recorder.rs`.
- `crates/ui`: Slint UI. `ui/*.slint` and `ui/pages/*.slint` are the
  screens; `src/` is the Rust side of each.
- `crates/win`: everything that calls Windows (tray, install, monitors,
  hooks).
- `crates/settings`: the settings file and its defaults.
- `xtask`: `cargo xtask all` and `cargo xtask dist`; `audit-rules.txt` is
  the safety audit.

## Build and check

PowerShell, from the repo root:

```powershell
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:USERPROFILE\tools\winlibs-mingw64\binutils-only;$env:PATH"
cargo run -p zeta -- --ui      # run a build (quit the installed Zeta first)
cargo fmt --all
cargo xtask all                # fmt check, clippy, tests, selftest, audit
cargo xtask dist               # release build, makes dist\Zeta-Setup.exe
```

- `cargo xtask all` must pass before every commit. It can take over ten
  minutes.
- `cargo xtask dist` takes about ten minutes. Running `dist\Zeta-Setup.exe`
  updates the installed copy and keeps settings.
- Only one Zeta runs at a time. The installed copy
  (`%LOCALAPPDATA%\Programs\Zeta\zeta.exe`) starts with Windows, so quit it
  from the tray before running a build or a smoke test.
- UI checks without clicking by hand: set `ZETA_DATA_DIR` to a scratch
  folder and run `zeta.exe --island-smoke` or `--ui-smoke`; pictures land in
  `<data>\ui-smoke`. Check clicks and drags with synthetic input, not
  pictures alone.
- Source lines that name system paths or registry keys need
  `// safety-allow: <reason>` on the same line, or the audit fails.

## Working rules

- One task at a time, commit each. `git add` by explicit path. Never stage
  `bugs_recordings/` or AI tool files.
- Each user-facing change: a changelog line
  (`python tools/changelog.py add "…" --section Added|Changed`), a note in
  `docs/website-updates.md`, and a tick in `docs/todo.md`.
- The website lives in `E:\Projects\zeta-hq\site` and is worked on in a
  separate session. Read it, never edit it from here.
- Test pure logic only; verify UI by running it.

## In progress: app icon

The exe, shortcut and tray still show Windows' generic icon.

Six candidates are drawn, all based on the website's mark (the island with
a drop, `E:\Projects\zeta-hq\site\public\brand\mark.svg`):

| | |
|---|---|
| A · Paper | the website mark unchanged; weak on a light taskbar |
| B · Night | the mark inverted on a dark tile |
| C · Signal | the mark on the site's orange `#ff4a1c`; recommended |
| D · Z monogram | a Z from two island pills; clearest at 16 px |
| E · No tile | island and drop alone |
| F · Gradient | the mark in the island's border gradient |

Plus a one-colour tray version (white on dark, black on light).

**The owner has not seen them yet and has not chosen.** The files are in
`dist\icon-options\` (git-ignored, so only on this PC):

- `zeta-icon-options.html`: the page, with the SVG of every option.
- `zeta-icons.png`: the same as one picture.
- `serve-icons.js`: `node dist\icon-options\serve-icons.js` serves both at
  `http://192.168.1.36:7434/` and `/icons.png` for 12 hours, for viewing on
  a phone on the same network. Check the PC's address is still that one.

If that folder is gone, redraw from the mark and the table above.

Next steps:

1. Get the owner to look and pick (a letter, or a mix).
2. Save the chosen SVG in the repo and make an `.ico` holding 16, 20, 24,
   32, 40, 48, 64 and 256 px.
3. Embed it in the exe. The build has no resource compiler
   (`binutils-only` has only `as` and `dlltool`); adding `windres` or
   another tool is a download, so ask first.
4. Use it for the tray (now `IDI_APPLICATION` in `crates/win/src/tray.rs`),
   the windows and the Start menu shortcut.
5. `cargo xtask dist`, run the setup file, and check exe, shortcut, tray,
   taskbar and Installed apps.

## Left before release

From `docs/todo.md`, in order:

- App icon (above).
- Code signing, so SmartScreen does not warn.
- Release build pass on a clean account or VM: first run and fresh-install
  defaults, every feature switched on once.
- Update check ("a new version is available"). It goes online, so it needs
  a SAFETY row and approval first.
- Website catches up with `docs/website-updates.md`.
- Tray flyout restyled like the website's.
- A git remote: the repo has none yet.

## Needs the owner

- Review two items built on a general go-ahead and flagged in `SAFETY.md`:
  Connected devices, and the tray flyout reading monitors when it opens.
- Live tests only the owner can do: the installer's question boxes,
  uninstall with "delete my data", a real sign-out and sign-in for Start
  with Windows, the island's switch buttons (pin, keep awake, mute mic,
  record) in daily use.

## Known gaps

- Island: width is adjustable, height is not. The button chooser does not
  dim actions that are unavailable. Sections other than System were not
  re-checked at wider widths.
- Island items still open in `docs/todo.md`: buttons on every side in a
  corner, gestures on the closed island, equalizer bars, headset battery.
- Setup is not code-signed.
- "Later" features are listed in `docs/todo.md`.
