// SPDX-License-Identifier: GPL-3.0-or-later
//! Emoji by name or GitHub shortcode: "fire", "thumbs up", "+1".

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Found {
    pub emoji: &'static str,
    pub name: &'static str,
}

/// The best `limit` matches, in the usual emoji order among equals. An
/// empty query lists them from the start.
pub fn search(query: &str, limit: usize) -> Vec<Found> {
    let query = query.trim().trim_matches(':').to_lowercase();
    let words: Vec<&str> = query.split_whitespace().collect();
    let code = query.replace(' ', "_");
    let mut scored: Vec<(u8, usize, &'static emojis::Emoji)> = emojis::iter()
        .enumerate()
        .filter_map(|(i, e)| score(&query, &code, &words, e).map(|s| (s, i, e)))
        .collect();
    scored.sort_by_key(|&(s, i, _)| (s, i));
    scored
        .into_iter()
        .take(limit)
        .map(|(_, _, e)| Found {
            emoji: e.as_str(),
            name: e.name(),
        })
        .collect()
}

fn score(query: &str, code: &str, words: &[&str], e: &emojis::Emoji) -> Option<u8> {
    if words.is_empty() {
        return Some(0);
    }
    let name = e.name().to_lowercase();
    if name == query || e.shortcodes().any(|s| s == code) {
        return Some(0);
    }
    if name.starts_with(query) {
        return Some(1);
    }
    let parts: Vec<&str> = name.split(|c: char| !c.is_alphanumeric()).collect();
    if words.iter().all(|w| parts.iter().any(|p| p.starts_with(w))) {
        return Some(2);
    }
    if words.iter().all(|w| e.shortcodes().any(|s| s.contains(w))) {
        return Some(3);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn first(query: &str) -> &'static str {
        search(query, 1).first().map_or("", |f| f.emoji)
    }

    #[test]
    fn finds_by_name_and_shortcode() {
        assert_eq!(first("fire"), "\u{1f525}");
        assert_eq!(first(":fire:"), "\u{1f525}");
        assert_eq!(first("thumbs up"), "\u{1f44d}");
        assert_eq!(first("+1"), "\u{1f44d}");
        assert_eq!(first("tada"), "\u{1f389}");
        assert!(search("zzzzqq", 5).is_empty());
        assert_eq!(search("", 3).len(), 3);
        assert_eq!(first("cat"), "\u{1f431}");
    }
}
