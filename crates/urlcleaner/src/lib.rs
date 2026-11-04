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

/// A cleaned link and what was taken out of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cleaned {
    pub url: String,
    pub removed: Vec<String>,
}

/// Clean `text`. `None` means "not an http(s) link", which callers treat as
/// "leave the clipboard alone"; an unchanged link comes back with no removals.
pub fn clean(text: &str) -> Option<Cleaned> {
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
        if is_tracking(&name, &host) {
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

/// Whether `name` is a tracker on `host`.
pub fn is_tracking(name: &str, host: &str) -> bool {
    let name = name.to_ascii_lowercase();
    if name.starts_with("utm_") {
        return true;
    }
    if TRACKED.contains(&name.as_str()) {
        return true;
    }
    HOST_RULES
        .iter()
        .filter(|(key, _)| host_matches(host, key))
        .any(|(_, names)| names.contains(&name.as_str()))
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
    fn duplicate_names_are_reported_once() {
        assert_eq!(
            removed("https://example.com/?utm_source=a&utm_source=b"),
            ["utm_source"]
        );
    }
}
