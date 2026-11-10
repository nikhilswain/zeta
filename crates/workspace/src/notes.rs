// SPDX-License-Identifier: GPL-3.0-or-later
//! Notes and lists in grid order, with the one used last remembered.
//! Deleted notes wait in Recently deleted for a month.

use serde::{Deserialize, Serialize};

use crate::clock::{self, Date};

/// Notes kept at most; a new one past this is refused.
pub const MAX_PADS: usize = 60;

/// Tile colours after Today's green.
pub const COLORS: u8 = 6;

/// Sizes: 1×1, 2×1 and 2×2.
pub const SIZES: u8 = 3;

/// Days a deleted note can still be restored.
pub const TRASH_DAYS: i64 = 30;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pad {
    pub id: u64,
    pub name: String,
    pub text: String,
    /// Unix seconds of the last change to the text.
    pub changed: i64,
    #[serde(default)]
    pub created: i64,
    #[serde(default)]
    pub color: u8,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub size: u8,
    /// Where text and links dropped on the island go.
    #[serde(default)]
    pub drops: bool,
    /// The calendar event this holds notes for.
    #[serde(default)]
    pub meeting: Option<String>,
    /// The day this is the log of.
    #[serde(default)]
    pub daily: Option<Date>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Trashed {
    pub pad: Pad,
    pub deleted: i64,
}

/// What a new note starts as.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Template {
    Note,
    Checklist,
    Meeting {
        title: String,
        when: String,
        location: String,
        key: String,
    },
    Daily(Date),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Notebook {
    pub pads: Vec<Pad>,
    /// The note used last; 0 with none.
    pub selected: u64,
    pub trash: Vec<Trashed>,
    next_id: u64,
    next_color: u8,
}

impl Default for Notebook {
    fn default() -> Self {
        Self {
            pads: vec![blank(1, "Notes", 0, 0)],
            selected: 1,
            trash: Vec::new(),
            next_id: 2,
            next_color: 1,
        }
    }
}

fn blank(id: u64, name: &str, color: u8, now: i64) -> Pad {
    Pad {
        id,
        name: name.into(),
        text: String::new(),
        changed: now,
        created: now,
        color,
        pinned: false,
        size: 0,
        drops: false,
        meeting: None,
        daily: None,
    }
}

impl Notebook {
    /// One pad holding `text`: the old single scratchpad brought over.
    pub fn with_text(text: &str, changed: i64) -> Self {
        let mut book = Self::default();
        book.pads[0].text = text.to_string();
        book.pads[0].changed = changed;
        book
    }

    /// Keep the invariants after loading a file someone may have edited.
    pub fn repair(&mut self) {
        let max = self
            .pads
            .iter()
            .chain(self.trash.iter().map(|t| &t.pad))
            .map(|p| p.id)
            .max()
            .unwrap_or(0);
        self.next_id = self.next_id.max(max + 1);
        for pad in &mut self.pads {
            pad.color %= COLORS;
            pad.size %= SIZES;
        }
        if !self.pads.iter().any(|p| p.id == self.selected) {
            self.selected = self.pads.first().map_or(0, |p| p.id);
        }
    }

    pub fn selected(&self) -> Option<&Pad> {
        self.get(self.selected).or(self.pads.first())
    }

    pub fn get(&self, id: u64) -> Option<&Pad> {
        self.pads.iter().find(|p| p.id == id)
    }

    fn get_mut(&mut self, id: u64) -> Option<&mut Pad> {
        self.pads.iter_mut().find(|p| p.id == id)
    }

    pub fn index_of(&self, id: u64) -> Option<usize> {
        self.pads.iter().position(|p| p.id == id)
    }

    /// A new empty note, selected; `None` at [`MAX_PADS`].
    pub fn add(&mut self) -> Option<u64> {
        self.add_from(Template::Note, 0)
    }

    /// A new note from a template, selected. A day's log or a meeting's
    /// notes that already exist are selected instead. `None` at
    /// [`MAX_PADS`].
    pub fn add_from(&mut self, template: Template, now: i64) -> Option<u64> {
        let existing = self.pads.iter().find(|p| match &template {
            Template::Daily(day) => p.daily == Some(*day),
            Template::Meeting { key, .. } => p.meeting.as_deref() == Some(key.as_str()),
            _ => false,
        });
        if let Some(pad) = existing {
            self.selected = pad.id;
            return Some(pad.id);
        }
        if self.pads.len() >= MAX_PADS {
            return None;
        }
        let (name, text) = match &template {
            Template::Note => (self.fresh_name("Note"), String::new()),
            Template::Checklist => (self.fresh_name("List"), "- [ ] ".into()),
            Template::Meeting {
                title,
                when,
                location,
                ..
            } => {
                let place = if location.is_empty() {
                    String::new()
                } else {
                    format!(" · {location}")
                };
                (
                    title.chars().take(40).collect(),
                    format!("# {title}\n{when}{place}\n\n## Notes\n\n## Actions\n- [ ] "),
                )
            }
            Template::Daily(day) => (clock::date_text(*day), String::new()),
        };
        let id = self.next_id;
        self.next_id += 1;
        let mut pad = blank(id, &name, self.next_color % COLORS, now);
        self.next_color = (self.next_color + 1) % COLORS;
        pad.text = text;
        match template {
            Template::Daily(day) => pad.daily = Some(day),
            Template::Meeting { key, .. } => pad.meeting = Some(key),
            _ => {}
        }
        self.pads.push(pad);
        self.selected = id;
        Some(id)
    }

    fn fresh_name(&self, base: &str) -> String {
        let mut n = self.pads.len() + 1;
        loop {
            let name = format!("{base} {n}");
            if !self.pads.iter().any(|p| p.name == name) {
                return name;
            }
            n += 1;
        }
    }

    /// A copy placed just after the original.
    pub fn duplicate(&mut self, id: u64) -> Option<u64> {
        let i = self.index_of(id)?;
        if self.pads.len() >= MAX_PADS {
            return None;
        }
        let mut copy = self.pads[i].clone();
        copy.id = self.next_id;
        self.next_id += 1;
        copy.name = format!("{} copy", copy.name).chars().take(40).collect();
        copy.drops = false;
        copy.meeting = None;
        copy.daily = None;
        copy.pinned = false;
        // Its checkbox lines become tasks of their own.
        copy.text = crate::links::strip(&copy.text);
        let new = copy.id;
        self.pads.insert(i + 1, copy);
        Some(new)
    }

    /// The note dropped text goes to, made if there is none.
    pub fn drops_pad(&mut self, now: i64) -> u64 {
        if let Some(pad) = self.pads.iter().find(|p| p.drops) {
            return pad.id;
        }
        let id = self.next_id;
        self.next_id += 1;
        let mut pad = blank(id, "Drops", self.next_color % COLORS, now);
        self.next_color = (self.next_color + 1) % COLORS;
        pad.drops = true;
        self.pads.push(pad);
        id
    }

    pub fn select(&mut self, id: u64) -> bool {
        let found = self.index_of(id).is_some();
        if found {
            self.selected = id;
        }
        found
    }

    pub fn rename(&mut self, id: u64, name: &str) -> bool {
        let name = name.trim();
        match self.get_mut(id) {
            Some(pad) if !name.is_empty() => {
                pad.name = name.chars().take(40).collect();
                true
            }
            _ => false,
        }
    }

    pub fn set_color(&mut self, id: u64, color: u8) -> bool {
        match self.get_mut(id) {
            Some(pad) if color < COLORS => {
                pad.color = color;
                true
            }
            _ => false,
        }
    }

    pub fn set_size(&mut self, id: u64, size: u8) -> bool {
        match self.get_mut(id) {
            Some(pad) if size < SIZES => {
                pad.size = size;
                true
            }
            _ => false,
        }
    }

    pub fn set_pinned(&mut self, id: u64, pinned: bool) -> bool {
        match self.get_mut(id) {
            Some(pad) => {
                pad.pinned = pinned;
                true
            }
            None => false,
        }
    }

    /// Move a note to `to` in the grid.
    pub fn reorder(&mut self, id: u64, to: usize) {
        if let Some(i) = self.index_of(id) {
            let pad = self.pads.remove(i);
            let to = to.min(self.pads.len());
            self.pads.insert(to, pad);
        }
    }

    /// Move a note to Recently deleted. The neighbour becomes the one used
    /// last.
    pub fn delete(&mut self, id: u64, now: i64) -> bool {
        let Some(i) = self.index_of(id) else {
            return false;
        };
        let pad = self.pads.remove(i);
        self.trash.push(Trashed { pad, deleted: now });
        if self.selected == id {
            self.selected = self
                .pads
                .get(i.min(self.pads.len().saturating_sub(1)))
                .map_or(0, |p| p.id);
        }
        true
    }

    /// Bring a note back from Recently deleted, at the end of the grid.
    pub fn restore(&mut self, id: u64) -> bool {
        match self.trash.iter().position(|t| t.pad.id == id) {
            Some(i) => {
                let mut pad = self.trash.remove(i).pad;
                // Its tasks went with it; its lines make new ones.
                pad.text = crate::links::strip(&pad.text);
                self.pads.push(pad);
                true
            }
            None => false,
        }
    }

    /// Forget notes deleted more than [`TRASH_DAYS`] ago.
    pub fn purge(&mut self, now: i64) -> bool {
        let before = self.trash.len();
        self.trash
            .retain(|t| now - t.deleted < TRASH_DAYS * clock::DAY);
        self.trash.len() != before
    }

    pub fn set_text(&mut self, id: u64, text: &str, now: i64) -> bool {
        match self.get_mut(id) {
            Some(pad) if pad.text != text => {
                pad.text = text.to_string();
                pad.changed = now;
                true
            }
            _ => false,
        }
    }

    /// Move notes left unchanged `days` (above 0) or longer to Recently
    /// deleted, except pinned ones and ones with a box still to tick.
    pub fn expire(&mut self, days: u32, now: i64) -> bool {
        if days == 0 {
            return false;
        }
        let limit = i64::from(days) * clock::DAY;
        let old: Vec<u64> = self
            .pads
            .iter()
            .filter(|p| {
                !p.text.is_empty()
                    && !p.pinned
                    && now - p.changed >= limit
                    && !has_open_box(&p.text)
            })
            .map(|p| p.id)
            .collect();
        for id in &old {
            self.delete(*id, now);
        }
        !old.is_empty()
    }
}

fn has_open_box(text: &str) -> bool {
    text.lines().any(|line| {
        let line = line.trim_start();
        line.starts_with("- [ ]") || line.starts_with("* [ ]")
    })
}

/// Words in a text, for the card's footer; list marks, quotes and heading
/// marks are not words.
pub fn words(text: &str) -> usize {
    crate::markdown::lines(text)
        .iter()
        .map(|line| line.body.split_whitespace().count())
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pads_add_select_rename_delete() {
        let mut book = Notebook::default();
        let second = book.add().unwrap();
        assert_eq!(book.selected().unwrap().name, "Note 2");
        assert!(book.rename(second, "  Ideas  "));
        assert_eq!(book.selected().unwrap().name, "Ideas");
        assert!(book.set_text(second, "ship it", 100));
        assert!(!book.set_text(second, "ship it", 200), "same text");
        assert!(book.delete(second, 300));
        assert_eq!(book.pads.len(), 1);
        assert_eq!(book.selected, 1);
        let third = book.add().unwrap();
        assert_ne!(third, second, "ids are not reused");
    }

    #[test]
    fn old_notes_expire_and_empty_pads_go() {
        let mut book = Notebook::with_text("old", 0);
        let fresh = book.add().unwrap();
        book.set_text(fresh, "new", 10 * 86_400);
        assert!(!book.expire(0, 10 * 86_400));
        assert!(book.expire(7, 10 * 86_400));
        assert_eq!(book.pads.len(), 1);
        assert_eq!(book.pads[0].text, "new");
        assert_eq!(book.trash[0].pad.text, "old");
        assert_eq!(book.selected, fresh);
        assert_eq!(words(" two  words "), 2);
        assert_eq!(
            words(
                "# Trip
- [ ] book cab
1. pack
> calm"
            ),
            5,
            "marks are not words"
        );
    }

    #[test]
    fn templates() {
        let mut book = Notebook::default();
        let list = book.add_from(Template::Checklist, 50).unwrap();
        assert_eq!(book.get(list).unwrap().text, "- [ ] ");
        assert_eq!(book.get(list).unwrap().created, 50);
        let day = crate::clock::Date::new(2026, 11, 10);
        let log = book.add_from(Template::Daily(day), 60).unwrap();
        assert_eq!(book.add_from(Template::Daily(day), 70), Some(log));
        assert_eq!(book.get(log).unwrap().name, "Tue 10 Nov");
        let meet = Template::Meeting {
            title: "Standup".into(),
            when: "Tue 10 Nov · 9:30 AM".into(),
            location: "Room 4".into(),
            key: "standup@1".into(),
        };
        let m = book.add_from(meet.clone(), 80).unwrap();
        assert_eq!(book.add_from(meet, 90), Some(m));
        assert!(
            book.get(m)
                .unwrap()
                .text
                .starts_with("# Standup\nTue 10 Nov · 9:30 AM · Room 4\n")
        );
        let colors: Vec<u8> = book.pads.iter().map(|p| p.color).collect();
        assert_eq!(colors, [0, 1, 2, 3], "colours rotate");
        let copy = book.duplicate(list).unwrap();
        assert_eq!(book.get(copy).unwrap().text, "- [ ] ");
        assert_eq!(book.index_of(copy), Some(book.index_of(list).unwrap() + 1));
    }

    #[test]
    fn trash_and_restore() {
        let mut book = Notebook::default();
        let id = book.pads[0].id;
        assert!(book.delete(id, 100));
        assert!(book.pads.is_empty(), "the last note may go");
        assert!(book.selected().is_none());
        assert_eq!(book.trash.len(), 1);
        assert!(book.restore(id));
        assert_eq!(book.pads.len(), 1);
        assert!(book.delete(id, 100));
        book.purge(100 + 31 * 86_400);
        assert!(book.trash.is_empty());
        assert!(!book.restore(id));
    }

    #[test]
    fn expire_skips_pinned_and_open_checks() {
        let mut book = Notebook::with_text("old", 0);
        let pinned = book.add_from(Template::Note, 0).unwrap();
        book.set_text(pinned, "keep", 0);
        book.set_pinned(pinned, true);
        let open = book.add_from(Template::Note, 0).unwrap();
        book.set_text(open, "- [ ] still to do", 0);
        assert!(book.expire(7, 10 * 86_400));
        assert_eq!(book.pads.len(), 2);
        assert_eq!(book.trash.len(), 1, "cleared notes go to Recently deleted");
    }

    #[test]
    fn drops_pad_is_reused() {
        let mut book = Notebook::default();
        let drops = book.drops_pad(5);
        assert_eq!(book.get(drops).unwrap().name, "Drops");
        book.rename(drops, "Clippings");
        assert_eq!(book.drops_pad(6), drops, "found by its flag, not its name");
        book.delete(drops, 7);
        assert_ne!(book.drops_pad(8), drops, "made again once deleted");
    }

    #[test]
    fn reorder_colour_and_size() {
        let mut book = Notebook::default();
        let a = book.pads[0].id;
        let b = book.add_from(Template::Note, 0).unwrap();
        let c = book.add_from(Template::Note, 0).unwrap();
        book.reorder(c, 0);
        let ids: Vec<u64> = book.pads.iter().map(|p| p.id).collect();
        assert_eq!(ids, [c, a, b]);
        book.reorder(c, 99);
        assert_eq!(book.pads.last().unwrap().id, c);
        assert!(book.set_color(a, 4));
        assert!(!book.set_color(a, 9), "only palette colours");
        assert!(book.set_size(b, 2));
        assert!(!book.set_size(b, 3));
    }

    #[test]
    fn repair_fixes_a_hand_edited_file() {
        let mut book: Notebook = serde_json::from_str(
            r#"{"pads":[{"id":7,"name":"A","text":"","changed":0}],"selected":3}"#,
        )
        .unwrap();
        book.repair();
        assert_eq!(book.selected, 7);
        assert_eq!(book.add(), Some(8));
    }
}
