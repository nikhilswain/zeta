# 11 — Risks, licensing and distribution

## Licence: GPL-3.0-or-later

The upstream is licensed **GPL-3.0-or-later** (`LICENSE`, SPDX headers in every
file). A Rust port that copies or translates its code, data structures, tests or
strings is a **derivative work** and must:

- remain GPL-3.0-or-later (or a compatible later version);
- include the full licence text;
- keep copyright notices and SPDX identifiers;
- provide the complete corresponding source to anyone who receives a binary;
- state changes and the date;
- not add restrictions beyond the GPL (no proprietary EULA, no DRM, no
  anti-tivoization terms);
- include the "no warranty" notice.

If the port is a clean-room reimplementation from behavioural specs only, the
analysis documents themselves are still derived from GPL source; the safe and
honest choice is to license the whole project GPL-3.0-or-later.

Recommended header:

```rust
// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 <your name/org>
// Portions derived from Vorssaint (C) 2026 Vorssaint, GPL-3.0-or-later.
```

Do not copy the upstream's `CHANGELOG.md`, README prose or artwork into the port
without checking the licence (prose is copyrighted; the trademark policy covers
branding).

---

## Trademarks and branding

`TRADEMARKS.md` (upstream) is explicit:

> The GPL covers the source code only. It does not grant permission to use the
> Vorssaint name, logo, icon, bundle identity, trade dress, official branding, or
> any signing identity controlled by the project maintainer.

An unofficial fork must use a **different**:

- product name and icon;
- bundle identifier;
- signing identity;
- update feed;
- website/domain;
- app look/trade dress (don't clone the logo/UI pixel-for-pixel in a way that
  implies endorsement).

Pick a codename and bundle id **before** the first build. This dossier uses
`macbar` as a placeholder; replace it.

---

## Distribution and the App Store

The feature set depends on things the Mac App Store does not allow or makes
impractical:

- **No sandbox** — full filesystem access, process enumeration/kill, Apple
  Events, LaunchDaemon installation, arbitrary subprocesses, global event taps.
- **Private APIs** — SkyLight (`CGS*`/`SLS*`), MediaRemote, MultitouchSupport,
  DisplayServices, SMC ABI, IOHIDEventSystemClient. App Review rejects private
  API use.
- **Accessibility/Screen Recording/Audio Capture** — allowed, but the app must
  justify each; the helper/root daemon is a hard sell.
- **Self-update** — App Store apps must use the store; a custom updater is not
  allowed.

Realistic distribution: **direct download**, Developer ID signed, notarized, with
a DMG/Homebrew cask. This matches upstream.

Consequences:
- you own update security (signature verification, HTTPS, rollback);
- you own notarization/stapling;
- Gatekeeper first-run experience;
- no App Store discovery;
- users must grant Accessibility/Screen Recording manually.

---

## Private API and Apple agreement risk

Using private frameworks can breach the macOS/iOS developer agreement and may
break on any OS update. The upstream accepts this risk because it is
direct-distributed and open source. For a port:

- isolate every private call behind a capability trait;
- never make a public feature depend on a private symbol;
- log probes and degrade gracefully;
- be ready to remove/replace a private feature;
- document it for users (the upstream does in permissions/privacy docs);
- do not use private APIs to bypass TCC, code signing, DRM or another app's
  protections.

---

## Hardware and system-mutation risk

The most dangerous features mutate state that can outlive the app:

| Feature | Risk | Required mitigation |
|---|---|---|
| Fan control | Overheating, fan wear, stuck manual mode | root helper, lock file, marker, heartbeat/watchdog, thermal cutoff, restore-on-crash, hardware probe, never 0 RPM |
| Keep awake / closed lid | Battery drain, overheating in a bag | battery watchdog, thermal state, restore `pmset disablesleep` on quit/crash, sudoers scoped to one command |
| Brightness | Black screen, gamma left modified | journal, restore on quit/launch, gamma baseline, one write at a time |
| Bluetooth sleep | Headphones stolen/disconnected, Bluetooth left off | persistent pre-sleep state, restore only what you changed |
| Mouse acceleration | Pointer feels broken | journal + guard CLI, restore on quit/crash |
| Spaces order | Dock restart loop, lost layout | journal, restore, only when user opts in |
| Super key mapping | Key dead after crash | `hidutil` readback, guard CLI, remove on quit |
| Display disable | Screen dark with no UI | restore before termination/launch |
| Input taps | Machine-wide input stall if callback blocks | dedicated thread, no main-thread waits, session handoff, no live tap after permission revoke |
| Secure input | Password leakage/blocked typing | suspend all keyboard transforms while secure input is on |

A Rust port must treat every one of these as a **safety-critical subsystem** with
a recovery test (`kill -9` during the operation, reboot, unplug).

---

## Security and privacy

- **Input taps** see every keystroke/click. The app must not log content, must
  respect secure input, and must stop when the feature is off. A bug can freeze
  input machine-wide.
- **Screen capture** can see sensitive data. Exclude own windows, never upload
  unless the user shares, keep recent captures local and bounded.
- **Clipboard** contains passwords. Exclude concealed/transient types, make
  sensitive-text detection opt-in, never sync.
- **Full Disk Access** is broad. Use it only for the uninstaller/cleaner; never
  read unrelated user data.
- **Apple Events / Automation** can control other apps. Ask only when needed,
  never replay an action after a permission grant without the user pressing again.
- **Agent logs** contain prompts/code. Parse only counters/metadata, never store
  content. The upstream's privacy doc is a contract; keep it.
- **Feedback/network** must be explicit, with the exact payload shown, ephemeral
  sessions, no cookies, no analytics.
- **Supply chain**: pin crate versions, audit `build.rs`, use `cargo-deny`/
  `cargo-audit`, and sign/notarize the binary. A menu bar app with Accessibility
  is a high-value target.

---

## Engineering risks

| Risk | Impact | Mitigation |
|---|---|---|
| SwiftUI → AppKit cost | Years of UI work | Slice by screen; webview for Settings; reuse native controls |
| macOS version churn | Private APIs/geometry break yearly | capability probes, CI on multiple macOS versions, version gates |
| Hardware matrix | Sensors/fans/DDC differ by Mac | fixture tables, `--sensors` dumps, hide unsupported rows |
| Audio real-time bugs | Glitches, silence, feedback | isolated crate, preallocated buffers, hardware tests |
| TCC/signing | Permissions silently break | stable identity, document reset, test upgrades |
| Maintenance | 79 features is a lot | feature ownership, CI, tests, prioritize |
| Localization | 13 locales, 59k lines | Fluent, community translations, don't block releases |
| GPL compliance | Legal exposure | source distribution, notices, no extra restrictions |
| Trademark | Takedown/confusion | new name/icon/bundle/feed |
| Burnout | Scope | MVP slices, ship early, say no to parity at first |

---

## Effort reality

The upstream is ~313k lines of app code + 111k lines of tests, built over many
releases with a large issue/PR community. A faithful Rust port is **18–30
engineer-months** for parity; an MVP is **4–6 months**. Do not promise parity on
a small team.

Recommended scope for a first public release:

- menu bar shell + feature hub + settings;
- keep awake, scroll direction, clipboard, snippets, scratchpad, URL cleaner;
- window layout + maximize + auto quit;
- monitor + menu bar metrics;
- screenshot + OCR + color picker.

That is already a compelling utility and exercises the hard platform layers
without the island/recorder/mixer.

---

## Compliance checklist before shipping

- [ ] New name, icon, bundle id, signing identity, update feed.
- [ ] GPL-3.0-or-later `LICENSE`, SPDX headers, copyright notices, source offer.
- [ ] Privacy policy matching actual network calls.
- [ ] Permission strings (`Info.plist`) for every TCC service, localized.
- [ ] Hardened runtime + notarization + stapling.
- [ ] Stable signing identity; documented TCC reset.
- [ ] No analytics/telemetry; explicit network only.
- [ ] Secure input honored by every keyboard feature.
- [ ] Fans/sleep/brightness/Bluetooth journals + crash recovery tested.
- [ ] Helper code-signing requirement enforced.
- [ ] Update signature verification + atomic swap.
- [ ] Third-party licence audit (`cargo-deny`).
- [ ] Security contact / disclosure policy.
