// SPDX-License-Identifier: GPL-3.0-or-later
//! The expanded note: its lines as rows, and what Enter and Backspace do to
//! them. The row with the cursor is edited as typed; the others render.

use super::workspace::NoteLineView;
use zeta_workspace::links;
use zeta_workspace::markdown::{self, Line, Mark};
use zeta_workspace::notes::{Notebook, Pad};

/// The note with row `row` now reading `raw`. A line that names a task
/// keeps naming it when the typed text has lost the invisible marker.
pub fn edit(lines: &[Line], row: usize, raw: &str) -> Vec<Line> {
    let mut out = lines.to_vec();
    if let Some(line) = out.get_mut(row) {
        let key = links::key_of(&line.body);
        *line = markdown::parse_line(raw);
        if let Some(key) = key.filter(|_| links::key_of(raw).is_none()) {
            line.body.push_str(&links::marker(key));
        }
    }
    out
}

/// Enter on row `row`, which reads `raw`, with the cursor `cursor` bytes in:
/// the text after the cursor starts the next row, which continues a list.
/// Enter on an empty item ends the list instead. Returns the rows and the
/// row the cursor goes to.
pub fn split(lines: &[Line], row: usize, raw: &str, cursor: usize) -> (Vec<Line>, usize) {
    let mut out = lines.to_vec();
    if row >= out.len() {
        let last = out.len().saturating_sub(1);
        return (out, last);
    }
    let mut at = cursor.min(raw.len());
    while !raw.is_char_boundary(at) {
        at -= 1;
    }
    let (before, after) = raw.split_at(at);
    let current = markdown::parse_line(before);
    match markdown::next_after(&current) {
        Some(mut next) => {
            next.body.push_str(after);
            let next = markdown::parse_line(&markdown::raw(&next));
            out[row] = current;
            out.insert(row + 1, next);
            renumber(&mut out);
            (out, row + 1)
        }
        None => {
            out[row] = Line::new(Mark::Text, 0, after);
            renumber(&mut out);
            (out, row)
        }
    }
}

/// Backspace at the start of row `row`: a marked row loses its mark, a
/// plain one joins the row above. Returns the rows, the cursor's row and
/// its byte offset there.
pub fn merge(lines: &[Line], row: usize) -> (Vec<Line>, usize, usize) {
    let mut out = lines.to_vec();
    let Some(line) = out.get(row) else {
        return (out, row, 0);
    };
    if line.mark != Mark::Text || line.indent > 0 {
        out[row] = Line::new(Mark::Text, 0, &line.body);
        renumber(&mut out);
        return (out, row, 0);
    }
    if row == 0 {
        return (out, 0, 0);
    }
    let taken = out.remove(row);
    let above = markdown::raw(&out[row - 1]);
    let cursor = above.len();
    out[row - 1] = markdown::parse_line(&(above + &taken.body));
    renumber(&mut out);
    (out, row - 1, cursor)
}

/// Numbered rows that follow a numbered row at the same depth count on
/// from it; a run keeps its first number.
fn renumber(lines: &mut [Line]) {
    for i in 1..lines.len() {
        let (Mark::Number(prev), Mark::Number(n)) = (lines[i - 1].mark, lines[i].mark) else {
            continue;
        };
        if lines[i - 1].indent == lines[i].indent && n != prev.saturating_add(1) {
            let line = &lines[i];
            lines[i] = Line::new(
                Mark::Number(prev.saturating_add(1)),
                line.indent,
                &line.body,
            );
        }
    }
}

/// "edited 2m ago · 42 words".
pub fn meta(text: &str, changed: i64, now: i64) -> String {
    let words = zeta_workspace::notes::words(text);
    let count = match words {
        0 => "empty".to_string(),
        1 => "1 word".to_string(),
        n => format!("{n} words"),
    };
    format!("edited {} · {count}", super::workspace::ago(changed, now))
}

/// The expanded note as shown: one row per line, rendered and as typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditorView {
    pub id: u64,
    pub name: String,
    pub color: u8,
    pub meta: String,
    pub rows: Vec<(NoteLineView, String)>,
    /// The other notes, for the jump dots: (id, colour).
    pub others: Vec<(u64, u8)>,
}

impl EditorView {
    pub fn new(pad: &Pad, lines: &[Line], book: &Notebook, now: i64) -> Self {
        EditorView {
            id: pad.id,
            name: pad.name.clone(),
            color: pad.color,
            meta: meta(&pad.text, pad.changed, now),
            rows: lines.iter().map(row).collect(),
            others: book
                .pads
                .iter()
                .filter(|p| p.id != pad.id)
                .take(8)
                .map(|p| (p.id, p.color))
                .collect(),
        }
    }
}

/// A line rendered and as typed.
pub fn row(line: &Line) -> (NoteLineView, String) {
    (NoteLineView::new(line), markdown::raw(line))
}

#[cfg(test)]
mod tests {
    use super::*;
    use zeta_workspace::markdown::{lines, raw};

    fn texts(lines: &[Line]) -> Vec<String> {
        lines.iter().map(raw).collect()
    }

    #[test]
    fn split_continues_list() {
        let note = lines("- [ ] buy");
        let (out, focus) = split(&note, 0, "- [ ] buy", 9);
        assert_eq!(texts(&out), ["- [ ] buy", "- [ ] "]);
        assert_eq!(focus, 1);
    }

    #[test]
    fn split_mid_text() {
        let note = lines("hello world\nnext");
        let (out, focus) = split(&note, 0, "hello world", 5);
        assert_eq!(texts(&out), ["hello", " world", "next"]);
        assert_eq!(focus, 1);
        let (out, _) = split(&lines("- milk eggs"), 0, "- milk eggs", 6);
        assert_eq!(texts(&out), ["- milk", "-  eggs"]);
    }

    #[test]
    fn enter_on_empty_item_ends_list() {
        let note = lines("- [ ] a\n- [ ] ");
        let (out, focus) = split(&note, 1, "- [ ] ", 6);
        assert_eq!(texts(&out), ["- [ ] a", ""]);
        assert_eq!(out[1].mark, Mark::Text);
        assert_eq!(focus, 1);
    }

    #[test]
    fn merge_joins_into_previous() {
        let note = lines("first\nsecond");
        let (out, focus, cursor) = merge(&note, 1);
        assert_eq!(texts(&out), ["firstsecond"]);
        assert_eq!((focus, cursor), (0, 5));
        // A marked line loses its mark first.
        let (out, focus, cursor) = merge(&lines("a\n- [ ] b"), 1);
        assert_eq!(texts(&out), ["a", "b"]);
        assert_eq!((focus, cursor), (1, 0));
        // Nothing before the first line.
        let (out, focus, cursor) = merge(&lines("only"), 0);
        assert_eq!(texts(&out), ["only"]);
        assert_eq!((focus, cursor), (0, 0));
    }

    #[test]
    fn numbered_renumbers() {
        let note = lines("1. a\n2. b\n3. c");
        let (out, focus) = split(&note, 0, "1. a", 4);
        assert_eq!(texts(&out), ["1. a", "2. ", "3. b", "4. c"]);
        assert_eq!(focus, 1);
        let (out, _, _) = merge(&lines("1. a\n2. b\n3. c"), 1);
        assert_eq!(
            texts(&out),
            ["1. a", "b", "3. c"],
            "a run keeps its first number"
        );
    }

    #[test]
    fn edits_keep_a_task_marker() {
        let marked = format!("- [ ] call mom tmrw{}", links::marker(7));
        let note = lines(&marked);
        let out = edit(&note, 0, "- [ ] call mom tmrw 5pm");
        assert_eq!(links::key_of(&out[0].body), Some(7));
        assert_eq!(links::strip(&raw(&out[0])), "- [ ] call mom tmrw 5pm");
    }

    #[test]
    fn edits_keep_the_rest() {
        let note = lines("a\nb");
        let out = edit(&note, 1, "- b");
        assert_eq!(texts(&out), ["a", "- b"]);
        assert_eq!(
            edit(&note, 9, "x"),
            note,
            "a row past the end changes nothing"
        );
    }

    #[test]
    fn meta_says_when_and_how_long() {
        assert_eq!(
            meta("two words", 1_000, 1_000 + 120),
            "edited 2m ago · 2 words"
        );
        assert_eq!(meta("", 1_000, 1_000), "edited just now · empty");
        assert_eq!(meta("one", 0, 30), "edited just now · 1 word");
    }
}
