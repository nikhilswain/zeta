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

impl Page {
    /// Stable name used by the sidebar model and `zeta --ui <page>`.
    pub fn key(&self) -> String {
        match self {
            Page::Home => "home".into(),
            Page::Features => "features".into(),
            Page::General => "general".into(),
            Page::Group(group) => group.id().into(),
            Page::Feature(id) => id.key().into(),
        }
    }

    pub fn from_key(key: &str) -> Option<Page> {
        match key {
            "home" => Some(Page::Home),
            "features" => Some(Page::Features),
            "general" => Some(Page::General),
            // The Quick launcher's page joined the Command bar's.
            "launcher" => Some(Page::Feature(PageId::CommandBar)),
            _ => PageId::ALL
                .into_iter()
                .find(|id| id.key() == key)
                .map(Page::Feature)
                .or_else(|| {
                    FeatureGroup::ALL
                        .into_iter()
                        .find(|g| g.id() == key)
                        .map(Page::Group)
                }),
        }
    }
}

/// One settings page per implemented feature; the four scroll features share one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageId {
    KeepAwake,
    WindowLayout,
    MonitorFocus,
    Clipboard,
    CleanUrl,
    Scrolling,
    Island,
    Ports,
    Processes,
    Cleaner,
    Uninstaller,
    Scratchpad,
    ColorPicker,
    Snippets,
    CommandBar,
    ScreenText,
    Screenshot,
    Recorder,
    AppUpdates,
    Displays,
    ScreenTime,
}

impl PageId {
    pub const ALL: [PageId; 21] = [
        PageId::KeepAwake,
        PageId::WindowLayout,
        PageId::MonitorFocus,
        PageId::Clipboard,
        PageId::CleanUrl,
        PageId::Scrolling,
        PageId::Island,
        PageId::Ports,
        PageId::Processes,
        PageId::Cleaner,
        PageId::Uninstaller,
        PageId::Scratchpad,
        PageId::ColorPicker,
        PageId::Snippets,
        PageId::CommandBar,
        PageId::ScreenText,
        PageId::Screenshot,
        PageId::Recorder,
        PageId::AppUpdates,
        PageId::Displays,
        PageId::ScreenTime,
    ];

    pub fn key(self) -> &'static str {
        match self {
            PageId::KeepAwake => "keep-awake",
            PageId::MonitorFocus => "monitor-focus",
            PageId::WindowLayout => "window-layout",
            PageId::Clipboard => "clipboard",
            PageId::CleanUrl => "clean-url",
            PageId::Scrolling => "scrolling",
            PageId::Island => "island",
            PageId::Ports => "ports",
            PageId::Processes => "processes",
            PageId::Cleaner => "cleaner",
            PageId::Uninstaller => "uninstaller",
            PageId::Scratchpad => "scratchpad",
            PageId::ColorPicker => "color-picker",
            PageId::Snippets => "snippets",
            PageId::CommandBar => "command-bar",
            PageId::ScreenText => "screen-text",
            PageId::Screenshot => "screenshot",
            PageId::Recorder => "recorder",
            PageId::AppUpdates => "app-updates",
            PageId::Displays => "displays",
            PageId::ScreenTime => "screen-time",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            PageId::KeepAwake => "Keep awake",
            PageId::MonitorFocus => "Monitor focus",
            PageId::WindowLayout => "Window layout",
            PageId::Clipboard => "Clipboard history",
            PageId::CleanUrl => "Clean URLs",
            PageId::Scrolling => "Scrolling",
            PageId::Island => "Island",
            PageId::Ports => "Port manager",
            PageId::Processes => "Kill process",
            PageId::Cleaner => "Cleaner",
            PageId::Uninstaller => "Uninstaller",
            PageId::Scratchpad => "Workspace",
            PageId::ColorPicker => "Color picker",
            PageId::Snippets => "Text snippets",
            PageId::CommandBar => "Command bar",
            PageId::ScreenText => "Screen text capture",
            PageId::Screenshot => "Screenshots",
            PageId::Recorder => "Screen recorder",
            PageId::AppUpdates => "App updates",
            PageId::Displays => "Displays",
            PageId::ScreenTime => "Screen time",
        }
    }

    /// The feature whose group places this page in the sidebar.
    fn anchor(self) -> Feature {
        match self {
            PageId::KeepAwake => Feature::KeepAwake,
            PageId::MonitorFocus => Feature::MonitorFocus,
            PageId::WindowLayout => Feature::WindowLayout,
            PageId::Clipboard => Feature::ClipboardHistory,
            PageId::CleanUrl => Feature::UrlCleaner,
            PageId::Scrolling => Feature::ScrollInverter,
            PageId::Island => Feature::Notch,
            PageId::Ports => Feature::PortManager,
            PageId::Processes => Feature::KillProcess,
            PageId::Cleaner => Feature::Cleaner,
            PageId::Uninstaller => Feature::Uninstaller,
            PageId::Scratchpad => Feature::Scratchpad,
            PageId::ColorPicker => Feature::ColorPicker,
            PageId::Snippets => Feature::TextSnippets,
            PageId::CommandBar => Feature::CommandBar,
            PageId::ScreenText => Feature::ScreenOCR,
            PageId::Screenshot => Feature::Screenshot,
            PageId::Recorder => Feature::ScreenRecorder,
            PageId::AppUpdates => Feature::AppUpdates,
            PageId::Displays => Feature::Brightness,
            PageId::ScreenTime => Feature::ScreenTime,
        }
    }
}

/// The page that hosts an implemented feature, or `None` for features without one.
pub fn page_id(f: Feature) -> Option<PageId> {
    match f {
        Feature::KeepAwake => Some(PageId::KeepAwake),
        Feature::MonitorFocus => Some(PageId::MonitorFocus),
        Feature::WindowLayout => Some(PageId::WindowLayout),
        Feature::ClipboardHistory | Feature::PastePlain => Some(PageId::Clipboard),
        Feature::UrlCleaner => Some(PageId::CleanUrl),
        Feature::PortManager => Some(PageId::Ports),
        Feature::KillProcess => Some(PageId::Processes),
        Feature::Cleaner => Some(PageId::Cleaner),
        Feature::Uninstaller => Some(PageId::Uninstaller),
        Feature::Scratchpad => Some(PageId::Scratchpad),
        Feature::ColorPicker => Some(PageId::ColorPicker),
        Feature::TextSnippets => Some(PageId::Snippets),
        Feature::CommandBar | Feature::WindowPicker => Some(PageId::CommandBar),
        Feature::ScreenOCR => Some(PageId::ScreenText),
        Feature::Screenshot => Some(PageId::Screenshot),
        Feature::ScreenRecorder => Some(PageId::Recorder),
        Feature::AppUpdates => Some(PageId::AppUpdates),
        Feature::Brightness => Some(PageId::Displays),
        Feature::ScreenTime => Some(PageId::ScreenTime),
        Feature::ScrollInverter
        | Feature::MouseNavigation
        | Feature::ScrollHorizontal
        | Feature::SmoothScroll
        | Feature::LinearScroll => Some(PageId::Scrolling),
        Feature::Notch
        | Feature::Shelf
        | Feature::NotchTimer
        | Feature::NotchLyrics
        | Feature::NotchDownloads
        | Feature::NotchAgents
        | Feature::SoundOutputSwitcher
        | Feature::Mixer
        | Feature::MicMute
        | Feature::MonitorCPU
        | Feature::MonitorGPU
        | Feature::MonitorMemory
        | Feature::MonitorNetwork
        | Feature::MonitorDisk
        | Feature::BatteryTracker
        | Feature::MonitorPower
        | Feature::ConnectedDevices => Some(PageId::Island),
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
        FeatureGroup::Developer => "Developer",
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
    fn island_and_shelf_share_the_island_page() {
        assert_eq!(page_id(Feature::Notch), Some(PageId::Island));
        assert_eq!(page_id(Feature::Shelf), Some(PageId::Island));
        assert_eq!(group_of(PageId::Island), FeatureGroup::DynamicIsland);
        assert_eq!(
            Page::from_key("island"),
            Some(Page::Feature(PageId::Island))
        );
    }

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

    #[test]
    fn page_keys_round_trip() {
        let mut pages = vec![Page::Home, Page::Features, Page::General];
        pages.extend(FeatureGroup::ALL.map(Page::Group));
        pages.extend(PageId::ALL.map(Page::Feature));
        for page in pages {
            assert_eq!(Page::from_key(&page.key()), Some(page), "{page:?}");
        }
        assert_eq!(Page::from_key("nope"), None);
    }
}
