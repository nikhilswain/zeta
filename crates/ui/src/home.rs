// SPDX-License-Identifier: GPL-3.0-or-later
//! Home page model: one card per installed settings page.

use zeta_core::Feature;

use crate::nav::{PageId, page_id};
pub use crate::status::FeatureStatus;

/// What Home needs from the running app.
pub trait StatusSource {
    fn installed(&self) -> Vec<Feature>;
    fn status(&self, f: Feature) -> FeatureStatus;
    /// One line about what the page's feature is doing, e.g. "42 items saved".
    fn summary(&self, p: PageId) -> String;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HomeCard {
    pub page: PageId,
    pub title: String,
    /// The summary, or the failure reason when a feature on the page failed.
    pub status: String,
    pub failed: bool,
    /// Keys joined with `+`, e.g. "Ctrl+Alt+←".
    pub shortcut: Option<String>,
    /// Present when the card carries its own on/off switch.
    pub switch: Option<bool>,
}

pub fn version_text() -> String {
    format!("Zeta {}", env!("CARGO_PKG_VERSION"))
}

pub fn home_cards(source: &impl StatusSource) -> Vec<HomeCard> {
    let installed = source.installed();
    PageId::ALL
        .into_iter()
        .filter_map(|page| {
            let features: Vec<Feature> = installed
                .iter()
                .copied()
                .filter(|f| page_id(*f) == Some(page))
                .collect();
            if features.is_empty() {
                return None;
            }
            let statuses: Vec<FeatureStatus> = features.iter().map(|f| source.status(*f)).collect();
            let failure = statuses.iter().find_map(|s| match s {
                FeatureStatus::Failed(reason) => Some(reason.clone()),
                _ => None,
            });
            let switch =
                (page == PageId::KeepAwake).then(|| statuses.contains(&FeatureStatus::Running));
            Some(HomeCard {
                page,
                title: page.title().into(),
                failed: failure.is_some(),
                status: failure.unwrap_or_else(|| source.summary(page)),
                shortcut: shortcut(page).map(Into::into),
                switch,
            })
        })
        .collect()
}

fn shortcut(page: PageId) -> Option<&'static str> {
    match page {
        PageId::WindowLayout => Some("Ctrl+Alt+←"),
        PageId::CleanUrl => Some("Ctrl+Alt+L"),
        PageId::Scratchpad => Some("Ctrl+Alt+N"),
        PageId::ColorPicker => Some("Ctrl+Alt+P"),
        PageId::Snippets => None,
        PageId::Launcher => Some("Ctrl+Alt+O"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zeta_core::Feature;

    struct Fake {
        installed: Vec<Feature>,
        failed: Option<(Feature, &'static str)>,
    }

    impl StatusSource for Fake {
        fn installed(&self) -> Vec<Feature> {
            self.installed.clone()
        }
        fn status(&self, f: Feature) -> FeatureStatus {
            match self.failed {
                Some((failed, reason)) if failed == f => FeatureStatus::Failed(reason.into()),
                _ => FeatureStatus::Running,
            }
        }
        fn summary(&self, p: PageId) -> String {
            format!("{} summary", p.title())
        }
    }

    #[test]
    fn home_cards_one_per_installed_page() {
        let fake = Fake {
            installed: vec![
                Feature::KeepAwake,
                Feature::ScrollInverter,
                Feature::ScrollHorizontal,
                Feature::SmoothScroll,
                Feature::LinearScroll,
            ],
            failed: None,
        };
        let pages: Vec<PageId> = home_cards(&fake).iter().map(|c| c.page).collect();
        assert_eq!(pages, [PageId::KeepAwake, PageId::Scrolling]);
    }

    #[test]
    fn failed_status_shows_reason_not_on() {
        let fake = Fake {
            installed: vec![Feature::SmoothScroll],
            failed: Some((Feature::SmoothScroll, "The wheel hook was refused")),
        };
        let card = &home_cards(&fake)[0];
        assert_eq!(card.status, "The wheel hook was refused");
        assert!(card.failed);
    }

    #[test]
    fn no_update_claim_in_version_card() {
        let text = version_text().to_lowercase();
        assert!(text.starts_with("zeta "), "{text}");
        assert!(
            !text.contains("up to date") && !text.contains("update"),
            "{text}"
        );
    }
}
