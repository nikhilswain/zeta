// SPDX-License-Identifier: GPL-3.0-or-later
//! Settings search over page names and setting titles.

use crate::nav::{Page, PageId, sidebar_title};
use zeta_core::FeatureGroup;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchEntry {
    pub page: Page,
    /// Page title shown as the hit's main line.
    pub label: String,
    /// Setting title when the entry points at a card inside the page.
    pub setting: Option<String>,
    /// Extra words that should find this entry.
    pub keywords: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchHit {
    pub page: Page,
    pub label: String,
    pub setting: Option<String>,
}

pub const MAX_HITS: usize = 8;

fn entry(page: Page, label: &str, setting: Option<&str>, keywords: &[&str]) -> SearchEntry {
    SearchEntry {
        page,
        label: label.into(),
        setting: setting.map(Into::into),
        keywords: keywords.iter().map(|k| k.to_string()).collect(),
    }
}

/// Pages first, then the cards on each implemented feature page.
pub fn default_index() -> Vec<SearchEntry> {
    let mut index = vec![
        entry(Page::Home, "Home", None, &["overview", "version"]),
        entry(
            Page::Features,
            "Features",
            None,
            &["install", "remove", "add"],
        ),
        entry(Page::General, "General", None, &["startup", "theme"]),
    ];
    for group in FeatureGroup::ALL {
        index.push(entry(Page::Group(group), sidebar_title(group), None, &[]));
    }
    for id in PageId::ALL {
        index.push(entry(Page::Feature(id), id.title(), None, &[]));
    }
    index.push(entry(
        Page::Group(FeatureGroup::Monitor),
        "Monitor",
        Some("Battery tracker"),
        &["battery alerts", "batteries"],
    ));
    let settings: [(PageId, &[&str]); 7] = [
        (
            PageId::KeepAwake,
            &["Keep display on", "Stop after", "Battery floor"],
        ),
        (
            PageId::WindowLayout,
            &["Window gap", "Screen gap", "Margin", "Repeat cycles"],
        ),
        (
            PageId::MonitorFocus,
            &["Smart focus", "Shortcuts for individual monitors"],
        ),
        (PageId::CommandBar, &["Window picker"]),
        (
            PageId::CleanUrl,
            &[
                "Clean automatically",
                "Global parameters",
                "Site parameters",
            ],
        ),
        (
            PageId::Scrolling,
            &[
                "Reverse vertical",
                "Reverse horizontal",
                "Linear scrolling",
                "Smooth scrolling",
                "Frames per notch",
                "Horizontal modifier",
                "Excluded apps",
            ],
        ),
        (
            PageId::Island,
            &[
                "Hide when an app is fullscreen",
                "Clear shelf",
                "Shake while dragging to open the shelf",
            ],
        ),
    ];
    for (id, names) in settings {
        for name in names {
            index.push(entry(Page::Feature(id), id.title(), Some(name), &[]));
        }
    }
    index
}

/// Every query word must prefix-match some word of the entry. Page entries
/// rank before setting entries; order is otherwise the index order.
pub fn search(index: &[SearchEntry], query: &str) -> Vec<SearchHit> {
    let terms: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    if terms.is_empty() {
        return Vec::new();
    }
    let matches = |e: &SearchEntry| {
        let words: Vec<String> = [Some(&e.label), e.setting.as_ref()]
            .into_iter()
            .flatten()
            .chain(e.keywords.iter())
            .flat_map(|s| s.split_whitespace())
            .map(str::to_lowercase)
            .collect();
        terms
            .iter()
            .all(|t| words.iter().any(|w| w.starts_with(t.as_str())))
    };
    let (pages, settings): (Vec<&SearchEntry>, Vec<&SearchEntry>) = index
        .iter()
        .filter(|e| matches(e))
        .partition(|e| e.setting.is_none());
    pages
        .into_iter()
        .chain(settings)
        .take(MAX_HITS)
        .map(|e| SearchHit {
            page: e.page,
            label: e.label.clone(),
            setting: e.setting.clone(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_matches_word_prefix() {
        let hits = search(&default_index(), "smo");
        let first = hits.first().expect("a hit for smo");
        assert_eq!(first.page, Page::Feature(PageId::Scrolling));
        assert_eq!(first.label, "Scrolling");
        assert_eq!(first.setting.as_deref(), Some("Smooth scrolling"));
    }

    #[test]
    fn both_focus_settings_open_monitor_focus() {
        for term in ["smart focus", "monitor focus"] {
            let hits = search(&default_index(), term);
            assert_eq!(hits[0].page, Page::Feature(PageId::MonitorFocus));
        }
    }

    #[test]
    fn search_empty_query_returns_nothing() {
        assert!(search(&default_index(), "").is_empty());
        assert!(search(&default_index(), "   ").is_empty());
    }
}
