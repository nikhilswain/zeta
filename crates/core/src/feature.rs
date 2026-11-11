// SPDX-License-Identifier: GPL-3.0-or-later
//! The feature enum itself is generated from the upstream catalog so the ids
//! can never drift. This module only adds behaviour the generator cannot own.

use crate::FeatureGroup;

include!("feature_generated.rs");

impl Feature {
    /// The hub section this feature sits in: upstream's, except Zeta's own
    /// Developer section.
    pub const fn group(self) -> FeatureGroup {
        match self {
            Feature::PortManager
            | Feature::KillProcess
            | Feature::Cleaner
            | Feature::Uninstaller => FeatureGroup::Developer,
            _ => self.upstream_group(),
        }
    }

    /// The hub section this feature belongs to, in display order.
    pub fn section_index(self) -> usize {
        self.group() as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn catalog_size_matches_upstream() {
        assert_eq!(COUNT, 79);
        assert_eq!(Feature::ALL.len(), 79);
    }

    #[test]
    fn ids_are_unique_and_round_trip() {
        let mut seen = HashSet::new();
        for feature in Feature::ALL {
            let id = feature.id();
            assert!(seen.insert(id), "duplicate id: {id}");
            assert_eq!(Feature::from_id(id), Some(feature));
            assert!(!id.is_empty());
            assert!(
                id.chars().next().is_some_and(|c| c.is_ascii_lowercase()),
                "upstream ids are lowerCamelCase: {id}"
            );
        }
        assert_eq!(Feature::from_id("notAFeature"), None);
        assert_eq!(Feature::from_id(""), None);
    }

    #[test]
    fn group_distribution_matches_the_hub() {
        let expected = [
            (FeatureGroup::WindowsDock, 7),
            (FeatureGroup::MouseKeyboard, 15),
            (FeatureGroup::ClipboardFiles, 7),
            (FeatureGroup::Sound, 5),
            (FeatureGroup::EnergyDisplay, 4),
            (FeatureGroup::Tools, 16),
            (FeatureGroup::Developer, 4),
            (FeatureGroup::DynamicIsland, 13),
            (FeatureGroup::Monitor, 8),
        ];
        for (group, count) in expected {
            let actual = Feature::ALL.iter().filter(|f| f.group() == group).count();
            assert_eq!(actual, count, "group {} has {actual} features", group.id());
        }
        assert_eq!(
            expected.iter().map(|(_, n)| n).sum::<usize>(),
            Feature::ALL.len()
        );
    }

    #[test]
    fn identity_is_stable_for_persisted_ids() {
        // These strings are persisted in settings; renaming any of them would
        // silently lose a user's choice.
        assert_eq!(Feature::Switcher.id(), "switcher");
        assert_eq!(Feature::KeepAwake.id(), "keepAwake");
        assert_eq!(Feature::MonitorCPU.id(), "monitorCPU");
        assert_eq!(Feature::NotchAgents.id(), "notchAgents");
        assert_eq!(Feature::ScrollInverter.group(), FeatureGroup::MouseKeyboard);
        assert_eq!(Feature::KeepAwake.group(), FeatureGroup::EnergyDisplay);
    }

    #[test]
    fn catalog_iterator_covers_every_feature() {
        assert_eq!(crate::catalog().count(), COUNT);
        assert_eq!(
            crate::catalog()
                .filter(|info| info.group == FeatureGroup::Monitor)
                .count(),
            8
        );
    }
}
