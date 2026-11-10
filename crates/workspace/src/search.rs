// SPDX-License-Identifier: GPL-3.0-or-later
//! One search across notes, tasks and events: every word must appear,
//! case doesn't matter.

use crate::calendar::Occurrence;
use crate::notes::Notebook;
use crate::tasks::TaskList;
use crate::{links, markdown};

pub const MAX_HITS: usize = 30;
const SNIPPET: usize = 70;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Note,
    Task,
    Event,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    pub kind: Kind,
    /// The note or task id; for an event, its index in the list given.
    pub id: u64,
    pub title: String,
    pub snippet: String,
    /// When it happens: a task's due time or an event's start.
    pub when: Option<i64>,
}

fn words(query: &str) -> Vec<String> {
    query.split_whitespace().map(str::to_lowercase).collect()
}

fn all_in(words: &[String], hay: &str) -> bool {
    let hay = hay.to_lowercase();
    words.iter().all(|w| hay.contains(w.as_str()))
}

/// A line body without its bold, italic, strike and code marks.
fn plain(body: &str) -> String {
    body.chars()
        .filter(|c| !matches!(c, '*' | '~' | '`'))
        .collect()
}

fn clip(line: &str) -> String {
    let line = line.trim();
    if line.chars().count() <= SNIPPET {
        return line.to_string();
    }
    let cut: String = line.chars().take(SNIPPET - 1).collect();
    format!("{}…", cut.trim_end())
}

/// Notes first, then tasks (open before done), then events; at most 30.
pub fn find(query: &str, book: &Notebook, tasks: &TaskList, events: &[Occurrence]) -> Vec<Hit> {
    let words = words(query);
    if words.is_empty() {
        return Vec::new();
    }
    let mut hits = Vec::new();
    for pad in &book.pads {
        let text = links::strip(&pad.text);
        if !all_in(&words, &format!("{}\n{text}", pad.name)) {
            continue;
        }
        let lines: Vec<String> = text
            .lines()
            .map(|l| plain(&markdown::parse_line(l).body))
            .filter(|l| !l.trim().is_empty())
            .collect();
        let snippet = lines
            .iter()
            .find(|l| {
                let l = l.to_lowercase();
                words.iter().any(|w| l.contains(w.as_str()))
            })
            .or(lines.first())
            .map(|l| clip(l))
            .unwrap_or_default();
        hits.push(Hit {
            kind: Kind::Note,
            id: pad.id,
            title: pad.name.clone(),
            snippet,
            when: None,
        });
    }
    let mut found: Vec<_> = tasks
        .tasks
        .iter()
        .filter(|t| all_in(&words, &format!("{} {}", t.title, t.tags.join(" "))))
        .collect();
    found.sort_by_key(|t| (t.done.is_some(), t.due.map(|d| d.unix)));
    hits.extend(found.into_iter().map(|t| Hit {
        kind: Kind::Task,
        id: t.id,
        title: t.title.clone(),
        snippet: if t.done.is_some() {
            "Done".into()
        } else {
            t.tags
                .iter()
                .map(|tag| format!("#{tag}"))
                .collect::<Vec<_>>()
                .join(" ")
        },
        when: t.due.map(|d| d.unix),
    }));
    hits.extend(
        events
            .iter()
            .enumerate()
            .filter(|(_, o)| all_in(&words, &format!("{} {}", o.title, o.location)))
            .map(|(i, o)| Hit {
                kind: Kind::Event,
                id: i as u64,
                title: o.title.clone(),
                snippet: o.location.clone(),
                when: Some(o.start),
            }),
    );
    hits.truncate(MAX_HITS);
    hits
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::{DAY, Date, Now};

    #[test]
    fn search_matches_all_words() {
        let now = Now {
            unix: Date::new(2026, 11, 10).days() * DAY + 9 * 3600,
            offset: 0,
        };
        let mut book = Notebook::default();
        let trip = book
            .add_from(crate::notes::Template::Note, now.unix)
            .unwrap();
        book.rename(trip, "Pune trip");
        book.set_text(trip, "Pack charger\n**Book** the Train early", now.unix);
        let other = book
            .add_from(crate::notes::Template::Note, now.unix)
            .unwrap();
        book.set_text(other, "train set for Ravi", now.unix);
        let mut tasks = TaskList::default();
        tasks.add("Book train tickets #travel", now);
        tasks.add("Book dentist", now);
        let events = [Occurrence {
            title: "Train to Pune".into(),
            location: "Platform 4".into(),
            start: now.unix,
            end: now.unix + 3600,
            all_day: false,
            color: 0,
        }];
        let hits = find("TRAIN book", &book, &tasks, &events);
        let titles: Vec<(Kind, &str)> = hits.iter().map(|h| (h.kind, h.title.as_str())).collect();
        assert_eq!(
            titles,
            [
                (Kind::Note, "Pune trip"),
                (Kind::Task, "Book train tickets")
            ]
        );
        assert_eq!(hits[0].snippet, "Book the Train early");
        assert_eq!(hits[1].snippet, "#travel");
        let hits = find("pune", &book, &tasks, &events);
        assert_eq!(hits.len(), 2);
        assert_eq!(
            (hits[1].kind, hits[1].id, hits[1].when),
            (Kind::Event, 0, Some(now.unix))
        );
        assert!(find("  ", &book, &tasks, &events).is_empty());
    }
}
