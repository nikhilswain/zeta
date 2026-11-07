// SPDX-License-Identifier: GPL-3.0-or-later
//! The links among what was copied, for the island's Links tab.

use crate::History;

/// One copied link, split for a two-part label ("github.com" + "/rust-lang/rust").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    pub url: String,
    /// Unix seconds of the newest copy.
    pub at: u64,
    /// The site, without "www.".
    pub host: String,
    /// Path and query; empty for a site's front page.
    pub rest: String,
}

/// Copied links, newest first, each once, at most `max`.
pub fn links(history: &History, max: usize) -> Vec<Link> {
    let mut out: Vec<Link> = Vec::new();
    for entry in history.iter().filter(|entry| entry.image.is_none()) {
        if out.len() >= max {
            break;
        }
        if let Some(link) = as_link(&entry.text, entry.at)
            && !out.iter().any(|seen| seen.url == link.url)
        {
            out.push(link);
        }
    }
    out
}

/// `text` as a link, when the whole of it is one web address.
pub fn as_link(text: &str, at: u64) -> Option<Link> {
    let url = text.trim();
    if url.len() > 2048 || url.chars().any(char::is_whitespace) {
        return None;
    }
    let lower = url.to_ascii_lowercase();
    let scheme = ["https://", "http://"]
        .into_iter()
        .find(|scheme| lower.starts_with(scheme))?;
    let after = &url[scheme.len()..];
    let split = after.find(['/', '?', '#']).unwrap_or(after.len());
    let (host, rest) = after.split_at(split);
    if host.is_empty() {
        return None;
    }
    let host = host
        .strip_prefix("www.")
        .or_else(|| host.strip_prefix("WWW."))
        .unwrap_or(host);
    Some(Link {
        url: url.to_string(),
        at,
        host: host.to_string(),
        rest: if rest == "/" {
            String::new()
        } else {
            rest.to_string()
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_whole_web_address_is_a_link() {
        let link = as_link("  https://www.github.com/rust-lang/rust?tab=readme \n", 9).unwrap();
        assert_eq!(link.url, "https://www.github.com/rust-lang/rust?tab=readme");
        assert_eq!(link.host, "github.com");
        assert_eq!(link.rest, "/rust-lang/rust?tab=readme");
        assert_eq!(link.at, 9);
        assert_eq!(as_link("http://example.com/", 0).unwrap().rest, "");
        assert_eq!(
            as_link("HTTPS://Example.com", 0).unwrap().host,
            "Example.com"
        );
        assert!(as_link("see https://example.com", 0).is_none());
        assert!(as_link("https://a.com\nhttps://b.com", 0).is_none());
        assert!(as_link("ftp://example.com", 0).is_none());
        assert!(as_link("https://", 0).is_none());
        assert!(as_link("example.com", 0).is_none());
    }

    #[test]
    fn links_are_newest_first_and_each_once() {
        let mut history = History::default();
        history.push("https://a.com/one", 1);
        history.push("hello there", 2);
        history.push("https://b.com", 3);
        history.push("https://a.com/one ", 4);
        history.push("https://c.com/x", 5);
        let urls: Vec<String> = links(&history, 10).into_iter().map(|l| l.url).collect();
        assert_eq!(
            urls,
            ["https://c.com/x", "https://a.com/one", "https://b.com"]
        );
        assert_eq!(links(&history, 2).len(), 2);
    }
}
