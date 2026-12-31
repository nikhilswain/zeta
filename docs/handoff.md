# Handoff

Where Zeta stands on 2027-01-01, what is left, and how to carry on in a new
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
  --install --dir FOLDER puts it in FOLDER\Zeta with its data in
  FOLDER\Zeta\Data (Store::resolve uses a Data folder beside the
  exe when there is one); the folder is read back from Installed apps.
- Only one Zeta runs at a time. Find the installed copy through Installed
  apps. It can start with Windows, so quit it
  (tray menu, or `zeta.exe --quit` from any build) before running a build
  or a smoke test, and start it again afterwards.
- UI checks without clicking by hand: set `ZETA_DATA_DIR` to a scratch
  folder and run `zeta.exe --island-smoke` or `--ui-smoke`; pictures land in
  `<data>\ui-smoke`. Check clicks and drags with synthetic input, not
  pictures alone.
- Source lines that name system paths or registry keys need
  `// safety-allow: <reason>` on the same line, or the audit fails.

## Private testing

- The installed copy is the owner's everyday and testing build. Update it in
  place with `.\tools\Switch-Zeta.ps1 UpdateLocal`. Keep its original data
  and start it again after checks. Use Status to compare binaries when a
  private build has the same version number as a public package.
- Only run Preview or Package for an explicit fresh-profile test. No
  permanent second installation or private launchers are needed.
  See the README for the on-demand test workflow.

## Working rules

- One task at a time, commit each. `git add` by explicit path. Never stage
  `bugs_recordings/` or AI tool files.
- Each user-facing change: a changelog line
  (`python tools/changelog.py add "…" --section Added|Changed`), a note in
  `docs/website-updates.md`, and a tick in `docs/todo.md`.
- The website lives in `E:\Projects\zeta-hq\site` and is worked on in a
  separate session. Read it, never edit it from here.
- Test pure logic only; verify UI by running it.

## App icon

The owner chose the website's mark on the site's orange `#ff4a1c`, with the
drop redrawn as a liquid teardrop (2026-11-23).

- `python tools/icon.py` (needs Pillow) draws `apps/zeta/assets/zeta.ico`,
  `tray-light.ico`, `tray-dark.ico` and `zeta.svg`; `--preview` also writes
  `target\icon-preview.png`. The files are committed, so a build does not
  run it.
- `apps/zeta/build.rs` puts the three icons and the version details into
  the exe with `windres`. `tools\binutils-only.ps1` copies `windres.exe`
  next to `dlltool`; run it again on a PC set up before this.
- `crates/win/src/app_icon.rs` loads them: the tray takes the white or
  black shape to suit the taskbar, the settings window and the screenshot
  editor take the app icon. The shortcut and Installed apps read the exe.
- `zeta --selftest` fails if the icons are not in the exe.

## Released

0.1.0 went out on 2026-12-11: the repo `nikhilswain/zeta` is public, and
the setup file, a zip of it and `SHA256SUMS.txt` are on its Releases page
as `v0.1.0`. The website offers the newest release on `/download` and
serves `version.json` for the update check (`apps/zeta/src/self_update.rs`;
`zeta --update-check` tries it).

0.1.1 followed the same day as `v0.1.1`: the tray panel (darker, an Island
switch, no Windows-drawn close button), the Back button shared by Scroll
without a wheel and Side buttons, the 200 MB cap on clipboard pictures, and
setup's downgrade question and its report of steps that failed.

0.1.2 shipped on 2026-12-23 as `v0.1.2`. The command bar opens drive paths,
the scrolling summary lists active tools and the shared capture picker offers
optional system audio and microphone input. The recording timer can pause
and resume. The installer updated 0.1.1 in place and kept the settings file
unchanged.

0.1.3 shipped on 2027-01-01 as `v0.1.3` with 43 tools. Monitor focus, Battery tracker and Window picker
have their own installation choices. Settings schema 4 inherits each choice
from the related features on upgrade. Windows > Monitor focus uses Ctrl+Space
with Left, Right or Up for direct shortcuts and keeps custom bindings.
A standalone Ctrl+Space tap reaches the original window on release.
The public downloads matched the local packages and the update check passed.

Still open from `docs/todo.md`:

- Code signing, so SmartScreen does not warn. Released unsigned by the
  owner's choice (2026-11-23).
- A pass on a clean account or VM: first run and fresh-install defaults,
  every feature switched on once.
- Verify the audio mix with real devices and check Acrylic and capture
  transitions on each display. The control tests use synthetic inputs.
- The mouse and keyboard fixes of 2026-12-08 and 2026-12-11 were checked by
  tests, not by hand on real input. The owner had 0.1.1 installed before
  saying to publish it.

The repo's remote is `origin`. Push after each commit; the repo is public,
so a push is published at once.

## Releasing

Downloads live on GitHub Releases of `nikhilswain/zeta`. The site links to
the exact version's installer and zip and serves `version.json`, which the
app's update check reads.

1. Set `version` in `Cargo.toml` and add a `## x.y.z` part at the top of
   `release-notes.md`, one line per bullet (Home shows them).
2. `cargo xtask all`, commit, push.
3. `powershell -File tools\release.ps1` builds `dist\Zeta-Setup.exe`, a zip
   of it, `SHA256SUMS.txt` and `release-body.md`, and prints the publish
   command. It publishes nothing.
4. Install that setup file on this PC and try it before publishing.
5. Run the printed `gh release create vX.Y.Z ...`.
6. In the site repo, update the version, date, SHA-256 sums and sizes in
   `src/site.config.ts`. Add a post in `src/content/releases` and update the
   demo and feature pages. Run `npm run build`, which generates
   `/version.json` and checks SEO. After deployment, check the download links
   and run `zeta --update-check`.

The setup file must keep a name that starts with `Zeta-Setup`: that name is
how a double-clicked copy knows to install instead of just running.

## Needs the owner

- Review two items built on a general go-ahead and flagged in `SAFETY.md`:
  Connected devices, and the tray flyout reading monitors when it opens.
- Live tests only the owner can do: the installer's question boxes,
  uninstall with "delete my data", a real sign-out and sign-in for Start
  with Windows, the island's switch buttons (pin, keep awake, mute mic,
  record) in daily use.

## Screen time

Zeta's own feature (not in `upstream/`), added 2026-11-24. Features Zeta
adds go in `OWN` in `tools/windows_scope.py`; then run that script and
`tools/gen_core_features.py`.

- `crates/usage`: the log and the rules for what counts (tested).
- `crates/win/src/front.rs`: which program is in front, and whether it is
  playing sound.
- `apps/zeta/src/screen_time.rs`: the thread that samples every two
  seconds and saves `usage.json`; `zeta --screen-time` prints what it sees.
- Island section: `crates/ui/src/island/usage.rs` and the Screen time part
  of `island.slint`. Page: `pages/screen-time.slint`.
- Week totals combine the last seven local dates. Selecting a bar drills into
  a day. Select it again to return to the full week. The panel lives in
  `crates/ui/ui/island/usage.slint`.
- Optional reminders use the same daily totals. Crossing the chosen threshold
  queues a ten-second notice on the resting Island. No app is blocked.
  Per-site time is still on the backlog. Store apps can have a plain icon.

## Known gaps

- Island: width is adjustable, height is not. The button chooser does not
  dim actions that are unavailable. Sections other than System were not
  re-checked at wider widths.
- Monitor focus worked across two displays with test windows. Verify Smart focus
  in live apps before claiming support for any specific editor or site.
- Setup is not code-signed.
- "Later" features are listed in `docs/todo.md`.
