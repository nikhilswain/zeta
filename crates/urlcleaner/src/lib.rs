// SPDX-License-Identifier: GPL-3.0-or-later
//! Remove tracking parameters from a link, ported from `URLCleaning.swift`.
//!
//! Deliberate choices that match upstream:
//! * only `http`/`https` links with a host are touched;
//! * the original text is sliced, never re-encoded, so escapes survive;
//! * the parameter *name* is percent-decoded and lowercased before matching,
//!   so `%75tm_source` is `utm_source`;
//! * `utm_*` is a prefix rule, not a list;
//! * one site's names only apply to that host and its subdomains (`si` is a
//!   tracker on YouTube, a real parameter elsewhere);
//! * a pair without `=` is a bare flag and its whole text is the name.

#![forbid(unsafe_code)]

/// Names tracked on every site. `utm_*` entries are covered by the prefix rule
/// and listed only so the UI can show them.
const TRACKED: &[&str] = &[
    "utm_source",
    "utm_medium",
    "utm_campaign",
    "utm_term",
    "utm_content",
    "utm_id",
    "utm_name",
    "utm_reader",
    "utm_viz_id",
    "utm_pubreferrer",
    "fbclid",
    "gclid",
    "dclid",
    "gbraid",
    "wbraid",
    "msclkid",
    "yclid",
    "mc_cid",
    "mc_eid",
    "igshid",
    "twclid",
    "ttclid",
    "li_fat_id",
    "mkt_tok",
    "_hsenc",
    "_hsmi",
    "__twitter_impression",
    "fb_action_ids",
    "fb_action_types",
    "fb_source",
    "mibextid",
];

/// Names that only make sense on one host (and its subdomains).
const HOST_RULES: &[(&str, &[&str])] = &[
    ("youtube.com", &["si", "pp", "feature", "kw"]),
    ("youtu.be", &["si", "pp", "feature", "kw"]),
    (
        "twitter.com",
        &["s", "t", "cn", "src", "refsrc", "ref_src", "ref_url"],
    ),
    (
        "x.com",
        &["s", "t", "cn", "src", "refsrc", "ref_src", "ref_url"],
    ),
    ("instagram.com", &["igsh"]),
    ("spotify.com", &["si"]),
    (
        "reddit.com",
        &[
            "correlation_id",
            "ref_campaign",
            "ref_source",
            "rdt",
            "share_id",
            "_branch_match_id",
            "$deep_link",
            "$3p",
            "$original_url",
        ],
    ),
    (
        "tiktok.com",
        &[
            "u_code",
            "preview_pb",
            "_d",
            "_t",
            "_r",
            "timestamp",
            "user_id",
            "share_app_name",
            "share_iid",
        ],
    ),
];

/// The key global rules are stored under, so a token reads `|name` for a name
/// that applies everywhere and `youtube.com|si` for one site.
pub const ALL_SITES: &str = "";

/// Matches every `utm_` name at once, so it can be switched off as one row.
pub const UTM_WILDCARD: &str = "utm_*";

/// What the user changed about the built-in tables: names they added and
/// built-in names they switched off, keyed by host (`ALL_SITES` for global).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Rules {
    pub added: std::collections::BTreeMap<String, std::collections::BTreeSet<String>>,
    pub disabled: std::collections::BTreeMap<String, std::collections::BTreeSet<String>>,
}

impl Rules {
    pub fn add(&mut self, site: &str, name: &str) -> bool {
        insert(&mut self.added, site, name)
    }

    pub fn disable(&mut self, site: &str, name: &str) -> bool {
        insert(&mut self.disabled, site, name)
    }

    /// Delete a name the user added. Built-in names are never in `added`, so
    /// they cannot be deleted, only disabled.
    pub fn remove_added(&mut self, site: &str, name: &str) -> bool {
        remove(&mut self.added, site, name)
    }

    /// Re-enable a built-in name (removes it from `disabled`).
    pub fn enable(&mut self, site: &str, name: &str) -> bool {
        remove(&mut self.disabled, site, name)
    }

    pub fn is_empty(&self) -> bool {
        self.added.is_empty() && self.disabled.is_empty()
    }

    /// The three stored strings, in upstream's format: global names are
    /// comma-separated, everything else is `host|name` tokens.
    pub fn from_settings(global: &str, sites: &str, disabled: &str) -> Self {
        let mut rules = Self::default();
        for name in global.split(',') {
            if let Some(name) = parameter_name(name) {
                rules.add(ALL_SITES, &name);
            }
        }
        for (site, name) in tokens(sites) {
            rules.add(&site, &name);
        }
        for (site, name) in tokens(disabled) {
            rules.disable(&site, &name);
        }
        rules
    }

    pub fn to_settings(&self) -> (String, String, String) {
        let mut global: Vec<&str> = self
            .added
            .get(ALL_SITES)
            .into_iter()
            .flatten()
            .map(String::as_str)
            .collect();
        global.sort_unstable();

        let mut sites = Vec::new();
        for (site, names) in &self.added {
            if site == ALL_SITES {
                continue;
            }
            sites.extend(names.iter().map(|name| format!("{site}|{name}")));
        }
        sites.sort();

        let mut disabled = Vec::new();
        for (site, names) in &self.disabled {
            disabled.extend(names.iter().map(|name| format!("{site}|{name}")));
        }
        disabled.sort();

        (global.join(", "), sites.join(","), disabled.join(","))
    }

    /// Rows the settings page would show, global first, then sites by name.
    pub fn groups(&self) -> Vec<RuleGroup> {
        let mut sites: std::collections::BTreeSet<&str> = self
            .added
            .keys()
            .chain(self.disabled.keys())
            .filter(|site| site.as_str() != ALL_SITES)
            .map(String::as_str)
            .collect();
        for (key, _) in HOST_RULES {
            sites.insert(key);
        }

        let mut groups = vec![group_for(ALL_SITES, &self.added, &self.disabled)];
        groups.extend(
            sites
                .into_iter()
                .map(|site| group_for(site, &self.added, &self.disabled)),
        );
        groups
    }
}

/// One site's rules, as the settings page shows them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleGroup {
    pub site: String,
    pub entries: Vec<RuleEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleEntry {
    pub name: String,
    pub built_in: bool,
    pub enabled: bool,
}

fn group_for(
    site: &str,
    added: &std::collections::BTreeMap<String, std::collections::BTreeSet<String>>,
    disabled: &std::collections::BTreeMap<String, std::collections::BTreeSet<String>>,
) -> RuleGroup {
    // The utm_* names ride on one wildcard row, so they are not repeated here.
    let built_in: Vec<String> = if site == ALL_SITES {
        std::iter::once(UTM_WILDCARD.to_string())
            .chain(
                TRACKED
                    .iter()
                    .filter(|name| !name.starts_with("utm_"))
                    .map(|name| (*name).to_string()),
            )
            .collect()
    } else {
        built_in_names(site)
            .iter()
            .map(|name| (*name).to_string())
            .collect()
    };

    let off = disabled.get(site);
    let mut entries: Vec<RuleEntry> = built_in
        .into_iter()
        .map(|name| RuleEntry {
            enabled: !off.is_some_and(|off| off.contains(&name)),
            name,
            built_in: true,
        })
        .collect();
    if let Some(names) = added.get(site) {
        entries.extend(names.iter().map(|name| RuleEntry {
            name: name.clone(),
            built_in: false,
            enabled: true,
        }));
    }
    entries.sort_by(|a, b| a.name.cmp(&b.name));
    RuleGroup {
        site: site.to_string(),
        entries,
    }
}

/// Built-in names for a site key, and the global list.
fn built_in_names(site: &str) -> &'static [&'static str] {
    HOST_RULES
        .iter()
        .find(|(key, _)| *key == site)
        .map_or(&[], |(_, names)| names)
}

fn insert(
    map: &mut std::collections::BTreeMap<String, std::collections::BTreeSet<String>>,
    site: &str,
    name: &str,
) -> bool {
    let site = site.trim().to_ascii_lowercase();
    let name = name.trim().to_ascii_lowercase();
    if name.is_empty() || name.contains(['|', ',', '&', '=']) {
        return false;
    }
    let site = site_key(&site).unwrap_or(site);
    map.entry(site).or_default().insert(name)
}

fn remove(
    map: &mut std::collections::BTreeMap<String, std::collections::BTreeSet<String>>,
    site: &str,
    name: &str,
) -> bool {
    let site = site.trim().to_ascii_lowercase();
    let site = site_key(&site).unwrap_or(site);
    let removed = map
        .get_mut(&site)
        .is_some_and(|names| names.remove(name.trim().to_ascii_lowercase().as_str()));
    // An emptied site would otherwise linger as a group with no rules.
    if map.get(&site).is_some_and(|names| names.is_empty()) {
        map.remove(&site);
    }
    removed
}

/// A rule typed by the user: `name` (everywhere) or `host|name`; an empty host
/// (`|utm_*`) also means everywhere.
pub fn parse_rule_token(token: &str) -> Option<(String, String)> {
    match token.split_once('|') {
        Some((host, name)) => {
            let name = parameter_name(name)?;
            // An empty host (`|utm_*`) means "everywhere".
            let site = if host.trim().is_empty() {
                ALL_SITES.to_string()
            } else {
                site_key(host)?
            };
            Some((site, name))
        }
        None => Some((ALL_SITES.to_string(), parameter_name(token)?)),
    }
}

/// `host|name` tokens; a token without `|` is a global name.
fn tokens(stored: &str) -> Vec<(String, String)> {
    stored
        .split(',')
        .filter_map(|token| {
            let token = token.trim();
            if token.is_empty() {
                return None;
            }
            match token.split_once('|') {
                Some((site, name)) => {
                    let site = site.trim().to_ascii_lowercase();
                    let site = site_key(&site).unwrap_or(site);
                    parameter_name(name).map(|name| (site, name))
                }
                None => parameter_name(token).map(|name| (ALL_SITES.to_string(), name)),
            }
        })
        .collect()
}

/// Accepts a host, a `www.` host or a whole link and returns the rule key.
pub fn site_key(text: &str) -> Option<String> {
    let mut value = text.trim().to_ascii_lowercase();
    if let Some((_, rest)) = value.split_once("://") {
        value = rest.to_string();
    }
    if let Some(end) = value.find(['/', '?', '#']) {
        value.truncate(end);
    }
    if let Some(index) = value.rfind('@') {
        value = value[index + 1..].to_string();
    }
    let search_from = if value.starts_with('[') {
        value.find(']').map_or(0, |index| index + 1)
    } else {
        0
    };
    if let Some(offset) = value[search_from..].find(':') {
        value.truncate(search_from + offset);
    }
    if let Some(stripped) = value.strip_prefix("www.") {
        value = stripped.to_string();
    }
    if value.contains('.') && !value.starts_with('.') && !value.ends_with('.') {
        Some(value)
    } else {
        None
    }
}

/// A single parameter name, or `None` when the text cannot be one.
pub fn parameter_name(text: &str) -> Option<String> {
    let value = text.trim().to_ascii_lowercase();
    if value.is_empty() || value.contains(['|', ',', '&', '=', ' ']) {
        return None;
    }
    Some(value)
}

/// One `name=value` pair of a link, as written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Param {
    pub raw: String,
    pub name: String,
}

impl Param {
    /// The value after `=`, or empty for a bare flag.
    pub fn value(&self) -> &str {
        self.raw.split_once('=').map_or("", |(_, value)| value)
    }
}

/// A link split into the parts the per-link picker shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkParts {
    /// Everything before `?`, verbatim.
    pub prefix: String,
    pub host: String,
    pub params: Vec<Param>,
    /// From `#` to the end, verbatim.
    pub fragment: String,
}

impl LinkParts {
    pub fn parse(text: &str) -> Option<Self> {
        let trimmed = text.trim();
        if trimmed.is_empty() || trimmed.chars().any(char::is_whitespace) {
            return None;
        }
        let (scheme, rest) = trimmed.split_once("://")?;
        if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
            return None;
        }
        let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let host = host_of(&rest[..authority_end])?;

        let fragment_start = trimmed.find('#').unwrap_or(trimmed.len());
        let fragment = trimmed[fragment_start..].to_string();
        let before_fragment = &trimmed[..fragment_start];

        let Some(query_start) = before_fragment.find('?') else {
            return Some(Self {
                prefix: before_fragment.to_string(),
                host,
                params: Vec::new(),
                fragment,
            });
        };

        let params = before_fragment[query_start + 1..]
            .split('&')
            .filter(|pair| !pair.is_empty())
            .map(|pair| Param {
                raw: pair.to_string(),
                name: decoded_name(pair),
            })
            .collect();

        Some(Self {
            prefix: trimmed[..query_start].to_string(),
            host,
            params,
            fragment,
        })
    }

    /// The link without one parameter, in the original order.
    pub fn without(&self, index: usize) -> String {
        let kept: Vec<&str> = self
            .params
            .iter()
            .enumerate()
            .filter(|(position, _)| *position != index)
            .map(|(_, param)| param.raw.as_str())
            .collect();
        rebuild(&self.prefix, &kept, &self.fragment)
    }

    /// The link as written.
    pub fn text(&self) -> String {
        let kept: Vec<&str> = self.params.iter().map(|param| param.raw.as_str()).collect();
        rebuild(&self.prefix, &kept, &self.fragment)
    }
}

fn rebuild(prefix: &str, kept: &[&str], fragment: &str) -> String {
    let mut url = String::from(prefix);
    if !kept.is_empty() {
        url.push('?');
        url.push_str(&kept.join("&"));
    }
    url.push_str(fragment);
    url
}

/// A cleaned link and what was taken out of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cleaned {
    pub url: String,
    pub removed: Vec<String>,
}

/// Clean `text`. `None` means "not an http(s) link", which callers treat as
/// "leave the clipboard alone"; an unchanged link comes back with no removals.
pub fn clean(text: &str) -> Option<Cleaned> {
    clean_with(text, &Rules::default())
}

/// Clean using the user's rules on top of the built-in tables.
pub fn clean_with(text: &str, rules: &Rules) -> Option<Cleaned> {
    let trimmed = text.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_whitespace) {
        return None;
    }

    let (scheme, rest) = trimmed.split_once("://")?;
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return None;
    }
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let host = host_of(&rest[..authority_end])?;

    // The fragment is kept verbatim, including its `#`.
    let fragment_start = trimmed.find('#').unwrap_or(trimmed.len());
    let before_fragment = &trimmed[..fragment_start];
    let fragment = &trimmed[fragment_start..];

    let Some(query_start) = before_fragment.find('?') else {
        return Some(Cleaned {
            url: trimmed.to_string(),
            removed: Vec::new(),
        });
    };

    let prefix = &trimmed[..query_start];
    let query = &trimmed[query_start + 1..fragment_start];
    let mut removed: Vec<String> = Vec::new();
    let mut kept: Vec<&str> = Vec::new();

    for pair in query.split('&') {
        let name = decoded_name(pair);
        if is_tracking_with(&name, &host, rules) {
            if !removed.iter().any(|seen| seen == &name) {
                removed.push(name);
            }
        } else {
            kept.push(pair);
        }
    }

    if removed.is_empty() {
        return Some(Cleaned {
            url: trimmed.to_string(),
            removed,
        });
    }

    let mut url = String::from(prefix);
    if !kept.is_empty() {
        url.push('?');
        url.push_str(&kept.join("&"));
    }
    url.push_str(fragment);
    Some(Cleaned { url, removed })
}

/// Whether `name` is a tracker on `host` with no user rules.
pub fn is_tracking(name: &str, host: &str) -> bool {
    is_tracking_with(name, host, &Rules::default())
}

/// Whether `name` is a tracker on `host` once the user's rules are applied.
pub fn is_tracking_with(name: &str, host: &str, rules: &Rules) -> bool {
    let name = name.to_ascii_lowercase();
    let global_off = rules.disabled.get(ALL_SITES);
    let is_off = |site: &str| {
        rules
            .disabled
            .get(site)
            .is_some_and(|off| off.contains(&name))
    };

    // utm_* is one switchable rule, not a list.
    if name.starts_with("utm_") && !global_off.is_some_and(|off| off.contains(UTM_WILDCARD)) {
        return true;
    }
    // utm_ names are owned by the prefix rule alone, so switching that rule
    // off really switches all of them off.
    if !name.starts_with("utm_") && TRACKED.contains(&name.as_str()) && !is_off(ALL_SITES) {
        return true;
    }
    if rules
        .added
        .get(ALL_SITES)
        .is_some_and(|names| names.contains(&name) && !is_off(ALL_SITES))
    {
        return true;
    }
    HOST_RULES
        .iter()
        .filter(|(key, _)| host_matches(host, key))
        .any(|(key, names)| names.contains(&name.as_str()) && !is_off(key))
        || rules
            .added
            .iter()
            .filter(|(key, _)| key.as_str() != ALL_SITES && host_matches(host, key))
            .any(|(key, names)| names.contains(&name) && !is_off(key))
}

/// `host` is the key itself or a subdomain of it.
fn host_matches(host: &str, key: &str) -> bool {
    host == key
        || (host.len() > key.len() + 1
            && host.ends_with(key)
            && host.as_bytes()[host.len() - key.len() - 1] == b'.')
}

/// Bare host: userinfo and port removed, lowercased.
fn host_of(authority: &str) -> Option<String> {
    let after_login = match authority.rfind('@') {
        Some(index) => &authority[index + 1..],
        None => authority,
    };
    let search_from = if after_login.starts_with('[') {
        after_login.find(']').map_or(0, |index| index + 1)
    } else {
        0
    };
    let host = match after_login[search_from..].find(':') {
        Some(offset) => &after_login[..search_from + offset],
        None => after_login,
    };
    if host.is_empty() || host.chars().any(char::is_whitespace) {
        return None;
    }
    Some(host.to_ascii_lowercase())
}

/// The name half of one `name=value` pair, percent-decoded and lowercased.
/// A pair without `=` is a bare flag, so the whole pair is the name.
fn decoded_name(pair: &str) -> String {
    let raw = pair.split_once('=').map_or(pair, |(name, _)| name);
    let decoded = if raw.contains('%') {
        percent_decode(raw).unwrap_or_else(|| raw.to_string())
    } else {
        raw.to_string()
    };
    let decoded = decoded.trim();
    decoded.to_ascii_lowercase()
}

fn percent_decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'%' if index + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[index + 1..index + 3]).ok()?;
                out.push(u8::from_str_radix(hex, 16).ok()?);
                index += 3;
            }
            b'%' => return None,
            byte => {
                out.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8(out).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cleaned(url: &str) -> String {
        clean(url).expect("is a link").url
    }

    fn removed(url: &str) -> Vec<String> {
        clean(url).expect("is a link").removed
    }

    #[test]
    fn removes_global_trackers_and_keeps_the_rest() {
        assert_eq!(
            cleaned("https://example.com/page?utm_source=x&id=5&fbclid=abc"),
            "https://example.com/page?id=5"
        );
        assert_eq!(
            removed("https://example.com/?utm_source=x&id=5&fbclid=abc"),
            ["utm_source", "fbclid"]
        );
    }

    #[test]
    fn the_utm_prefix_is_a_rule_not_a_list() {
        assert_eq!(
            cleaned("https://example.com/?utm_whatever=1&q=2"),
            "https://example.com/?q=2"
        );
        assert_eq!(
            cleaned("https://example.com/?UTM_Source=1&q=2"),
            "https://example.com/?q=2"
        );
    }

    #[test]
    fn encoded_and_bare_names_are_matched() {
        assert_eq!(
            removed("https://example.com/?%75tm_source=x"),
            ["utm_source"]
        );
        assert_eq!(removed("https://example.com/?utm_source"), ["utm_source"]);
        assert_eq!(
            removed("https://example.com/?a=1&a=2"),
            Vec::<String>::new()
        );
    }

    #[test]
    fn site_rules_only_apply_to_that_host_and_its_subdomains() {
        assert_eq!(
            cleaned("https://www.youtube.com/watch?v=1&si=share&t=30"),
            "https://www.youtube.com/watch?v=1&t=30"
        );
        assert_eq!(
            cleaned("https://example.com/watch?v=1&si=share"),
            "https://example.com/watch?v=1&si=share"
        );
        assert_eq!(
            cleaned("https://x.com/post?t=1&keep=2"),
            "https://x.com/post?keep=2"
        );
        assert_eq!(
            cleaned("https://example.com/?mibextid=abc&id=1"),
            "https://example.com/?id=1"
        );
    }

    #[test]
    fn fragment_and_escapes_survive_untouched() {
        assert_eq!(
            cleaned("https://example.com/a%20b?utm_medium=x&q=%2F#frag%20ment"),
            "https://example.com/a%20b?q=%2F#frag%20ment"
        );
        assert_eq!(
            cleaned("https://example.com/?utm_source=x#only"),
            "https://example.com/#only"
        );
    }

    #[test]
    fn a_link_without_query_is_unchanged() {
        let link = "https://example.com/path";
        assert_eq!(cleaned(link), link);
        assert!(removed(link).is_empty());
    }

    #[test]
    fn non_links_are_rejected() {
        assert!(clean("not a link").is_none());
        assert!(clean("ftp://example.com/?utm_source=x").is_none());
        assert!(clean("https://exa mple.com/?utm_source=x").is_none());
        assert!(clean("").is_none());
        assert!(clean("file:///C:/?utm_source=x").is_none());
    }

    #[test]
    fn a_user_rule_can_add_a_name_everywhere() {
        let mut rules = Rules::default();
        assert!(rules.add(ALL_SITES, "utm"));
        assert_eq!(
            clean_with("https://www.google.com/?utm=x&zx=1", &rules)
                .unwrap()
                .url,
            "https://www.google.com/?zx=1"
        );
        // `utm` is a name, not the prefix: utm_source still goes by the prefix rule.
        assert_eq!(
            clean_with("https://example.com/?utm_source=x&utm=1", &rules)
                .unwrap()
                .removed,
            ["utm_source", "utm"]
        );
    }

    #[test]
    fn a_user_rule_can_disable_a_built_in_or_the_prefix() {
        let mut rules = Rules::default();
        assert!(rules.disable(ALL_SITES, UTM_WILDCARD));
        assert!(
            clean_with("https://x.com/?utm_source=1&q=2", &rules)
                .unwrap()
                .removed
                .is_empty()
        );

        let mut rules = Rules::default();
        assert!(rules.disable(ALL_SITES, "fbclid"));
        assert_eq!(
            clean_with("https://x.com/?fbclid=1&gclid=2", &rules)
                .unwrap()
                .removed,
            ["gclid"]
        );

        // Re-enabling puts it back.
        assert!(rules.enable(ALL_SITES, "fbclid"));
        assert_eq!(
            clean_with("https://x.com/?fbclid=1", &rules)
                .unwrap()
                .removed,
            ["fbclid"]
        );
    }

    #[test]
    fn site_rules_are_scoped_to_their_host() {
        let mut rules = Rules::default();
        assert!(rules.add("youtube.com", "v"));
        assert_eq!(
            clean_with("https://m.youtube.com/watch?v=abc&si=x", &rules)
                .unwrap()
                .url,
            "https://m.youtube.com/watch"
        );
        assert_eq!(
            clean_with("https://example.com/watch?v=abc", &rules)
                .unwrap()
                .url,
            "https://example.com/watch?v=abc"
        );
    }

    #[test]
    fn settings_round_trip_preserves_rules() {
        let mut rules = Rules::default();
        rules.add(ALL_SITES, "utm");
        rules.add("youtube.com", "v");
        rules.disable(ALL_SITES, "fbclid");
        rules.disable(ALL_SITES, UTM_WILDCARD);
        rules.add("www.x.com/path", "s");

        let (global, sites, disabled) = rules.to_settings();
        assert_eq!(global, "utm");
        assert!(sites.contains("youtube.com|v"));
        assert!(sites.contains("x.com|s"), "host normalised: {sites}");
        assert!(disabled.contains("|fbclid"));
        assert!(disabled.contains("|utm_*"));

        let restored = Rules::from_settings(&global, &sites, &disabled);
        assert_eq!(restored, rules);
    }

    #[test]
    fn rule_groups_show_built_ins_and_user_rows() {
        let mut rules = Rules::default();
        rules.add(ALL_SITES, "utm");
        rules.disable("youtube.com", "si");

        let groups = rules.groups();
        let global = groups.iter().find(|g| g.site.is_empty()).unwrap();
        assert!(
            global
                .entries
                .iter()
                .any(|e| e.name == "utm" && !e.built_in)
        );
        assert!(
            global
                .entries
                .iter()
                .any(|e| e.name == UTM_WILDCARD && e.enabled)
        );

        let youtube = groups.iter().find(|g| g.site == "youtube.com").unwrap();
        let si = youtube.entries.iter().find(|e| e.name == "si").unwrap();
        assert!(si.built_in && !si.enabled);
    }

    #[test]
    fn link_parts_expose_every_parameter() {
        let parts =
            LinkParts::parse("https://www.youtube.com/watch?v=abc&si=share&t=30#x").unwrap();
        assert_eq!(parts.host, "www.youtube.com");
        assert_eq!(parts.prefix, "https://www.youtube.com/watch");
        assert_eq!(
            parts
                .params
                .iter()
                .map(|p| p.name.as_str())
                .collect::<Vec<_>>(),
            ["v", "si", "t"]
        );
        assert_eq!(parts.params[0].value(), "abc");
        assert_eq!(parts.fragment, "#x");
        assert_eq!(
            parts.text(),
            "https://www.youtube.com/watch?v=abc&si=share&t=30#x"
        );
    }

    #[test]
    fn link_parts_drop_one_parameter_and_keep_the_rest() {
        let parts = LinkParts::parse("https://x.com/a?keep=1&s=2&t=3").unwrap();
        assert_eq!(parts.without(1), "https://x.com/a?keep=1&t=3");
        assert_eq!(parts.without(0), "https://x.com/a?s=2&t=3");
        assert_eq!(
            LinkParts::parse("https://x.com/a?only=1")
                .unwrap()
                .without(0),
            "https://x.com/a"
        );
    }

    #[test]
    fn link_parts_handle_links_without_a_query_or_a_scheme() {
        let plain = LinkParts::parse("https://example.com/path").unwrap();
        assert!(plain.params.is_empty());
        assert_eq!(plain.without(0), "https://example.com/path");
        assert_eq!(plain.text(), "https://example.com/path");

        assert!(LinkParts::parse("not a link").is_none());
        assert!(LinkParts::parse("ftp://example.com/?a=1").is_none());
    }

    #[test]
    fn duplicate_names_are_reported_once() {
        assert_eq!(
            removed("https://example.com/?utm_source=a&utm_source=b"),
            ["utm_source"]
        );
    }
}
