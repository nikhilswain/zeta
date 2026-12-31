// SPDX-License-Identifier: GPL-3.0-or-later
//! Platform-neutral spine: feature identity, groups, permissions and the
//! availability layer.
//!
//! Nothing in this crate touches an OS API. It compiles and tests on any host,
//! which is what makes it the safe place to start a port.

#![forbid(unsafe_code)]
#![allow(clippy::upper_case_acronyms)]

mod availability;
mod feature;
mod group;
mod permission;
mod windows_generated;

pub use availability::{Availability, Preset};
pub use feature::{COUNT, Feature};
pub use group::FeatureGroup;
pub use permission::Permission;
pub use windows_generated::{WindowsSupport, windows_support};

/// The features that have a working Windows implementation today.
pub const IMPLEMENTED: [Feature; 43] = [
    Feature::KeepAwake,
    Feature::WindowLayout,
    Feature::ClipboardHistory,
    Feature::UrlCleaner,
    Feature::ScrollInverter,
    Feature::ScrollHorizontal,
    Feature::SmoothScroll,
    Feature::LinearScroll,
    Feature::Shelf,
    Feature::Notch,
    Feature::NotchTimer,
    Feature::NotchLyrics,
    Feature::SoundOutputSwitcher,
    Feature::Mixer,
    Feature::MicMute,
    Feature::MonitorCPU,
    Feature::MonitorGPU,
    Feature::MonitorMemory,
    Feature::MonitorNetwork,
    Feature::MonitorDisk,
    Feature::MonitorPower,
    Feature::PastePlain,
    Feature::NotchDownloads,
    Feature::PortManager,
    Feature::KillProcess,
    Feature::Cleaner,
    Feature::Uninstaller,
    Feature::CommandBar,
    Feature::ScreenOCR,
    Feature::Screenshot,
    Feature::ScreenRecorder,
    Feature::AppUpdates,
    Feature::ConnectedDevices,
    Feature::Brightness,
    Feature::Scratchpad,
    Feature::ColorPicker,
    Feature::TextSnippets,
    Feature::MouseNavigation,
    Feature::NotchAgents,
    Feature::ScreenTime,
    Feature::MonitorFocus,
    Feature::BatteryTracker,
    Feature::WindowPicker,
];

pub fn is_implemented(feature: Feature) -> bool {
    IMPLEMENTED.contains(&feature)
}

/// Features folded into another one here: never listed or installed on
/// their own, and an old install of one becomes the feature it joined.
pub fn merged_into(feature: Feature) -> Option<Feature> {
    match feature {
        Feature::QuickLauncher => Some(Feature::CommandBar),
        _ => None,
    }
}

/// Everything the catalog knows about one feature, joined for display code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FeatureInfo {
    pub feature: Feature,
    pub id: &'static str,
    pub group: FeatureGroup,
}

pub fn catalog() -> impl Iterator<Item = FeatureInfo> {
    Feature::ALL.into_iter().map(|feature| FeatureInfo {
        feature,
        id: feature.id(),
        group: feature.group(),
    })
}

#[cfg(test)]
mod windows_support_tests {
    use super::*;

    fn count(kind: WindowsSupport) -> usize {
        Feature::ALL
            .into_iter()
            .filter(|f| windows_support(*f) == kind)
            .count()
    }

    #[test]
    fn drop_count_is_12() {
        assert_eq!(count(WindowsSupport::Drop), 12);
    }

    #[test]
    fn native_plus_adapt_is_71() {
        assert_eq!(
            count(WindowsSupport::Native) + count(WindowsSupport::Adapt),
            71
        );
    }

    #[test]
    fn implemented_are_portable() {
        for f in IMPLEMENTED {
            assert_ne!(windows_support(f), WindowsSupport::Drop, "{f:?}");
            assert!(is_implemented(f));
        }
    }

    #[test]
    fn merged_features_join_implemented_ones() {
        for f in Feature::ALL {
            if let Some(into) = merged_into(f) {
                assert!(!is_implemented(f), "{f:?}");
                assert!(is_implemented(into), "{f:?} joins {into:?}");
            }
        }
        assert_eq!(
            merged_into(Feature::QuickLauncher),
            Some(Feature::CommandBar)
        );
    }

    #[test]
    fn dock_preview_is_drop() {
        assert_eq!(windows_support(Feature::DockPreview), WindowsSupport::Drop);
        assert!(!is_implemented(Feature::DockPreview));
    }
}
