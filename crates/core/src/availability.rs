// SPDX-License-Identifier: GPL-3.0-or-later
//! Availability is a layer **above** each feature's own switches.
//!
//! Upstream rules this module encodes:
//!   * uninstalling hides the UI and stops the service, but settings survive;
//!   * installing again restores the previous choices;
//!   * a preset uninstalls everything outside it and keeps all settings.
//!
//! The service lifecycle itself is platform code; this is only the set.

use std::collections::BTreeSet;

use crate::Feature;

/// Upstream hub presets (`Core/FeaturePresets.swift`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Preset {
    /// Clean installs start here before any feature binding runs.
    Essential,
    /// The window-management bundle.
    Windows,
    /// Battery-minded subset.
    Battery,
}

impl Preset {
    pub const ALL: [Preset; 3] = [Preset::Essential, Preset::Windows, Preset::Battery];

    pub fn features(self) -> &'static [Feature] {
        match self {
            Preset::Essential => &[
                Feature::Mixer,
                Feature::KeepAwake,
                Feature::MonitorCPU,
                Feature::MonitorGPU,
                Feature::MonitorMemory,
                Feature::MonitorNetwork,
                Feature::MonitorDisk,
                Feature::MonitorPower,
            ],
            Preset::Windows => &[
                Feature::Switcher,
                Feature::WindowLayout,
                Feature::DockPreview,
                Feature::DockClick,
                Feature::WindowMaximizer,
            ],
            Preset::Battery => &[
                Feature::MonitorCPU,
                Feature::MonitorMemory,
                Feature::MonitorPower,
            ],
        }
    }

    /// Whether the feature is dropped on Windows. Presets keep upstream shape
    /// so settings stay portable; the Windows build filters at install time.
    pub fn contains(self, feature: Feature) -> bool {
        self.features().contains(&feature)
    }
}

/// The installed-feature set.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Availability {
    installed: BTreeSet<Feature>,
}

impl Availability {
    /// Empty set: nothing is installed. Use [`Availability::clean_install`] for
    /// the upstream first-run behaviour.
    pub fn new() -> Self {
        Self::default()
    }

    /// What a fresh install starts with: the Essential preset.
    pub fn clean_install() -> Self {
        let mut availability = Self::new();
        availability.install_preset(Preset::Essential);
        availability
    }

    pub fn is_installed(&self, feature: Feature) -> bool {
        self.installed.contains(&feature)
    }

    /// Returns true when the set changed.
    pub fn install(&mut self, feature: Feature) -> bool {
        self.installed.insert(feature)
    }

    /// Returns true when the set changed. Deliberately leaves settings alone.
    pub fn uninstall(&mut self, feature: Feature) -> bool {
        self.installed.remove(&feature)
    }

    /// Replaces the set with the preset, keeping every setting untouched.
    pub fn install_preset(&mut self, preset: Preset) {
        self.installed = preset.features().iter().copied().collect();
    }

    pub fn len(&self) -> usize {
        self.installed.len()
    }

    pub fn is_empty(&self) -> bool {
        self.installed.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = Feature> + '_ {
        self.installed.iter().copied()
    }

    /// Persisted form: ids sorted by name, so the file is stable and diffable
    /// regardless of the enum's declaration order.
    pub fn to_ids(&self) -> Vec<&'static str> {
        let mut ids: Vec<&'static str> = self.installed.iter().map(|f| f.id()).collect();
        ids.sort_unstable();
        ids
    }

    /// Decoding never fails: unknown ids are reported, not fatal, so a file
    /// written by a newer build cannot break this one.
    pub fn from_ids<'a>(ids: impl IntoIterator<Item = &'a str>) -> (Self, Vec<String>) {
        let mut availability = Self::new();
        let mut unknown = Vec::new();
        for id in ids {
            match Feature::from_id(id) {
                Some(feature) => {
                    availability.install(feature);
                }
                None => unknown.push(id.to_string()),
            }
        }
        (availability, unknown)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_install_is_the_essential_preset() {
        let availability = Availability::clean_install();
        assert_eq!(availability.len(), Preset::Essential.features().len());
        assert!(availability.is_installed(Feature::KeepAwake));
        assert!(!availability.is_installed(Feature::Switcher));
    }

    #[test]
    fn uninstall_and_reinstall_are_idempotent() {
        let mut availability = Availability::new();
        assert!(availability.install(Feature::ClipboardHistory));
        assert!(!availability.install(Feature::ClipboardHistory));
        assert!(availability.uninstall(Feature::ClipboardHistory));
        assert!(!availability.uninstall(Feature::ClipboardHistory));
        assert!(availability.is_empty());
    }

    #[test]
    fn presets_replace_the_set_without_touching_others_state() {
        let mut availability = Availability::new();
        availability.install(Feature::Screenshot);
        availability.install(Feature::TextSnippets);
        availability.install_preset(Preset::Windows);
        assert_eq!(
            availability.iter().collect::<Vec<_>>(),
            Preset::Windows
                .features()
                .iter()
                .copied()
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect::<Vec<_>>()
        );
        assert!(!availability.is_installed(Feature::Screenshot));
        assert_eq!(Preset::Windows.features().len(), 5);
    }

    #[test]
    fn persisted_ids_round_trip_and_report_unknowns() {
        let mut availability = Availability::new();
        availability.install(Feature::KeepAwake);
        availability.install(Feature::UrlCleaner);
        let ids = availability.to_ids();
        assert_eq!(ids, vec!["keepAwake", "urlCleaner"]);

        let (decoded, unknown) = Availability::from_ids(ids);
        assert_eq!(decoded, availability);
        assert!(unknown.is_empty());

        let (decoded, unknown) = Availability::from_ids(["keepAwake", "futureFeature"]);
        assert_eq!(decoded.len(), 1);
        assert_eq!(unknown, vec!["futureFeature".to_string()]);
    }

    #[test]
    fn presets_reference_real_features() {
        for preset in Preset::ALL {
            for feature in preset.features() {
                assert_eq!(
                    Feature::from_id(feature.id()),
                    Some(*feature),
                    "{:?} contains a stale feature",
                    preset
                );
            }
        }
    }
}
