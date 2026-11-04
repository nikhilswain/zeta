# 05 — UI, menu bar shell and design system

The UI is 200 files / 77k lines of SwiftUI + AppKit. It is the largest single
cost of a Rust port. This document describes **what the UI must do**, not how to
translate SwiftUI view-for-view.

---

## App shell

- `LSUIElement=true`: accessory app, no Dock icon, no menu bar menu until
  `installMainMenu()` creates one (so ⌘Q/⌘W/⌘C/⌘V work in Settings).
- `NSApp.setActivationPolicy(.accessory)` at launch; temporarily `.regular`
  while a full window (Settings/onboarding) is open, then back.
- No document model, no state restoration (`applicationSupportsSecureRestorableState`).
- Single instance; re-opening from Finder/Spotlight triggers
  `applicationShouldHandleReopen` (recovery path for a lost status item).

---

## Menu bar status item

`StatusItemController` (1k L) + `MenuBarRenderer` (1.3k L) +
`StatusItemPlacementSupport`/`StatusItemAnchorSupport`.

### Main item

- `NSStatusItem` variable length, custom black-hole glyph, optional countdown
  title/tooltip.
- `autosaveName` gives macOS a stable identity so the user's arrangement survives
  relaunch/rebuild; `behavior = []` prevents dragging it off; `isVisible = true`
  undoes a persisted hidden state.
- The item can stand aside when:
  - the Dynamic Island replaces it,
  - metric items are shown (optional),
  - the user hides it.
- `mainItemHiddenByChoice` distinguishes our choice from macOS dropping it.
- Click handling: left → panel; right → context menu or keep-awake toggle;
  metric click → metric detail popover anchored to that item; clipboard preview →
  clipboard panel.
- Placement recovery:
  - on reopen, if the icon is not in the menu bar band (not just "intersecting a
    screen"), rebuild the item;
  - clear the remembered hidden visibility, keep the saved position;
  - last resort: new identity and let macOS place it fresh;
  - logs placement/screens/managers to `os_log` for support.
- Updating a metric icon is memoized by a state key so a 2 s refresh doesn't
  redraw an unchanged icon.

### Metric items

- One independent `NSStatusItem` per pinned metric or metric group
  (metric + temperature).
- Stable autosave names (`VorssaintMetric…`).
- Render styles: text, bar, segmented bar, sparkline, stacked label,
  temperature, battery time, fan RPM, clipboard preview.
- A metric with no reading is kept through a hiccup but not forever; it must not
  be the reason the main item steps aside (which would leave the bar with nothing
  to click).
- Clicking switches the popover to that metric's detail; anchor switching is
  serialized so the panel doesn't close/reopen incorrectly.

### Menu bar rendering

- Custom `NSImage`/text drawing: font, monospaced digits, color thresholds,
  templates for dark/light, menu bar height.
- Handles notch/crowded bars, multiple displays, menu bar manager apps.
- `MenuBarAllowanceSupport` reads Control Center's group container plist to know
  how many items macOS will allow (diagnostics only).

**Port note:** this is a small but high-fidelity component. Build an
`NSStatusItem` wrapper with a `render(state) -> NSImage/NSAttributedString` and
autosave identity; test placement on a notched Mac and with a crowded bar.

---

## Main popover

`AppDelegate` (2.8k L) owns an `NSPopover` hosting `MenuPanelView`.

- `behavior = .applicationDefined` (not `.transient`) so the panel stays open
  while the user works in Settings and sees changes live.
- `animates = true`; `hasFullSizeContent` only on macOS 26+ (older AppKit
  misplaces full-size content).
- Content sizing: `.preferredContentSize` from SwiftUI; cap to
  `visibleFrame.height - 28` so it never overflows the menu bar; taller content
  scrolls.
- Anchoring:
  - preferred anchor is the status item's window frame;
  - a captured click point helps when the frame is not ready/settling;
  - a "drift correction" mode keeps the popover aligned while the status item
    frame updates (menu bar layout changes, display changes);
  - a stable positioning view is used when needed.
- Dismissal:
  - a global + local event monitor closes on outside click, but not when the
    click is in our own Settings window or another own panel;
  - Esc closes; arrow/space/return are routed to the panel;
  - right-click/control-click opens the context menu instead;
  - a click on a fading-out panel reopens it rather than being lost.
- Activation handback:
  - when the panel opens from a click, the previously active app is remembered;
  - on close, activation returns to it (unless the user switched apps), so
    Vorssaint doesn't stay in front;
  - fullscreen/other-Space sources get special handling.
- Close is animated; a serial counter ensures a fade cut short by a reopen never
  closes the new panel.
- `panelWillShow`/`panelDidClose` notifications drive monitor sampling and focus.
- Metric detail is a separate popover mode anchored to a metric item; switching
  anchors reuses/creates windows carefully.

**Port note:** a Rust AppKit panel must reproduce the non-activation/activation
handback and the outside-click filtering. A plain `NSWindow` will steal focus and
break the workflow.

---

## Menu panel content

`MenuPanelView` (3.3k L) + 35 files.

### Sections (verified `PanelSectionID`)

In default order: keep awake, brightness, mixer, system, network, disk, power,
fan control, utilities, controls, toggles, wallpaper.

- Each section is gated by its feature(s) (`featureGate`) and a visibility key;
  uninstalled features remove their section from the panel, navigation and layout
  editors, but the visibility choice is preserved.
- Order is user-customizable (`panelSectionOrder`), collapsed sections are
  persisted (`panelCollapsedSections`), and there is a one-time layout migration.
- `utilities` and `controls` are grids of tiles for on-demand tools; `toggles`
  is the quick-toggle row; `wallpaper` is a gallery.
- Header: app name/version, update banner, settings/quit buttons.
- Height measurement: reports content height to AppKit; section switching
  animates height; a scroll view caps at the screen.
- Focus/navigation: keyboard focus can move between sections; clicking a metric
  opens its detail; Command Bar/settings can deep-link to a section.
- Live updates: `SystemMonitor` sampling starts only when the panel is visible
  and the relevant section is selected.

### Reusable UI pieces

`UI/SharedUI.swift`, `ColorSwatch`, `PlainTextEditor`, `SliderScrollArea`,
`ShortcutRecorderButton`, `NonModalAlert`, `OverlayPanel`, `Sparkline`,
`MenuBarMetricsPreview`, `WindowGestureControls`, `PermissionGuideOverlay`.

---

## Settings window

`SettingsView` (1.2k L) + `SettingsDirectory` + 66 files.

- `NavigationSplitView` with a grouped sidebar + search.
- `SettingsDirectory` is the single source of truth: sections → pages → icons →
  search keywords. The sidebar and Command Bar both use it, so a new page is
  findable everywhere.
- Search:
  - matches page titles, option labels, feature names and synonyms;
  - shows parent page + suggestion rows; keyboard navigation;
  - selecting a result opens the page and scrolls to the anchor, with a brief
    highlight.
- Pages: General, Menu Bar, Features hub, About/Updates, Energy, Monitor,
  Mouse/Keyboard, Switcher, Display, Sound, Clipboard/Files, Capture, Notch,
  Shortcuts, Advanced, plus per-feature pages.
- Feature hub:
  - groups all 79 features by domain; install/uninstall toggle; presets;
  - "never switched on" batch nudge with Undo;
  - restart banner if a session-loaded feature was uninstalled;
  - Permissions tab: each TCC permission, what it does, which features use it
    right now, an "unused" warning, System Settings deep links, "start over".
- Window behavior:
  - separate `NSWindow` hosting SwiftUI; becomes regular while open;
  - remembers size/position, constrains to screen, restores level after a
    What's New overlay;
  - `windowShouldClose`/`windowWillClose` release resources.
- Pages are cached; directory construction is memoized by language, icon source
  and feature revision.
- Settings changes write defaults; services observe `UserDefaults.didChange` and
  resync (debounced to one run-loop turn).

**Port decision:** Settings is 23k lines of forms. In Rust, hand-writing AppKit
forms is possible but slow. A pragmatic hybrid is a local webview (WKWebView)
for Settings only, with a typed Rust ↔ JS bridge; the menu bar, panels and
overlays stay native. If native-only is required, build a small form DSL
(rows, toggles, pickers, sliders, lists) and generate views from a settings
schema.

---

## Onboarding and update windows

- `OnboardingView` (0.6k L): first-run flow.
  1. Welcome.
  2. Choose features/preset (only what the user picks gets installed).
  3. Explain and request only the permissions those choices need.
  4. Done; mark onboarding complete.
  - Resumable (`onboardingStep`); a clean install starts from Essential before
    any service runs.
  - Also reachable later from Settings → About.
- What's New:
  - pre-install preview of the next version's full changelog (`ReleaseNotes`),
    opened before a download;
  - post-update digest with highlights, media (GIF/video), and a support intro;
  - version markers are stored so a failed startup shows the window next time;
  - `--preview-whats-new` / `--preview-stable-update` dev flags.
- Update highlight windows (notch tour, mouse buttons, quit protection, etc.)
  are one-time tours with "review" mode.
- All windows center on the screen with the status item, stay reachable, and
  restore the Settings window level afterwards.

---

## Dynamic Island UI

Cross-reference [04-08](04-services/04-08-productivity-island.md#dynamic-island-notch--extensions).
UI-specific points:

- 41 files / 15k lines; custom shapes (`NotchShape`), capsule/expanded layouts,
  paging, hover emphasis, equalizer, lyrics, mascot, calendar, timer ruler,
  clipboard, files, downloads, agents.
- Animation is Core Animation for the silhouette and SwiftUI for content;
  transitions (reveal/dismiss/depart/replace) keep leaving content visible while
  the shape closes.
- Reduced motion is respected; the panel never activates; hover/click-through is
  configured per sub-view.
- Mission Control and fullscreen hiding are part of the host, not the views.

**Do not port the island UI first.** It depends on every other subsystem and is
the least forgiving visually.

---

## Overlays and panels

- Screenshot selection: one borderless panel per screen, above everything,
  freeze-frame background; pixel magnifier; tool rail.
- Screenshot editor: large canvas + inspector; shared renderer with export.
- Recording indicator, editor, export progress.
- Cleaning mode overlay: black screen + unlock button + progress.
- Radial menu: transparent panel, wheel drawing, hit-testing.
- Command bar: non-activating panel, field + list, no chrome.
- Quit protection HUD, clipboard quick panel, shelf, quick launcher, pin windows.
- All of them:
  - join all Spaces / fullscreen as appropriate;
  - never activate unless they need keyboard input;
  - exclude themselves from captures;
  - restore the previous key window/activation on close;
  - handle display changes and screen lock.

---

## Design system

- `Theme`: near-black space gradient for the brand mark.
- `PanelSurface`: translucent base/card/control fills, raised fills/borders/
  shadows, light/dark variants, increased-contrast support.
- `PanelMetricColor`: accessible light/dark variants for green/cyan/mint/yellow/
  red/orange/pink.
- `LiquidGlassSupport`: macOS 26 glass with fallbacks; toggles independently for
  windows and the island.
- Typography: system font, monospaced digits for metrics, title2/callout/caption
  hierarchy.
- Motion: short, interruptible, respects Reduce Motion; panel height changes
  animate; no gratuitous animation.
- Localization: every string is typed and translated; layouts must tolerate
  longer German/Russian text; RTL is not in the locale list (no Arabic/Hebrew).
- Accessibility: contrast, reduce motion, focus rings, keyboard navigation,
  VoiceOver labels on custom controls.

---

## Rust UI options

| Option | Fit | Cost |
|---|---|---|
| **Native AppKit via `objc2-app-kit`** | Faithful shell, panels, status item, overlays | High verbosity; no SwiftUI; must build a small view/layout layer |
| **Hybrid: native shell + WKWebView Settings** | Best effort/quality trade-off | Two UI stacks; bridge; webview security/lifecycle |
| **egui / iced / gpui** | Fast custom UI, cross-platform | Non-native look, accessibility gaps, panel/menu bar integration still native |
| **Tauri** | Fast forms, web tech | Heavy; accessory/panel behavior still native; bundle size |

Recommendation: **native AppKit** for the status item, popover, overlays, island
and capture editors; consider a **WKWebView only for the Settings forms** if the
team is small. Do not attempt to recreate SwiftUI's layout engine.

### Suggested native layer

A tiny declarative wrapper over AppKit:

```rust
view! {
    VStack(spacing: 8.0) {
        Label("CPU").font(.callout),
        Sparkline(data: &snapshot.cpu_history),
    }
}
```

Implement it with `NSStackView`/`NSGridView` + Auto Layout, or manual frames for
panels where pixel control matters. Keep state in Rust structs and diff/rebuild
only when a revision changes; AppKit views are cheap to reuse but expensive to
recreate every tick.

**Cost estimate:** a faithful Settings alone is 3–6 engineer-months in Rust; the
island is comparable; the rest of the panels/editors another 3–6. Plan the port
around feature slices, not a big-bang UI rewrite.
