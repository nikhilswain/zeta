// SPDX-License-Identifier: GPL-3.0-or-later
//! Notes in several named pads, one selected. There is always at least one.

use serde::{Deserialize, Serialize};

/// Pads kept at most; a new one past this is refused.
pub const MAX_PADS: usize = 24;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pad {
    pub id: u64,
    pub name: String,
    pub text: String,
    /// Unix seconds of the last change to the text.
    pub changed: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Notebook {
    pub pads: Vec<Pad>,
    pub selected: u64,
    next_id: u64,
}

impl Default for Notebook {
    fn default() -> Self {
        Self {
            pads: vec![Pad {
                id: 1,
                name: "Notes".into(),
                text: String::new(),
                changed: 0,
            }],
            selected: 1,
            next_id: 2,
        }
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
        if self.pads.is_empty() {
            *self = Self::default();
            return;
        }
        let max = self.pads.iter().map(|p| p.id).max().unwrap_or(0);
        self.next_id = self.next_id.max(max + 1);
        if !self.pads.iter().any(|p| p.id == self.selected) {
            self.selected = self.pads[0].id;
        }
    }

    pub fn selected(&self) -> &Pad {
        self.pads
            .iter()
            .find(|p| p.id == self.selected)
            .unwrap_or(&self.pads[0])
    }

    pub fn index_of(&self, id: u64) -> Option<usize> {
        self.pads.iter().position(|p| p.id == id)
    }

    /// A new empty pad, selected; `None` at [`MAX_PADS`].
    pub fn add(&mut self) -> Option<u64> {
        if self.pads.len() >= MAX_PADS {
            return None;
        }
        let id = self.next_id;
        self.next_id += 1;
        let mut n = self.pads.len() + 1;
        let name = loop {
            let name = format!("Note {n}");
            if !self.pads.iter().any(|p| p.name == name) {
                break name;
            }
            n += 1;
        };
        self.pads.push(Pad {
            id,
            name,
            text: String::new(),
            changed: 0,
        });
        self.selected = id;
        Some(id)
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
        match self.index_of(id) {
            Some(i) if !name.is_empty() => {
                self.pads[i].name = name.chars().take(40).collect();
                true
            }
            _ => false,
        }
    }

    /// Remove a pad; the last one is emptied instead. The neighbour is
    /// selected.
    pub fn remove(&mut self, id: u64) -> bool {
        let Some(i) = self.index_of(id) else {
            return false;
        };
        if self.pads.len() == 1 {
            self.pads[0].text.clear();
            return true;
        }
        self.pads.remove(i);
        if self.selected == id {
            self.selected = self.pads[i.min(self.pads.len() - 1)].id;
        }
        true
    }

    pub fn set_text(&mut self, id: u64, text: &str, now: i64) -> bool {
        match self.index_of(id) {
            Some(i) if self.pads[i].text != text => {
                self.pads[i].text = text.to_string();
                self.pads[i].changed = now;
                true
            }
            _ => false,
        }
    }

    /// Empty every pad left unchanged `days` (above 0) or longer, and drop
    /// the emptied ones but one. True when anything changed.
    pub fn expire(&mut self, days: u32, now: i64) -> bool {
        if days == 0 {
            return false;
        }
        let limit = i64::from(days) * 24 * 60 * 60;
        let mut changed = false;
        for pad in &mut self.pads {
            if !pad.text.is_empty() && now - pad.changed >= limit {
                pad.text.clear();
                changed = true;
            }
        }
        if changed {
            let keep: Vec<Pad> = self
                .pads
                .iter()
                .filter(|p| !p.text.is_empty())
                .cloned()
                .collect();
            if keep.is_empty() {
                self.pads.truncate(1);
            } else {
                self.pads = keep;
            }
            self.repair();
        }
        changed
    }
}

/// Words in a text, for the card's footer.
pub fn words(text: &str) -> usize {
    text.split_whitespace().count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pads_add_select_rename_remove() {
        let mut book = Notebook::default();
        let second = book.add().unwrap();
        assert_eq!(book.selected().name, "Note 2");
        assert!(book.rename(second, "  Ideas  "));
        assert_eq!(book.selected().name, "Ideas");
        assert!(book.set_text(second, "ship it", 100));
        assert!(!book.set_text(second, "ship it", 200), "same text");
        assert!(book.remove(second));
        assert_eq!(book.pads.len(), 1);
        assert_eq!(book.selected, 1);
        assert!(book.remove(1), "the last pad is emptied, not removed");
        assert_eq!(book.pads.len(), 1);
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
        assert_eq!(book.selected, fresh);
        assert_eq!(words(" two  words "), 2);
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
