// SPDX-License-Identifier: GPL-3.0-or-later
//! Capture from anywhere: a hotkey opens the island on one add line. Plain
//! text becomes a task for today; `n ` adds a line to the last-used note.

use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Capture {
    Task(String),
    Note(String),
}

pub fn route(text: &str) -> Option<Capture> {
    let text = text.trim();
    if text == "n" {
        return None;
    }
    if let Some(line) = text.strip_prefix("n ") {
        let line = line.trim();
        return (!line.is_empty()).then(|| Capture::Note(line.to_string()));
    }
    (!text.is_empty()).then(|| Capture::Task(text.to_string()))
}

/// Save what was typed. True when something was kept.
pub fn save(dir: &Path, text: &str) -> bool {
    let Some(capture) = route(text) else {
        return false;
    };
    let now = crate::workspace::now();
    crate::workspace::with(dir, |ws| match capture {
        Capture::Task(text) => {
            let added = ws.tasks.add_on(&text, Some(now.today()), now).is_some();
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
            Some(Capture::Task("Call Ravi at 5pm".into()))
        );
        assert_eq!(
            route("notes later"),
            Some(Capture::Task("notes later".into()))
        );
        assert_eq!(route("n "), None);
        assert_eq!(route("   "), None);
    }
}
