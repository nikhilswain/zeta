// SPDX-License-Identifier: GPL-3.0-or-later
//! What the command bar answers by itself, without opening anything: sums,
//! unit conversions and emoji.

pub mod calc;
pub mod emoji;
pub mod units;

/// A result shown at the top of the bar.
#[derive(Debug, Clone, PartialEq)]
pub struct Answer {
    /// What Enter copies: plain digits, no grouping.
    pub value: String,
    /// What the row shows.
    pub shown: String,
    pub kind: &'static str,
}

/// A conversion like "10 km to mi", or a sum like "12 * (3 + 4)".
pub fn answer(query: &str) -> Option<Answer> {
    if let Some(c) = units::convert(query) {
        return Some(Answer {
            value: calc::number(c.value, 8, false),
            shown: format!("{} {}", calc::number(c.value, 8, true), c.unit),
            kind: "Conversion",
        });
    }
    let value = calc::answer(query)?;
    Some(Answer {
        value: calc::number(value, 10, false),
        shown: calc::number(value, 10, true),
        kind: "Calculator",
    })
}

/// A web search for `query` in the default browser.
pub fn web_search(query: &str) -> String {
    let mut out = String::from("https://www.google.com/search?q=");
    for byte in query.trim().bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_sums_and_conversions() {
        let sum = answer("1200 * 3").unwrap();
        assert_eq!((sum.value.as_str(), sum.shown.as_str()), ("3600", "3,600"));
        let km = answer("10 km to mi").unwrap();
        assert_eq!(km.shown, "6.2137119 mi");
        assert_eq!(km.kind, "Conversion");
        assert_eq!(answer("firefox"), None);
        assert_eq!(answer("42"), None);
    }

    #[test]
    fn web_search_encodes_the_query() {
        assert_eq!(
            web_search(" rust & slint? "),
            "https://www.google.com/search?q=rust+%26+slint%3F"
        );
        assert_eq!(
            web_search("café"),
            "https://www.google.com/search?q=caf%C3%A9"
        );
    }
}
