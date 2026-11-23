---
name: Zeta
description: A Windows 11 settings app and tray flyout for a suite of small utilities, built with Slint's Fluent style over Mica and Acrylic.
colors:
  # Layers drawn over the Mica backdrop (light / dark), from crates/ui/ui/controls.slint `Tone`.
  card: "#ffffffb3 / #ffffff0d"
  card-hover: "#f9f9f9cc / #ffffff15"
  card-border: "#0000000f / #0000004d"
  subtle-hover: "#0000000a / #ffffff0f"
  subtle-selected: "#0000000f / #ffffff14"
  secondary-text: "#0000009e / #ffffffc8"
  divider: "#0000000f / #ffffff15"
  caution: "#9d5d00 / #fce100"
  accent: "Windows accent colour, through Slint's Palette.accent-background"
typography:
  family: "Segoe UI Variable Text"
  icons: "Segoe Fluent Icons"
  page-title: { fontSize: "28px", fontWeight: 600 }
  section: { fontSize: "14px", fontWeight: 600 }
  body: { fontSize: "14px", fontWeight: 400 }
  caption: { fontSize: "12px", fontWeight: 400 }
rounded:
  control: "4px"
  card: "4px"
  flyout-tile: "6px"
spacing:
  card-gap: "4px"
  section-gap: "16px"
  card-padding: "16px"
  nested-inset: "16px"
motion:
  fast: "120ms"
  normal: "200ms"
  off-when: "Windows 'Animation effects' is off"
---

# Design System: Zeta

## Overview

Zeta should feel built into Windows 11, the way the macOS original felt built into macOS.
The reference is Windows Settings and PowerToys, not a website. There are three surfaces:

- **Settings window** (`crates/ui/ui/app.slint`): Mica backdrop, a grouped sidebar in the
  Windows Settings style, a breadcrumb title, and pages made of setting cards.
- **Tray flyout** (`crates/ui/ui/flyout.slint`): Acrylic, 360 px wide, opened by a left
  click on the tray icon. It holds quick toggles, brightness sliders, recent clipboard
  entries and an Open settings button.

- **Island** (`crates/ui/ui/island.slint`): a black liquid shape at the top centre of the
  active monitor, drawn from a signed-distance field (`crates/ui/src/island/goo.rs`) and
  moved by springs. It grows on hover, opens into the shelf after a short dwell, and grows a
  drop below the pill while files are dragged over it. The same window pops up at the
  pointer when the mouse is shaken during a drag. It stays black in light and dark themes,
  never takes focus, and lets clicks through everywhere outside the shape.

Widgets come from Slint's `fluent` style (Switch, ComboBox, SpinBox, LineEdit, Button).
Our own building blocks live in `controls.slint`. Nothing is drawn with GDI.

## Materials and colour

- The settings window asks DWM for **Mica**; the flyout asks for **Acrylic**
  (`zeta_win::fluent::backdrop_for`). Older builds, "Transparency effects" off and high
  contrast all fall back to an opaque `Palette.background`.
- Cards are translucent layers over the backdrop (`Tone.card`), never solid greys.
- The accent is the user's Windows accent colour, never a hard-coded brand colour.
- The light or dark theme follows the General page choice (System, Light or Dark). It is
  set **before the first frame**: pages built under the wrong scheme keep some of its colours.
- Warnings use `Tone.caution` inside an `InfoBar` or a card with `warning: true`.

## Typography

Segoe UI Variable Text throughout, with Segoe Fluent Icons for glyphs. One page title,
section headings at 14 px semibold, card titles at 14 px, descriptions and captions at
12 px in `Tone.secondary-text`. Card descriptions stay on one line, because a wrapped line
does not grow the card.

## Layout

- The window is 1000 px wide by default and at least 720 px. Below 860 px the sidebar
  collapses to icons.
- Sidebar order: Home, then the feature groups in upstream order (Windows · Mouse &
  keyboard · Clipboard & files · Sound · Energy & display · Everyday tools · Island ·
  Monitor). Only groups with an installed feature appear. Features and General come last,
  below a divider.
- A page is a vertical stack: an optional InfoBar, a master card, then sections. Each section
  is a 14 px heading followed by cards or a `CardGroup`.
- Size and position are remembered. A saved position on an unplugged screen is ignored.

## Components (`controls.slint`)

- **SettingCard**: icon, title, one-line description and a trailing control. `nested`
  and `inset` make a child row in a CardGroup. `warning` turns the description into a
  caution message. Clickable cards expose `accessible-action-default`.
- **CardGroup**: a stack of cards joined into one block with dividers, as in Windows
  Settings expanders.
- **OnOffSwitch**: a Fluent switch with an "On"/"Off" label on its left. It is bound two-way
  to an `in-out` global, so the page and the app never disagree.
- **InfoBar**: an informational or warning strip at the top of a page or inside a section.
- **KeyCap**: a shortcut chip (Ctrl, Alt, ←) on Home and Window layout.
- **NavItem / Chevron / Icon**: sidebar entries, drill-in arrows, and Fluent glyphs.
- **Flyout TileButton**: a 104×96 toggle tile, icon top left and label bottom left. On is
  a filled tile in the opposite of the theme (`Tone.filled`), as the owner chose from the
  website's demo. Its state shows whether the feature is really running, not just the
  stored setting. The flyout ends in a full-width Open settings button; it has no gear.

## States and honesty

- A switch shows On only when the service is actually running. A failed start shows the
  reason in the card description with the caution colour.
- Removed features do no background work and are hidden from the sidebar, flyout and Home.
  Their settings are kept for when they come back.
- No status the app hasn't checked: no "You're up to date" without an update check.
  A shortcut another app already holds is called out on the Window layout page.

## Motion

Page transitions and hover fades use `Motion.fast` (120 ms) and `Motion.normal` (200 ms).
Both drop to 0 when Windows "Animation effects" is off.

## Accessibility

Every control has an accessible label. Icon-only buttons are named for their action
("Remove game.exe", "Copy …"). The whole UI can be driven through UI Automation, which is
also how pages are checked during development. Keyboard: Tab order follows reading order,
and Esc closes the flyout.

## Do's and Don'ts

### Do

- Reuse `SettingCard`, `CardGroup` and the `fluent` widgets before drawing anything custom.
- Keep page copy short and plain. Say what a setting does, not how it is implemented.
- Put feature-specific view logic in `crates/ui/src/pages/<page>.rs`, where it is unit-tested.

### Don't

- Don't build card grids, hero banners or dashboard tiles in the settings window.
- Don't hard-code colours outside `Tone`, or use a brand colour in place of the accent.
- Don't copy the macOS original's name, icon or visual assets.
