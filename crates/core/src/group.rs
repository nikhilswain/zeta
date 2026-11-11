// SPDX-License-Identifier: GPL-3.0-or-later
//! Hub sections, in upstream display order (the order is the UI order).

/// One hub section. The discriminant is the display index.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FeatureGroup {
    WindowsDock = 0,
    MouseKeyboard = 1,
    ClipboardFiles = 2,
    Sound = 3,
    EnergyDisplay = 4,
    Tools = 5,
    /// Zeta's own: not an upstream section.
    Developer = 6,
    DynamicIsland = 7,
    Monitor = 8,
}

impl FeatureGroup {
    pub const ALL: [FeatureGroup; 9] = [
        FeatureGroup::WindowsDock,
        FeatureGroup::MouseKeyboard,
        FeatureGroup::ClipboardFiles,
        FeatureGroup::Sound,
        FeatureGroup::EnergyDisplay,
        FeatureGroup::Tools,
        FeatureGroup::Developer,
        FeatureGroup::DynamicIsland,
        FeatureGroup::Monitor,
    ];

    /// Upstream `FeatureGroup.rawValue` (Developer is Zeta's own).
    pub const fn id(self) -> &'static str {
        match self {
            FeatureGroup::WindowsDock => "windowsDock",
            FeatureGroup::MouseKeyboard => "mouseKeyboard",
            FeatureGroup::ClipboardFiles => "clipboardFiles",
            FeatureGroup::Sound => "sound",
            FeatureGroup::EnergyDisplay => "energyDisplay",
            FeatureGroup::Tools => "tools",
            FeatureGroup::Developer => "developer",
            FeatureGroup::DynamicIsland => "dynamicIsland",
            FeatureGroup::Monitor => "monitor",
        }
    }

    /// Section heading used by the panel/settings listings.
    pub const fn title(self) -> &'static str {
        match self {
            FeatureGroup::WindowsDock => "Windows and Dock",
            FeatureGroup::MouseKeyboard => "Mouse and keyboard",
            FeatureGroup::ClipboardFiles => "Clipboard, files and links",
            FeatureGroup::Sound => "Sound",
            FeatureGroup::EnergyDisplay => "Energy and display",
            FeatureGroup::Tools => "Everyday tools",
            FeatureGroup::Developer => "Developer tools",
            FeatureGroup::DynamicIsland => "Dynamic Island",
            FeatureGroup::Monitor => "Monitor",
        }
    }

    pub const fn index(self) -> usize {
        self as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn group_ids_are_upstream_raw_values() {
        let ids: Vec<&str> = FeatureGroup::ALL.iter().map(|g| g.id()).collect();
        assert_eq!(
            ids,
            [
                "windowsDock",
                "mouseKeyboard",
                "clipboardFiles",
                "sound",
                "energyDisplay",
                "tools",
                "developer",
                "dynamicIsland",
                "monitor"
            ]
        );
    }

    #[test]
    fn display_order_is_declaration_order() {
        for (index, group) in FeatureGroup::ALL.into_iter().enumerate() {
            assert_eq!(group.index(), index, "{} out of order", group.id());
        }
    }
}
