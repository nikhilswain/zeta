// SPDX-License-Identifier: GPL-3.0-or-later
//! Checkbox lines with a date in a note are tasks too: they show on Today
//! and in the Week, and a tick on either side ticks both. Each linked line
//! carries an invisible marker naming its task.

use std::collections::HashSet;

use crate::clock::Now;
use crate::markdown::{self, Mark};
use crate::notes::Notebook;
use crate::tasks::{LineLink, TaskList};
use crate::when;

/// Starts a line's marker; the task's id follows in invisible digits.
const MARK: char = '\u{2063}';
const DIGITS: [char; 4] = ['\u{200B}', '\u{200C}', '\u{200D}', '\u{2060}'];

/// The invisible marker naming task `key`.
pub fn marker(key: u64) -> String {
    let mut digits = Vec::new();
    let mut n = key;
    loop {
        digits.push(DIGITS[(n % 4) as usize]);
        n /= 4;
        if n == 0 {
            break;
        }
    }
    std::iter::once(MARK)
        .chain(digits.into_iter().rev())
        .collect()
}

/// The task a line's marker names.
pub fn key_of(text: &str) -> Option<u64> {
    let (_, after) = text.split_once(MARK)?;
    let mut key: u64 = 0;
    let mut any = false;
    for c in after.chars() {
        let Some(d) = DIGITS.iter().position(|x| *x == c) else {
            break;
        };
        key = key.checked_mul(4)?.checked_add(d as u64)?;
        any = true;
    }
    any.then_some(key)
}

/// The text without any markers.
pub fn strip(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_marker = false;
    for c in text.chars() {
        if c == MARK {
            in_marker = true;
        } else if !(in_marker && DIGITS.contains(&c)) {
            in_marker = false;
            out.push(c);
        }
    }
    out
}

/// Bring the notes' dated checkbox lines and their tasks together: new
/// dated lines become tasks, edited lines update theirs, a tick on either
/// side copies to the other, and tasks whose line is gone go. A line whose
/// task was deleted on its own stays as it is. True when anything changed.
pub fn sync(book: &mut Notebook, tasks: &mut TaskList, now: Now) -> bool {
    let mut changed = false;
    let mut kept: HashSet<u64> = HashSet::new();
    let pads: Vec<u64> = book.pads.iter().map(|p| p.id).collect();
    for pad in pads {
        let Some(text) = book.get(pad).map(|p| p.text.clone()) else {
            continue;
        };
        let mut lines = markdown::lines(&text);
        let mut rewrite = false;
        for line in &mut lines {
            let key = key_of(&line.body);
            let shown = strip(&line.body);
            let Mark::Check(ticked) = line.mark else {
                if key.is_some() {
                    // No longer a checkbox: its task goes.
                    line.body = shown;
                    rewrite = true;
                }
                continue;
            };
            let linked = key.and_then(|k| {
                tasks
                    .tasks
                    .iter()
                    .position(|t| t.id == k && t.line.as_ref().is_some_and(|l| l.pad == pad))
                    .filter(|_| !kept.contains(&k))
            });
            match (key, linked) {
                (Some(key), Some(index)) => {
                    let link = tasks.tasks[index].line.clone().unwrap_or_default();
                    if shown != link.text {
                        if when::parse_task(&shown, now).due.is_none() {
                            line.body = shown;
                            rewrite = true;
                            continue;
                        }
                        tasks.edit(key, &shown, now);
                        changed = true;
                    }
                    kept.insert(key);
                    let done = tasks.tasks[index].done.is_some();
                    let mut ticks = link.ticked;
                    if ticked != link.ticked {
                        if done != ticked {
                            tasks.toggle(key, now);
                        }
                        ticks = ticked;
                        changed = true;
                    } else if done != link.ticked {
                        line.set_checked(done);
                        ticks = done;
                        rewrite = true;
                    }
                    let fresh = LineLink {
                        pad,
                        key,
                        ticked: ticks,
                        text: shown,
                    };
                    let task = &mut tasks.tasks[index];
                    if task.line.as_ref() != Some(&fresh) {
                        task.line = Some(fresh);
                        changed = true;
                    }
                }
                // Its task was deleted on Today: leave the line be.
                (Some(_), None) => {}
                (None, _) => {
                    if when::parse_task(&shown, now).due.is_none() {
                        continue;
                    }
                    let Some(id) = tasks.add_on(&shown, None, now) else {
                        continue;
                    };
                    if ticked {
                        tasks.toggle(id, now);
                    }
                    if let Some(task) = tasks.tasks.iter_mut().find(|t| t.id == id) {
                        task.line = Some(LineLink {
                            pad,
                            key: id,
                            ticked,
                            text: shown.clone(),
                        });
                    }
                    kept.insert(id);
                    line.body = shown + &marker(id);
                    rewrite = true;
                    changed = true;
                }
            }
        }
        if rewrite {
            book.set_text(pad, &markdown::join(&lines), now.unix);
            changed = true;
        }
    }
    let gone: Vec<u64> = tasks
        .tasks
        .iter()
        .filter(|t| t.line.is_some() && !kept.contains(&t.id))
        .map(|t| t.id)
        .collect();
    for id in gone {
        tasks.remove(id);
        changed = true;
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::{DAY, Date, Now};
    use crate::markdown;
    use crate::notes::{Notebook, Template};
    use crate::tasks::TaskList;

    fn now() -> Now {
        Now {
            unix: Date::new(2026, 11, 9).days() * DAY + 10 * 3600,
            offset: 0,
        }
    }

    fn note(text: &str) -> (Notebook, u64) {
        let mut book = Notebook::default();
        book.pads.clear();
        let id = book.add_from(Template::Note, 0).unwrap();
        book.set_text(id, text, 0);
        (book, id)
    }

    fn visible(book: &Notebook, id: u64) -> String {
        strip(&book.get(id).unwrap().text)
    }

    #[test]
    fn dated_check_makes_task() {
        let now = now();
        let (mut book, pad) = note("Plan\n- [ ] send draft to Priya tmrw 5pm\n- [ ] later");
        let mut tasks = TaskList::default();
        assert!(sync(&mut book, &mut tasks, now));
        assert_eq!(tasks.tasks.len(), 1);
        let task = &tasks.tasks[0];
        assert_eq!(task.title, "send draft to Priya");
        assert!(task.due.is_some_and(|d| d.timed));
        assert_eq!(task.line.as_ref().map(|l| l.pad), Some(pad));
        assert_eq!(
            visible(&book, pad),
            "Plan\n- [ ] send draft to Priya tmrw 5pm\n- [ ] later",
            "the marker is invisible"
        );
        assert!(
            !sync(&mut book, &mut tasks, now),
            "a second run changes nothing"
        );
        // A day later "tmrw" still means the day it was written.
        let later = Now {
            unix: now.unix + DAY,
            ..now
        };
        let due = tasks.tasks[0].due;
        assert!(!sync(&mut book, &mut tasks, later));
        assert_eq!(tasks.tasks[0].due, due);
    }

    #[test]
    fn undated_check_is_not_a_task() {
        let (mut book, _) = note("- [ ] buy milk\n- plain tmrw\nnot a list tmrw");
        let mut tasks = TaskList::default();
        assert!(!sync(&mut book, &mut tasks, now()));
        assert!(tasks.tasks.is_empty());
    }

    #[test]
    fn line_tasks_follow_edits() {
        let now = now();
        let (mut book, pad) = note("- [ ] call bank fri");
        let mut tasks = TaskList::default();
        sync(&mut book, &mut tasks, now);
        let id = tasks.tasks[0].id;
        let line = |book: &Notebook| book.get(pad).unwrap().text.clone();

        // Changing the text updates the title.
        let edited = line(&book).replace("call bank", "call the bank");
        book.set_text(pad, &edited, 0);
        assert!(sync(&mut book, &mut tasks, now));
        assert_eq!(tasks.get(id).unwrap().title, "call the bank");

        // Ticking the task ticks the line, and the other way round.
        tasks.toggle(id, now);
        assert!(sync(&mut book, &mut tasks, now));
        assert_eq!(
            markdown::lines(&line(&book))[0].mark,
            markdown::Mark::Check(true)
        );
        let unticked = line(&book).replace("- [x]", "- [ ]");
        book.set_text(pad, &unticked, 0);
        assert!(sync(&mut book, &mut tasks, now));
        assert!(tasks.get(id).unwrap().done.is_none());

        // Removing the date removes the task and the marker.
        let undated = line(&book).replace(" fri", "");
        book.set_text(pad, &undated, 0);
        assert!(sync(&mut book, &mut tasks, now));
        assert!(tasks.get(id).is_none());
        assert_eq!(line(&book), "- [ ] call the bank");

        // Deleting the line removes the task.
        book.set_text(pad, "- [ ] pay rent mon\nother", 0);
        sync(&mut book, &mut tasks, now);
        assert_eq!(tasks.tasks.len(), 1);
        book.set_text(pad, "other", 0);
        assert!(sync(&mut book, &mut tasks, now));
        assert!(tasks.tasks.is_empty());
    }

    #[test]
    fn a_deleted_task_stays_deleted_and_a_restored_note_comes_back() {
        let now = now();
        let (mut book, pad) = note("- [ ] renew passport fri");
        let mut tasks = TaskList::default();
        sync(&mut book, &mut tasks, now);
        let id = tasks.tasks[0].id;
        tasks.remove(id);
        assert!(
            !sync(&mut book, &mut tasks, now),
            "deleting the task on Today sticks"
        );
        assert!(tasks.tasks.is_empty());
        book.delete(pad, now.unix);
        book.restore(pad);
        assert!(
            sync(&mut book, &mut tasks, now),
            "a restored note links again"
        );
        assert_eq!(tasks.tasks.len(), 1);
    }

    #[test]
    fn markers_hide_from_view() {
        let line = format!("call mom tmrw{}", marker(42));
        assert_eq!(strip(&line), "call mom tmrw");
        assert_eq!(key_of(&line), Some(42));
        assert_eq!(key_of("call mom"), None);
        assert_eq!(markdown::inline(&line), "call mom tmrw");
    }
}
