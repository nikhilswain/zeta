// SPDX-License-Identifier: GPL-3.0-or-later
//! Text and links dropped on the island, as lines in the Drops note.

/// A dropped text or link as one list line.
pub fn line(text: &str) -> String {
    let joined = text.split_whitespace().collect::<Vec<_>>().join(" ");
    format!("- {joined}")
}

/// A note's text with a dropped line added at the end.
pub fn append(note: &str, line: &str) -> String {
    let note = note.trim_end_matches('\n');
    if note.trim().is_empty() {
        line.to_string()
    } else {
        format!("{note}\n{line}")
    }
}

/// The page's `<title>`, tidied, from the start of its HTML.
pub fn page_title(html: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let open = lower.find("<title")?;
    let start = open + lower[open..].find('>')? + 1;
    let end = start + lower[start..].find("</title")?;
    let raw = html.get(start..end)?;
    let title = decode(raw).split_whitespace().collect::<Vec<_>>().join(" ");
    (!title.is_empty()).then(|| title.chars().take(120).collect())
}

fn decode(text: &str) -> String {
    text.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
        .replace("&nbsp;", " ")
}

/// The note's text with the line for `url` given its title, if the line is
/// still there untouched.
pub fn titled(note: &str, url: &str, title: &str) -> Option<String> {
    let bare = line(url);
    let mut found = false;
    let lines: Vec<String> = note
        .lines()
        .map(|l| {
            if !found && l == bare {
                found = true;
                format!("- {title} — {url}")
            } else {
                l.to_string()
            }
        })
        .collect();
    found.then(|| lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_get_their_titles() {
        let html = "<html><head><meta charset=utf-8>\n<TITLE data-x=1>\n  Rust &amp; Slint —\n docs </title></head>";
        assert_eq!(page_title(html).as_deref(), Some("Rust & Slint — docs"));
        assert_eq!(page_title("<title>  </title>"), None);
        assert_eq!(page_title("<p>no title</p>"), None);
        let url = "https://slint.dev/docs";
        let note = append(&append("", &line("some  dropped\ntext")), &line(url));
        assert_eq!(note, "- some dropped text\n- https://slint.dev/docs");
        assert_eq!(
            titled(&note, url, "Slint docs").as_deref(),
            Some("- some dropped text\n- Slint docs — https://slint.dev/docs")
        );
        assert_eq!(titled("- edited https://slint.dev/docs", url, "x"), None);
    }
}
