//! Clean URL page: the rule list and the picker for the link on the clipboard.

use zeta_urlcleaner::{ALL_SITES, LinkParts, Rules, is_tracking_with};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleRow {
    pub name: String,
    pub built_in: bool,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleGroupView {
    pub title: String,
    /// Rule key: `ALL_SITES` or a host.
    pub site: String,
    pub summary: String,
    pub rows: Vec<RuleRow>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PickerParam {
    pub name: String,
    pub value: String,
    /// The current rules already strip it.
    pub tracking: bool,
}

/// The link on the clipboard, split into its query parameters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkPicker {
    pub link: String,
    pub host: String,
    pub params: Vec<PickerParam>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CleanUrlView {
    pub auto_clean: bool,
    pub groups: Vec<RuleGroupView>,
    pub picker: Option<LinkPicker>,
}

/// A change made on the page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CleanUrlChange {
    AutoClean(bool),
    /// Clean the clipboard link; `strip` says which picker parameters go
    /// (empty when the picker shows no link: use the rules).
    CleanNow {
        link: String,
        strip: Vec<bool>,
    },
    AlwaysStrip {
        host: String,
        name: String,
    },
    SetRule {
        site: String,
        name: String,
        on: bool,
    },
    DeleteRule {
        site: String,
        name: String,
    },
    /// Text typed in the add box: `name` or `site|name`.
    AddRule(String),
}

pub fn rule_groups(rules: &Rules) -> Vec<RuleGroupView> {
    rules
        .groups()
        .into_iter()
        .map(|group| {
            let on = group.entries.iter().filter(|entry| entry.enabled).count();
            RuleGroupView {
                title: if group.site == ALL_SITES {
                    "Everywhere".into()
                } else {
                    group.site.clone()
                },
                summary: format!("{on} of {} on", group.entries.len()),
                rows: group
                    .entries
                    .into_iter()
                    .map(|entry| RuleRow {
                        name: entry.name,
                        built_in: entry.built_in,
                        enabled: entry.enabled,
                    })
                    .collect(),
                site: group.site,
            }
        })
        .collect()
}

/// `None` unless `text` is a web link with query parameters.
pub fn link_picker(text: &str, rules: &Rules) -> Option<LinkPicker> {
    let parts = LinkParts::parse(text)?;
    if parts.params.is_empty() {
        return None;
    }
    Some(LinkPicker {
        link: parts.text(),
        params: parts
            .params
            .iter()
            .map(|param| PickerParam {
                name: param.name.clone(),
                value: param.value().to_string(),
                tracking: is_tracking_with(&param.name, &parts.host, rules),
            })
            .collect(),
        host: parts.host,
    })
}

/// The link without the parameters marked in `strip`; `None` when nothing goes.
pub fn strip_chosen(text: &str, strip: &[bool]) -> Option<String> {
    let mut parts = LinkParts::parse(text)?;
    let before = parts.params.len();
    let mut position = 0;
    parts.params.retain(|_| {
        let keep = !strip.get(position).copied().unwrap_or(false);
        position += 1;
        keep
    });
    (parts.params.len() != before).then(|| parts.text())
}

#[cfg(test)]
mod tests {
    use super::*;
    use zeta_urlcleaner::parse_rule_token;

    #[test]
    fn rule_token_site_and_name() {
        assert_eq!(
            parse_rule_token("https://www.Example.com/page|Ref"),
            Some(("example.com".into(), "ref".into()))
        );
        assert_eq!(
            parse_rule_token("fbclid"),
            Some((ALL_SITES.into(), "fbclid".into()))
        );
        assert_eq!(
            parse_rule_token("|si"),
            Some((ALL_SITES.into(), "si".into()))
        );
        assert_eq!(parse_rule_token("example.com|"), None);
        assert_eq!(parse_rule_token("a=b"), None);
    }

    #[test]
    fn builtin_rules_not_deletable() {
        let mut rules = Rules::default();
        assert!(!rules.remove_added(ALL_SITES, "fbclid"), "built-in");
        rules.add("example.com", "ref");

        let groups = rule_groups(&rules);
        assert_eq!(groups[0].title, "Everywhere");
        assert!(groups[0].rows.iter().all(|row| row.built_in));
        let mine = groups
            .iter()
            .find(|group| group.site == "example.com")
            .expect("the site with an added rule is listed");
        assert!(
            mine.rows
                .iter()
                .any(|row| row.name == "ref" && !row.built_in)
        );

        assert!(rules.remove_added("example.com", "ref"));
        assert!(rule_groups(&rules).iter().all(|g| g.site != "example.com"));
    }

    #[test]
    fn group_summary_counts_rules_that_are_on() {
        let mut rules = Rules::default();
        let total = rule_groups(&rules)[0].rows.len();
        rules.disable(ALL_SITES, "fbclid");
        assert_eq!(
            rule_groups(&rules)[0].summary,
            format!("{} of {total} on", total - 1)
        );
    }

    #[test]
    fn picker_lists_query_parameters() {
        let picker = link_picker(
            "https://shop.example.com/item?id=5&utm_source=x&fbclid=y#top",
            &Rules::default(),
        )
        .expect("a link with parameters");
        assert_eq!(picker.host, "shop.example.com");
        let names: Vec<_> = picker.params.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["id", "utm_source", "fbclid"]);
        let tracking: Vec<_> = picker.params.iter().map(|p| p.tracking).collect();
        assert_eq!(tracking, [false, true, true]);
        assert_eq!(picker.params[0].value, "5");

        assert!(link_picker("just some text", &Rules::default()).is_none());
        assert!(link_picker("https://example.com/plain", &Rules::default()).is_none());
    }

    #[test]
    fn picker_removes_the_chosen_parameters() {
        let text = "https://shop.example.com/item?id=5&utm_source=x&fbclid=y#top";
        assert_eq!(
            strip_chosen(text, &[false, true, false]).as_deref(),
            Some("https://shop.example.com/item?id=5&fbclid=y#top")
        );
        assert_eq!(
            strip_chosen(text, &[false, false, false]),
            None,
            "no change"
        );
    }
}
