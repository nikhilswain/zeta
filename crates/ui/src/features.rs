// SPDX-License-Identifier: GPL-3.0-or-later
//! Rows for the Features page.

use zeta_core::{Feature, FeatureGroup, WindowsSupport, is_implemented, windows_support};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeaturesTab {
    All,
    Installed,
    Available,
    ComingLater,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowState {
    Installed,
    Available,
    ComingLater,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeatureRow {
    pub feature: Feature,
    pub title: String,
    pub blurb: String,
    pub state: RowState,
    /// Removed, but its saved settings are still on disk.
    pub settings_kept: bool,
}

pub fn feature_rows(
    installed: &[Feature],
    ever_configured: &[Feature],
    tab: FeaturesTab,
) -> Vec<(FeatureGroup, Vec<FeatureRow>)> {
    let mut out = Vec::new();
    for group in FeatureGroup::ALL {
        let rows: Vec<FeatureRow> = Feature::ALL
            .into_iter()
            .filter(|f| f.group() == group)
            .filter_map(|f| row_for(f, installed, ever_configured, tab))
            .collect();
        if !rows.is_empty() {
            out.push((group, rows));
        }
    }
    out
}

fn row_for(
    feature: Feature,
    installed: &[Feature],
    ever_configured: &[Feature],
    tab: FeaturesTab,
) -> Option<FeatureRow> {
    if windows_support(feature) == WindowsSupport::Drop {
        return None;
    }
    let is_installed = installed.contains(&feature);
    let state = if !is_implemented(feature) {
        RowState::ComingLater
    } else if is_installed {
        RowState::Installed
    } else {
        RowState::Available
    };
    let shown = match tab {
        FeaturesTab::All => true,
        FeaturesTab::Installed => state == RowState::Installed,
        FeaturesTab::Available => state == RowState::Available,
        FeaturesTab::ComingLater => state == RowState::ComingLater,
    };
    shown.then(|| FeatureRow {
        feature,
        title: title_of(feature),
        blurb: blurb_of(feature).into(),
        state,
        settings_kept: !is_installed && ever_configured.contains(&feature),
    })
}

/// Hand-written names for the implemented features; the rest are derived from the id.
pub fn title_of(f: Feature) -> String {
    match f {
        Feature::KeepAwake => "Keep awake".into(),
        Feature::WindowLayout => "Window layout".into(),
        Feature::ClipboardHistory => "Clipboard history".into(),
        Feature::UrlCleaner => "Clean URLs".into(),
        Feature::ScrollInverter => "Reverse scrolling".into(),
        Feature::ScrollHorizontal => "Horizontal scrolling".into(),
        Feature::SmoothScroll => "Smooth scrolling".into(),
        Feature::LinearScroll => "Linear scrolling".into(),
        _ => humanize(f.id()),
    }
}

fn blurb_of(f: Feature) -> &'static str {
    match f {
        Feature::KeepAwake => "Stop the PC from sleeping, for a set time or until you turn it off.",
        Feature::WindowLayout => "Snap windows to halves, thirds and corners with shortcuts.",
        Feature::ClipboardHistory => "Remember what you copy and paste it again later.",
        Feature::UrlCleaner => "Strip tracking parameters from copied links.",
        Feature::ScrollInverter => "Flip the direction of the mouse wheel.",
        Feature::ScrollHorizontal => "Scroll sideways by holding a key while using the wheel.",
        Feature::SmoothScroll => "Ease wheel scrolling instead of jumping.",
        Feature::LinearScroll => "Make every wheel notch scroll the same distance.",
        _ => "",
    }
}

/// `windowLayout` becomes `Window layout`.
fn humanize(id: &str) -> String {
    let mut out = String::new();
    for c in id.chars() {
        if c.is_uppercase() && !out.is_empty() {
            out.push(' ');
            out.extend(c.to_lowercase());
        } else if out.is_empty() {
            out.extend(c.to_uppercase());
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all_rows(tab: FeaturesTab, installed: &[Feature]) -> Vec<FeatureRow> {
        feature_rows(installed, &[], tab)
            .into_iter()
            .flat_map(|(_, rows)| rows)
            .collect()
    }

    #[test]
    fn drop_features_never_listed() {
        for tab in [
            FeaturesTab::All,
            FeaturesTab::Installed,
            FeaturesTab::Available,
            FeaturesTab::ComingLater,
        ] {
            assert!(
                all_rows(tab, &[Feature::KeepAwake])
                    .iter()
                    .all(|r| windows_support(r.feature) != WindowsSupport::Drop)
            );
        }
        assert!(
            !all_rows(FeaturesTab::All, &[])
                .iter()
                .any(|r| r.feature == Feature::DockPreview)
        );
    }

    #[test]
    fn coming_later_tab_lists_unimplemented_portable() {
        let rows = all_rows(FeaturesTab::ComingLater, &[]);
        assert!(!rows.is_empty());
        for r in &rows {
            assert!(!is_implemented(r.feature));
            assert_ne!(windows_support(r.feature), WindowsSupport::Drop);
            assert_eq!(r.state, RowState::ComingLater);
        }
        assert!(rows.iter().any(|r| r.feature == Feature::Switcher));
    }

    #[test]
    fn removed_feature_shows_settings_kept() {
        let groups = feature_rows(&[], &[Feature::KeepAwake], FeaturesTab::Available);
        let row = groups
            .into_iter()
            .flat_map(|(_, rows)| rows)
            .find(|r| r.feature == Feature::KeepAwake)
            .expect("keep awake is available");
        assert_eq!(row.state, RowState::Available);
        assert!(row.settings_kept);

        let installed = feature_rows(
            &[Feature::KeepAwake],
            &[Feature::KeepAwake],
            FeaturesTab::Installed,
        );
        assert!(
            installed
                .iter()
                .flat_map(|(_, r)| r)
                .all(|r| !r.settings_kept)
        );
    }
}
