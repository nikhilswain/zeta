// SPDX-License-Identifier: GPL-3.0-or-later
//! Pages, sidebar groups and breadcrumbs.

use zeta_core::{Feature, FeatureGroup};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Home,
    Group(FeatureGroup),
    Feature(PageId),
    Features,
    General,
}

/// One settings page per implemented feature; the four scroll features share one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageId {
    KeepAwake,
    WindowLayout,
    Clipboard,
    CleanUrl,
    Scrolling,
}

impl PageId {
    pub const ALL: [PageId; 5] = [
        PageId::KeepAwake,
        PageId::WindowLayout,
        PageId::Clipboard,
        PageId::CleanUrl,
        PageId::Scrolling,
    ];

    pub fn title(self) -> &'static str {
        match self {
            PageId::KeepAwake => "Keep awake",
            PageId::WindowLayout => "Window layout",
            PageId::Clipboard => "Clipboard history",
            PageId::CleanUrl => "Clean URLs",
            PageId::Scrolling => "Scrolling",
        }
    }

    /// The feature whose group places this page in the sidebar.
    fn anchor(self) -> Feature {
        match self {
            PageId::KeepAwake => Feature::KeepAwake,
            PageId::WindowLayout => Feature::WindowLayout,
            PageId::Clipboard => Feature::ClipboardHistory,
            PageId::CleanUrl => Feature::UrlCleaner,
            PageId::Scrolling => Feature::ScrollInverter,
        }
    }
}

/// The page that hosts an implemented feature, or `None` for features without one.
pub fn page_id(f: Feature) -> Option<PageId> {
    match f {
        Feature::KeepAwake => Some(PageId::KeepAwake),
        Feature::WindowLayout => Some(PageId::WindowLayout),
        Feature::ClipboardHistory => Some(PageId::Clipboard),
        Feature::UrlCleaner => Some(PageId::CleanUrl),
        Feature::ScrollInverter
        | Feature::ScrollHorizontal
        | Feature::SmoothScroll
        | Feature::LinearScroll => Some(PageId::Scrolling),
        _ => None,
    }
}

/// For implemented features only; use [`page_id`] when that is not guaranteed.
pub fn page_for(f: Feature) -> PageId {
    page_id(f).unwrap_or_else(|| panic!("{f:?} has no settings page"))
}

pub fn group_of(p: PageId) -> FeatureGroup {
    p.anchor().group()
}

pub fn sidebar_title(g: FeatureGroup) -> &'static str {
    match g {
        FeatureGroup::WindowsDock => "Windows",
        FeatureGroup::MouseKeyboard => "Mouse & keyboard",
        FeatureGroup::ClipboardFiles => "Clipboard & files",
        FeatureGroup::Sound => "Sound",
        FeatureGroup::EnergyDisplay => "Energy & display",
        FeatureGroup::Tools => "Everyday tools",
        FeatureGroup::DynamicIsland => "Island",
        FeatureGroup::Monitor => "Monitor",
    }
}

/// Groups in upstream order that contain at least one installed feature.
pub fn visible_groups(installed: &[Feature]) -> Vec<FeatureGroup> {
    FeatureGroup::ALL
        .into_iter()
        .filter(|g| installed.iter().any(|f| f.group() == *g))
        .collect()
}

pub fn breadcrumb(p: &Page) -> Vec<String> {
    match p {
        Page::Home => vec!["Home".into()],
        Page::Group(g) => vec![sidebar_title(*g).into()],
        Page::Feature(id) => vec![sidebar_title(group_of(*id)).into(), id.title().into()],
        Page::Features => vec!["Features".into()],
        Page::General => vec!["General".into()],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scroll_features_share_page() {
        for f in [
            Feature::ScrollInverter,
            Feature::ScrollHorizontal,
            Feature::SmoothScroll,
            Feature::LinearScroll,
        ] {
            assert_eq!(page_for(f), PageId::Scrolling);
        }
        assert_eq!(page_for(Feature::KeepAwake), PageId::KeepAwake);
        assert_eq!(page_id(Feature::DockPreview), None);
    }

    #[test]
    fn visible_groups_only_installed() {
        let got = visible_groups(&[Feature::SmoothScroll, Feature::KeepAwake]);
        assert_eq!(
            got,
            [FeatureGroup::MouseKeyboard, FeatureGroup::EnergyDisplay]
        );
    }

    #[test]
    fn removing_last_feature_hides_group() {
        let with = visible_groups(&[Feature::KeepAwake, Feature::WindowLayout]);
        assert!(with.contains(&FeatureGroup::EnergyDisplay));
        let without = visible_groups(&[Feature::WindowLayout]);
        assert!(!without.contains(&FeatureGroup::EnergyDisplay));
        assert!(visible_groups(&[]).is_empty());
    }

    #[test]
    fn breadcrumb_for_scrolling() {
        assert_eq!(
            breadcrumb(&Page::Feature(PageId::Scrolling)),
            ["Mouse & keyboard", "Scrolling"]
        );
    }
}
