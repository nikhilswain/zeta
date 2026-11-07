# Product

<!-- impeccable:product-schema 1 -->

## Platform

adaptive

## Stack

Rust desktop application using direct Win32 APIs. The current Windows target stays dependency-light and does not adopt a web runtime or cross-platform UI framework for this redesign.

## Users

Windows power users who want a small collection of everyday utilities behind one tray application instead of installing and managing many unrelated tools. They expect the app to stay out of the way, open quickly, and make system-level behavior understandable.

## Product Purpose

Provide a modular, local-first Windows utility suite inspired by the workflows of the original Vorssaint macOS tool. Users install only the features they want, configure each feature in one coherent place, and can remove a feature without losing its saved settings.

Success means that each installed feature works reliably, the app makes its current state obvious, and common actions require little explanation.

## Positioning

One lightweight tray host owns multiple independently installable utilities, one settings model, and one consistent interaction surface. Removing a module stops its runtime and hides its actions; reinstalling restores its previous choices.

## Operating Context

- The application normally runs from the Windows notification area.
- Its primary interface is a compact floating utility window that can be moved anywhere on screen and remembers its placement.
- Users move between focused pages for Clipboard, Clean URL, Window Layout, Scrolling, and other installed modules.
- Clipboard entries are saved content. Clean URL is a separate utility with automatic cleaning, manual cleaning, and per-site parameter rules; there is no generic saved “Links” library.
- The current UI is an operational desktop tool, not a marketing surface.

## Capabilities and Constraints

- Current implemented modules: Keep Awake, Window Layout, Clipboard History, Clean URL, Scroll Inverter, Horizontal Scroll, Smooth Scroll, and Linear Scroll.
- Feature availability owns service startup and shutdown.
- The Windows build uses supported system APIs where available and must fail safely around hooks, clipboard ownership, hotkeys, and system settings.
- The visual and information architecture may reference the original macOS tool, but this port must not copy its protected name, logo, icon, bundle identity, or visual assets.
- Product identity, installer format, update mechanism, and final icon remain open decisions.

## Brand Commitments

The working name is Zed and is not a final release identity. The product should feel compact, capable, calm, and local-first. Its primary surface is a desktop utility popover—never a website, dashboard, or marketing card grid. The original Vorssaint application is a functional and interaction reference, not an asset library or a one-for-one visual target.

## Evidence on Hand

- The read-only original implementation is available under `upstream/`.
- The original Clean URL settings separate automatic cleaning, grouped per-site rules, and a manual cleaner.
- The original Clipboard interface treats copied links as ordinary clipboard entries alongside text, images, and files.
- The current Rust implementation and its tests are the source of truth for what can be shown as working.
- No licensed replacement logo, final product name, user research, or release screenshots exist yet; future work must not fabricate them.

## Product Principles

1. Install only what is useful; stopped features do no background work.
2. Explain state and consequences before exposing advanced controls.
3. Keep primary actions close and move configuration depth into focused feature pages.
4. Preserve user settings across feature removal and recovery.
5. Stay local-first, reversible, and honest about platform limitations.

## Accessibility & Inclusion

The Windows UI must support keyboard navigation, sensible focus order, DPI scaling, readable contrast, system text rendering, and clear non-color status cues. System high-contrast and reduced-motion preferences take priority over decorative styling.
