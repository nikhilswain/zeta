---
name: Zed Desktop Utilities
description: A compact native Windows utility popover with graphite surfaces and blue state cues.
colors:
  surface: "#17181a"
  panel: "#1f2123"
  card: "#292b2e"
  card-active: "#2b3442"
  blue: "#3d8aff"
  text: "#ecedf2"
  muted: "#aaaeb5"
typography:
  title:
    fontFamily: "Segoe UI"
    fontSize: "10pt"
    fontWeight: 600
  body:
    fontFamily: "Segoe UI"
    fontSize: "9pt"
    fontWeight: 400
rounded:
  control: "4px"
spacing:
  focus-inset: "2px"
  row-inset: "4px"
  gap: "8px"
  content-gap: "10px"
  card-text: "14px"
  outer: "16px"
components:
  action-primary:
    backgroundColor: "{colors.blue}"
    textColor: "{colors.surface}"
    typography: "{typography.body}"
    rounded: "{rounded.control}"
    height: "34px"
  action-secondary:
    backgroundColor: "{colors.panel}"
    textColor: "{colors.text}"
    typography: "{typography.body}"
    rounded: "{rounded.control}"
    height: "34px"
  action-disabled:
    backgroundColor: "{colors.panel}"
    textColor: "{colors.muted}"
    height: "34px"
  navigation:
    backgroundColor: "{colors.panel}"
    textColor: "{colors.text}"
    typography: "{typography.body}"
    rounded: "{rounded.control}"
    height: "48px"
  navigation-active:
    backgroundColor: "{colors.blue}"
    textColor: "{colors.surface}"
    height: "48px"
  utility-card:
    backgroundColor: "{colors.card}"
    textColor: "{colors.text}"
    rounded: "{rounded.control}"
    height: "56px"
  utility-card-selected:
    backgroundColor: "{colors.card-active}"
    textColor: "{colors.text}"
  input:
    backgroundColor: "{colors.panel}"
    textColor: "{colors.text}"
    typography: "{typography.body}"
    height: "34px"
---

# Design System: Zed Desktop Utilities

## Overview

**Creative North Star: "The Compact Desktop Utility Popover"**

A movable Windows utility panel keeps everyday controls close to their current state. Graphite surfaces, dense two-line cards, and a restrained blue tool strip carry the original-inspired direction. The user-pinned reference is a desktop popover; a website or dashboard shell would change the product's character.

This system is extracted from `crates/win/src/panel.rs` and the panel model in `apps/zed/src/main.rs`. Native window framing, system text rendering, list scrolling, and keyboard interaction are part of the material. The four review captures establish the visible surface; source controls exact values and newer fit-to-content behavior. Zed remains a working identity.

**Key Characteristics:**

- Compact single-window utility workflow.
- Tonal graphite layers with blue state and action cues.
- Native Segoe UI hierarchy and geometric GDI icons.
- Two-line rows with explicit state and consequence.
- Bottom actions and feedback remain close to the active utility.

## Colors

Cool graphite neutrals support one clear blue accent. Frontmatter hex values are user-facing RGB conversions of GDI `COLORREF` constants, whose stored byte order is BGR.

### Primary

- **Utility Blue** (`blue`): active navigation, enabled first action, enabled switch tracks, inactive navigation icons, and keyboard focus outlines.

### Neutral

- **Graphite Ground** (`surface`): client background and list gutters.
- **Inset Graphite** (`panel`): resting navigation, secondary actions, disabled actions, off switch tracks, and edit background assignment.
- **Raised Graphite** (`card`): utility row faces.
- **Selected Slate** (`card-active`): selected rows and pressed secondary controls.
- **Cool White** (`text`): primary row text, secondary control labels, and switch knobs.
- **Quiet Silver** (`muted`): row explanations, static labels, status, and disabled control labels.

**The State Before Decoration Rule.** Blue communicates the active utility, an available primary action, an on state, or focus. Carry state in words as well as color.

Blue controls use Graphite Ground for their labels, icons, and focus outline so compact text retains strong contrast.

## Typography

**Body Font:** Segoe UI, selected directly through `CreateFontW` with ClearType rendering. There is no separate display or mono face.

**Character:** A restrained native hierarchy gives the first line enough weight to scan while keeping explanations compact. System typography belongs to this Windows control surface; it is not a display treatment.

### Hierarchy

- **Title:** semibold utility-row names and values. The title token converts to a 13-pixel GDI character height at 96 DPI.
- **Body:** regular explanations, navigation, actions, edit text, static labels, and status. The body token converts to a 12-pixel GDI character height at 96 DPI.

Text is vertically centered, single-line, and end-ellipsized in owner-drawn labels. Row title and detail occupy separate rectangles; there is no invented CSS line-height or tracking scale.

**The Two-Line Contract Rule.** Each utility row presents its name and state first, then one supporting explanation. Keep durable meaning in visible text when space forces truncation.

## Layout

Measurements are logical pixels at 96 DPI, scaled with `value * dpi / 96`. The window is initially created at 500 × 720, including its native frame. Its current width is retained when content changes; the client layout recalculates on resize and DPI changes.

The client has outer padding, a 42-pixel header allocation, a 48-pixel navigation strip, then a content gap before the list. Four equally divided navigation buttons expose Clipboard, Clean URL, Layout, and Scrolling. Content width is client width minus both outer margins, with a 240-pixel calculation floor; that floor is not an enforced minimum window size.

Rows have a 64-pixel pitch. Each visible card is inset horizontally by the focus-inset token and vertically by the row-inset token, giving a 56-pixel face and an 8-pixel inter-card gap. Title and detail start at the card-text inset. Action buttons divide the available width equally with the gap token between them.

Actions are anchored above a 24-pixel status allocation. Optional inputs occupy an additional 62 pixels including their label and separation. Layout omits the input. Short utilities fit their content: source reserves two row slots for zero or one row, at least four for other short lists, and at most seven before native scrolling. The Clipboard capture predates the current short-list fitting and is not a rule for preserving a large empty canvas.

**The Fit the Utility Rule.** Let content determine panel height within the existing row-slot limits. Keep longer collections inside the native scrolling list.

## Elevation & Depth

Depth comes from tonal surfaces, selection fill, and the operating system's window frame. The client draws no shadows, blur, gradients, or animated elevation. Windows owns any exterior window shadow; no application shadow token is established.

## Shapes

Owner-drawn cards, actions, and navigation use the control radius. GDI receives an 8-pixel ellipse diameter in `RoundRect`, which produces a nominal 4-pixel corner radius; do not mistake that argument for an 8-pixel radius. Native edit fields retain their system border and rectangular silhouette. Focus uses a one-device-pixel `FrameRect` stroke.

Switches have a 38 × 18-pixel capsule track and a 12-pixel knob, drawn with 18- and 12-pixel ellipse diameters respectively. Navigation icons are small GDI rectangles and tracks, approximately 16 × 14 pixels, rather than font glyphs or external brand assets.

## Components

### Buttons

Compact owner-drawn controls sit in one bottom action row. The first action uses blue with a Graphite Ground label when enabled; others use inset graphite. Disabled controls use muted labels and inset graphite. A pressed secondary action uses selected slate. Labels are centered, with no padding value fabricated from the full-width label rectangle.

Focus is a rectangular inset outline: blue for ordinary actions and inactive navigation, Graphite Ground for blue controls. No bespoke hover state or transition is implemented.

### Navigation

Four native owner-drawn buttons form a single equal-width strip. Active fill is blue; resting fill is inset graphite. Each has a geometric icon followed by its label. Active icons and labels use Graphite Ground; inactive icons use blue. Preserve native tab navigation and meaningful text labels.

### Cards / Containers

A native fixed-height list owns repeated rounded cards. Selected fill is selected slate; keyboard focus outlines the card in blue. The title is semibold and the explanation is muted regular text. Rows can be selected, activated with Enter or double-click, or immediately toggled where the model supports direct activation.

### Inputs / Fields

A labeled native `EDIT` control supports horizontal text scrolling and keyboard input. The visible label describes search, rule syntax, or an executable exclusion; the cue banner adds an example. Native border and focus behavior remain platform-owned; the field uses the inset graphite brush.

### Inline Switches

Titles containing explicit On or Off state receive a matching visual switch at the right. Text state remains present. On tracks are blue; off tracks are inset graphite; the cool-white knob changes position immediately. The switch is drawn within the row, not a separate focusable control.

### Status and Empty State

A muted status line below actions reports real action results. Empty clipboard history uses the same two-line card pattern as populated content. Service stopped, unavailable settings, and absent links are explained in ordinary state text rather than fabricated success indicators.

## Do's and Don'ts

### Do:

- **Do** preserve the compact native panel, geometric icons, and two-line utility rows.
- **Do** use the recorded DPI scaling and content-fitting row limits.
- **Do** keep state words visible alongside switch position and accent color.
- **Do** retain keyboard activation, focus order, and native list scrolling.
- **Do** keep action feedback beside the utility that produced it.

### Don't:

- **Don't** turn the utility into a website or dashboard shell.
- **Don't** copy the original application's protected identity or visual assets.
- **Don't** invent animation, shadow, breakpoint, or display-type scales absent from the native artifact.
- **Don't** expand the existing functional uppercase context and input labels into a decorative eyebrow system.
