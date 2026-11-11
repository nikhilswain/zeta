// SPDX-License-Identifier: GPL-3.0-or-later
//! Capture from anywhere: a hotkey opens the island on one add line. Each
//! line typed (Shift+Enter starts another) becomes a task for today; with
//! `n ` first, the lines go to the last-used note.

use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Capture {
    /// One task for each line.
    Tasks(Vec<String>),
    /// Every line, for the last-used note.
    Note(String),
}

pub fn route(text: &str) -> Option<Capture> {
    let text = text.trim();
    let lines = |text: &str| -> Vec<String> {
        text.lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(String::from)
            .collect()
    };
    if text == "n" {
        return None;
    }
    if let Some(rest) = text.strip_prefix("n ").or_else(|| text.strip_prefix("n\n")) {
        let kept = lines(rest);
        return (!kept.is_empty()).then(|| Capture::Note(kept.join("\n")));
    }
    let tasks = lines(text);
    (!tasks.is_empty()).then_some(Capture::Tasks(tasks))
}

/// Save what was typed. True when something was kept.
pub fn save(dir: &Path, text: &str) -> bool {
    let Some(capture) = route(text) else {
        return false;
    };
    let now = crate::workspace::now();
    crate::workspace::with(dir, |ws| match capture {
        Capture::Tasks(lines) => {
            let mut added = false;
            for line in &lines {
                added |= ws.tasks.add_on(line, Some(now.today()), now).is_some();
            }
            if added {
                ws.tasks_changed();
            }
            added
        }
        Capture::Note(line) => {
            let id = match ws.notes.selected().map(|p| p.id) {
                Some(id) => id,
                None => match ws
                    .notes
                    .add_from(zeta_workspace::notes::Template::Note, now.unix)
                {
                    Some(id) => id,
                    None => return false,
                },
            };
            let Some(pad) = ws.notes.get(id) else {
                return false;
            };
            let text = if pad.text.trim().is_empty() {
                line
            } else {
                format!("{}\n{line}", pad.text.trim_end_matches('\n'))
            };
            let kept = ws.notes.set_text(id, &text, now.unix);
            if kept {
                ws.notes_changed();
            }
            kept
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn n_goes_to_a_note() {
        assert_eq!(
            route("  n  buy milk "),
            Some(Capture::Note("buy milk".into()))
        );
        assert_eq!(
            route("Call Ravi at 5pm"),
            Some(Capture::Tasks(vec!["Call Ravi at 5pm".into()]))
        );
        assert_eq!(
            route("notes later"),
            Some(Capture::Tasks(vec!["notes later".into()]))
        );
        // Shift+Enter lines: a task each, or all of them for the note.
        assert_eq!(
            route("milk\n\n  eggs \n"),
            Some(Capture::Tasks(vec!["milk".into(), "eggs".into()]))
        );
        assert_eq!(
            route("n first\nsecond"),
            Some(Capture::Note("first\nsecond".into()))
        );
        assert_eq!(route("n\nonly"), Some(Capture::Note("only".into())));
        assert_eq!(route("n "), None);
        assert_eq!(route("   "), None);
    }
}
