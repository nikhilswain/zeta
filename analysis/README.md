# Analysis dossier — how to read it

This folder reverse-engineers the upstream app into specifications that a Rust
implementation can be held against.

## Method

Everything here was produced from a shallow clone at commit
`a5da7633e09d0ebbf5b5607c0434ded28a239469`, using:

- full-file reads of the core (`main.swift`, `AppDelegate`, `StatusItemController`,
  `FeatureRuntime`, `FeatureCatalog`, `Defaults`, `Permissions`, `GlobalShortcut`,
  `ShellSupport`, `BoundedProcessRunner`, helpers, entitlements, build script);
- a generated declaration index of all 706 Swift files
  (`generated/symbol-index.json`, `generated/module-digest.md`);
- per-folder summaries of the largest service and UI files
  (`generated/service-summary.txt`);
- API-usage and subprocess scans (`generated/api-usage.md`, `summary.json`);
- test inventory (`generated/test-index.json`);
- upstream prose docs (`README`, `docs/PERMISSIONS.md`, `docs/PRIVACY.md`,
  `CONTRIBUTING.md`, `TRADEMARKS.md`).

## Confidence labels

- **Verified** — read directly from source or generated from it.
- **Inferred** — deduced from names, comments or structure; could be wrong.
- **Unverified** — needs a Mac, hardware or a runtime probe. Nothing in this
  dossier was executed on macOS.

## Index

| Doc | Contents |
|---|---|
| [00-executive-summary.md](00-executive-summary.md) | Two-page overview and port verdict |
| [01-repo-and-build.md](01-repo-and-build.md) | Targets, build script, bundle layout, signing, CI, release |
| [02-architecture.md](02-architecture.md) | Layers, startup/shutdown, feature runtime, cross-cutting mechanisms |
| [03-feature-catalog.md](03-feature-catalog.md) | 79 features: group, default, permissions, energy, owner files |
| [04-services/](04-services/) | Ten domain deep dives, one per feature family |
| [05-ui-and-shell.md](05-ui-and-shell.md) | Menu bar, popover, Settings, onboarding, Dynamic Island, design system |
| [06-data-and-persistence.md](06-data-and-persistence.md) | Settings keys, files, formats, backup, privacy classes |
| [07-os-api-map.md](07-os-api-map.md) | macOS API → Rust crate/FFI, availability and risk |
| [08-rust-port-plan.md](08-rust-port-plan.md) | Crate graph, milestones, slice order, test strategy, packaging |
| [09-test-suite.md](09-test-suite.md) | The 250-file suite as a behavioural spec |
| [10-reverse-engineering.md](10-reverse-engineering.md) | Tools and techniques for the parts comments do not explain |
| [11-risks-and-licensing.md](11-risks-and-licensing.md) | GPL, trademarks, private APIs, signing, maintenance |
| [12-inventory.md](12-inventory.md) | Size tables, largest files, dependency list, generated indices |
| [13-glossary.md](13-glossary.md) | macOS/Rust terms used in the dossier |
| [14-decisions.md](14-decisions.md) | Open decisions before scaffolding |
| [15-porting-checklist.md](15-porting-checklist.md) | Milestone/feature parity checkboxes |
| [16-windows-target.md](16-windows-target.md) | Windows target: environment audit, minimal slice, verdict per feature, listings |

## Conventions

- Paths are relative to the repository root, e.g.
  `Sources/Vorssaint/Services/Switcher/AppSwitcher.swift`.
- "Service" means a `final class X: ObservableObject` singleton under
  `Services/`, usually gated by `syncWithPreferences()`.
- "Feature" means an `AppFeature` case; there are 79.
- "Panel" means the menu bar popover (`UI/MenuPanel`).
- Line counts are physical lines; generated strings are counted.

## What this dossier is not

- Not a line-by-line translation, and not a promise of pixel parity.
- Not legal advice. See [11-risks-and-licensing.md](11-risks-and-licensing.md).
- Not proof of runtime behaviour. Every macOS interaction still needs a Mac,
  the right TCC grants and often specific hardware.
