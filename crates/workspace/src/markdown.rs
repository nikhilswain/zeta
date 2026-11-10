// SPDX-License-Identifier: GPL-3.0-or-later
//! A note's text as lines with marks: bullets, checkboxes, numbers, quotes
//! and headings. Each line keeps its marks exactly as typed so the text
//! round-trips.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Text,
    Bullet,
    Check(bool),
    Number(u32),
    Quote,
    Heading(u8),
}

impl Mark {
    fn same_kind(self, other: Mark) -> bool {
        std::mem::discriminant(&self) == std::mem::discriminant(&other)
            && !matches!((self, other), (Mark::Heading(a), Mark::Heading(b)) if a != b)
    }

    pub fn is_list(self) -> bool {
        matches!(self, Mark::Bullet | Mark::Check(_) | Mark::Number(_))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub mark: Mark,
    /// Steps of two spaces in.
    pub indent: u8,
    pub body: String,
    /// The indent and mark exactly as typed.
    lead: String,
}

impl Line {
    pub fn new(mark: Mark, indent: u8, body: &str) -> Self {
        Self {
            mark,
            indent,
            body: body.to_string(),
            lead: lead_for(mark, indent, '-'),
        }
    }

    /// Tick or untick a checkbox line.
    pub fn set_checked(&mut self, done: bool) {
        if let Mark::Check(_) = self.mark {
            self.mark = Mark::Check(done);
            let bullet = self.bullet();
            self.lead = lead_for(self.mark, self.indent, bullet);
        }
    }

    fn bullet(&self) -> char {
        if self.lead.trim_start().starts_with('*') {
            '*'
        } else {
            '-'
        }
    }
}

fn lead_for(mark: Mark, indent: u8, bullet: char) -> String {
    let pad = "  ".repeat(usize::from(indent));
    match mark {
        Mark::Text => pad,
        Mark::Bullet => format!("{pad}{bullet} "),
        Mark::Check(done) => format!("{pad}{bullet} [{}] ", if done { 'x' } else { ' ' }),
        Mark::Number(n) => format!("{pad}{n}. "),
        Mark::Quote => format!("{pad}> "),
        Mark::Heading(level) => format!("{pad}{} ", "#".repeat(usize::from(level))),
    }
}

pub fn parse_line(raw: &str) -> Line {
    let spaces = raw.len() - raw.trim_start_matches(' ').len();
    let indent = u8::try_from(spaces / 2).unwrap_or(u8::MAX);
    let rest = &raw[spaces..];
    let found = |mark: Mark, len: usize| -> Line {
        let len = spaces + len.min(rest.len());
        Line {
            mark,
            indent,
            body: raw[len..].to_string(),
            lead: raw[..len].to_string(),
        }
    };
    for bullet in ["- ", "* "] {
        if let Some(after) = rest.strip_prefix(bullet) {
            for (box_, done) in [("[ ]", false), ("[x]", true), ("[X]", true)] {
                if let Some(tail) = after.strip_prefix(box_)
                    && (tail.is_empty() || tail.starts_with(' '))
                {
                    let len = 2 + 3 + usize::from(!tail.is_empty());
                    return found(Mark::Check(done), len);
                }
            }
            return found(Mark::Bullet, 2);
        }
    }
    let digits = rest.chars().take_while(char::is_ascii_digit).count();
    if digits > 0
        && digits < 10
        && rest[digits..].starts_with(". ")
        && let Ok(n) = rest[..digits].parse::<u32>()
    {
        return found(Mark::Number(n), digits + 2);
    }
    if let Some(after) = rest.strip_prefix('>') {
        return found(Mark::Quote, 1 + usize::from(after.starts_with(' ')));
    }
    for level in [2u8, 1] {
        let hashes = "#".repeat(usize::from(level)) + " ";
        if rest.starts_with(&hashes) {
            return found(Mark::Heading(level), hashes.len());
        }
    }
    Line {
        mark: Mark::Text,
        indent: 0,
        body: raw.to_string(),
        lead: String::new(),
    }
}

/// The line as typed.
pub fn raw(line: &Line) -> String {
    format!("{}{}", line.lead, line.body)
}

pub fn lines(text: &str) -> Vec<Line> {
    text.replace("\r\n", "\n")
        .split('\n')
        .map(parse_line)
        .collect()
}

pub fn join(lines: &[Line]) -> String {
    lines.iter().map(raw).collect::<Vec<_>>().join("\n")
}

/// The line Enter starts after `line`, or `None` when `line` is an empty
/// item, which ends its list instead.
pub fn next_after(line: &Line) -> Option<Line> {
    let empty = line.body.trim().is_empty();
    let bullet = line.bullet();
    let mark = match line.mark {
        Mark::Bullet | Mark::Check(_) | Mark::Number(_) | Mark::Quote if empty => return None,
        Mark::Bullet => Mark::Bullet,
        Mark::Check(_) => Mark::Check(false),
        Mark::Number(n) => Mark::Number(n.saturating_add(1)),
        Mark::Quote => Mark::Quote,
        Mark::Text | Mark::Heading(_) => return Some(Line::new(Mark::Text, 0, "")),
    };
    Some(Line {
        mark,
        indent: line.indent,
        body: String::new(),
        lead: lead_for(mark, line.indent, bullet),
    })
}

/// Give a line `mark`, or take its mark away if it already has that kind.
pub fn toggle_mark(line: &mut Line, mark: Mark) {
    let bullet = line.bullet();
    line.mark = if line.mark.same_kind(mark) {
        Mark::Text
    } else {
        mark
    };
    line.lead = lead_for(line.mark, line.indent, bullet);
}

/// A line's text as markdown for Slint's `StyledText`: bold, italic and
/// struck text stay, anything else that is markup is escaped, and web
/// addresses become links.
pub fn inline(body: &str) -> String {
    let body = crate::links::strip(body);
    let mut out = String::with_capacity(body.len() + 8);
    let mut rest = body.as_str();
    while !rest.is_empty() {
        let at = ["https://", "http://"]
            .iter()
            .filter_map(|scheme| rest.find(scheme))
            .min();
        match at {
            Some(at) => {
                escape(&rest[..at], &mut out);
                let end = rest[at..]
                    .find(char::is_whitespace)
                    .map_or(rest.len(), |e| at + e);
                let url = &rest[at..end];
                out.push('[');
                for c in url.chars() {
                    if matches!(
                        c,
                        '[' | ']' | '\\' | '*' | '_' | '~' | '<' | '>' | '&' | '`'
                    ) {
                        out.push('\\');
                    }
                    out.push(c);
                }
                out.push_str("](");
                out.push_str(&url.replace('(', "%28").replace(')', "%29"));
                out.push(')');
                rest = &rest[end..];
            }
            None => {
                escape(rest, &mut out);
                rest = "";
            }
        }
    }
    out
}

fn escape(text: &str, out: &mut String) {
    for c in text.chars() {
        match c {
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '&' => out.push_str("&amp;"),
            '*' | '~' => out.push(c),
            c if c.is_ascii_punctuation()
                && !matches!(
                    c,
                    ',' | ':' | ';' | '\'' | '"' | '?' | '/' | '%' | '=' | '@' | '$'
                ) =>
            {
                out.push('\\');
                out.push(c);
            }
            c => out.push(c),
        }
    }
}

/// The first `max` lines with something on them, for a tile.
pub fn summary(text: &str, max: usize) -> Vec<Line> {
    lines(text)
        .into_iter()
        .filter(|line| !line.body.trim().is_empty() || line.mark.is_list())
        .take(max)
        .collect()
}

/// Checkboxes still open, and all of them.
pub fn checks(text: &str) -> (usize, usize) {
    lines(text)
        .iter()
        .fold((0, 0), |(open, all), line| match line.mark {
            Mark::Check(done) => (open + usize::from(!done), all + 1),
            _ => (open, all),
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mark(raw: &str) -> (Mark, u8, String) {
        let line = parse_line(raw);
        (line.mark, line.indent, line.body)
    }

    #[test]
    fn parses_each_mark() {
        assert_eq!(mark("- a"), (Mark::Bullet, 0, "a".into()));
        assert_eq!(mark("* a"), (Mark::Bullet, 0, "a".into()));
        assert_eq!(mark("- [ ] a"), (Mark::Check(false), 0, "a".into()));
        assert_eq!(mark("- [x] a"), (Mark::Check(true), 0, "a".into()));
        assert_eq!(mark("* [X] a"), (Mark::Check(true), 0, "a".into()));
        assert_eq!(mark("- [ ]"), (Mark::Check(false), 0, "".into()));
        assert_eq!(mark("3. a"), (Mark::Number(3), 0, "a".into()));
        assert_eq!(mark("> a"), (Mark::Quote, 0, "a".into()));
        assert_eq!(mark("# a"), (Mark::Heading(1), 0, "a".into()));
        assert_eq!(mark("## a"), (Mark::Heading(2), 0, "a".into()));
        assert_eq!(mark("  - a"), (Mark::Bullet, 1, "a".into()));
        assert_eq!(mark("plain -a"), (Mark::Text, 0, "plain -a".into()));
        assert_eq!(mark("#tag"), (Mark::Text, 0, "#tag".into()));
        assert_eq!(mark("3.5 kg"), (Mark::Text, 0, "3.5 kg".into()));
    }

    #[test]
    fn round_trip_keeps_text() {
        let text = "# Title\n\n- a\n* b\n- [ ] c\n- [X] d\n  1. e\n> f\nplain\n";
        assert_eq!(join(&lines(text)), text);
        assert_eq!(join(&lines("x\r\ny")), "x\ny");
        assert_eq!(join(&lines("")), "");
        let line = parse_line("  * [x] done");
        assert_eq!(raw(&line), "  * [x] done");
    }

    #[test]
    fn enter_continues_and_ends() {
        let next = next_after(&parse_line("- [x] buy")).unwrap();
        assert_eq!(raw(&next), "- [ ] ");
        assert_eq!(raw(&next_after(&parse_line("  * a")).unwrap()), "  * ");
        assert_eq!(raw(&next_after(&parse_line("9. a")).unwrap()), "10. ");
        assert_eq!(raw(&next_after(&parse_line("> a")).unwrap()), "> ");
        assert_eq!(raw(&next_after(&parse_line("# a")).unwrap()), "");
        assert_eq!(raw(&next_after(&parse_line("plain")).unwrap()), "");
        assert!(
            next_after(&parse_line("- [ ] ")).is_none(),
            "empty item ends the list"
        );
        assert!(next_after(&parse_line("- ")).is_none());
        assert!(next_after(&parse_line("2. ")).is_none());
        assert!(next_after(&parse_line("> ")).is_none());
    }

    #[test]
    fn toggle_mark_sets_and_clears() {
        let mut line = parse_line("buy milk");
        toggle_mark(&mut line, Mark::Check(false));
        assert_eq!(raw(&line), "- [ ] buy milk");
        toggle_mark(&mut line, Mark::Check(false));
        assert_eq!(raw(&line), "buy milk");
        toggle_mark(&mut line, Mark::Heading(1));
        assert_eq!(raw(&line), "# buy milk");
        toggle_mark(&mut line, Mark::Quote);
        assert_eq!(raw(&line), "> buy milk");
        let mut item = parse_line("  - a");
        toggle_mark(&mut item, Mark::Bullet);
        assert_eq!(raw(&item), "  a", "indent stays");
        let mut done = parse_line("- [x] a");
        toggle_mark(&mut done, Mark::Check(false));
        assert_eq!(raw(&done), "a", "a checked box is still a box");
    }

    #[test]
    fn inline_escapes_and_links() {
        let out = inline("a <b> [c] https://x.io/p?q=1");
        assert!(out.contains("&lt;b&gt;"), "{out}");
        assert!(out.contains("\\[c\\]"), "{out}");
        assert!(
            out.contains("[https://x.io/p?q=1](https://x.io/p?q=1)"),
            "{out}"
        );
        assert_eq!(
            inline("**bold** and *it* ~~gone~~"),
            "**bold** and *it* ~~gone~~"
        );
        assert_eq!(inline("1. not a list"), "1\\. not a list");
        assert_eq!(inline("#hash"), "\\#hash");
        assert_eq!(inline("a & b"), "a &amp; b");
    }

    #[test]
    fn checks_counts() {
        assert_eq!(checks("- [ ] a\n- [x] b\n  * [ ] c\nplain"), (2, 3));
        assert_eq!(checks(""), (0, 0));
    }

    #[test]
    fn summary_skips_blank_lines() {
        let lines = summary("\n\n# T\n\n- a\n- b\n- c", 3);
        let raws: Vec<String> = lines.iter().map(raw).collect();
        assert_eq!(raws, ["# T", "- a", "- b"]);
    }
}
