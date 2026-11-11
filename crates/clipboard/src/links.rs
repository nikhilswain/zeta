// SPDX-License-Identifier: GPL-3.0-or-later
//! Copied text that is a web address, for the island's Clipboard tab.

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
}
