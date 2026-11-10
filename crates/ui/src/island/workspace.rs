// SPDX-License-Identifier: GPL-3.0-or-later
//! The Workspace tab's grid: where Today, the notes, the next event and the
//! New tile sit, page by page, and what each note tile shows.

use zeta_workspace::markdown::{self, Mark};
use zeta_workspace::notes::{self, Pad};

#[cfg(test)]
use zeta_workspace::notes::Notebook;

/// Columns and rows on one page.
pub const COLUMNS: u8 = 4;
pub const ROWS: u8 = 2;

/// Lines a note tile shows at most.
const TILE_LINES: usize = 8;

/// What goes in a cell of the grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Item {
    Today,
    /// The next calendar event.
    Event,
    /// A note by its index, with its size (0 1×1, 1 2×1, 2 2×2).
    Note(usize, u8),
    New,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Placed {
    pub item: Item,
    pub page: usize,
    pub col: u8,
    pub row: u8,
    pub w: u8,
    pub h: u8,
}

type Page = [[bool; COLUMNS as usize]; ROWS as usize];

/// Lay out Today, then `items` in order, then the New tile, filling each
/// page's first free cells. On a board every card is a full-height column.
pub fn pack(items: &[Item], board: bool) -> Vec<Placed> {
    let all = std::iter::once(Item::Today)
        .chain(items.iter().copied())
        .chain(std::iter::once(Item::New));
    let mut placed: Vec<Placed> = Vec::new();
    let mut used: Vec<Page> = Vec::new();
    for item in all {
        let (w, h) = match (item, board) {
            (Item::Today, _) => (2, 2),
            (_, true) => (1, 2),
            (Item::Note(_, 1), _) => (2, 1),
            (Item::Note(_, 2), _) => (2, 2),
            _ => (1, 1),
        };
        let mut page = 0;
        let (col, row) = loop {
            if used.len() <= page {
                used.push(Page::default());
            }
            let grid = &used[page];
            let free = |col: u8, row: u8| {
                row + h <= ROWS
                    && col + w <= COLUMNS
                    && (row..row + h).all(|r| (col..col + w).all(|c| !grid[r as usize][c as usize]))
            };
            let found = (0..ROWS)
                .flat_map(|row| (0..COLUMNS).map(move |col| (col, row)))
                .find(|&(col, row)| free(col, row));
            match found {
                Some(spot) => break spot,
                None => page += 1,
            }
        };
        for r in row..row + h {
            for c in col..col + w {
                used[page][r as usize][c as usize] = true;
            }
        }
        placed.push(Placed {
            item,
            page,
            col,
            row,
            w,
            h,
        });
    }
    placed
}

/// Where a note dragged to (page, col, row) goes in the notes' order: onto
/// a note, its place; onto Today or the event, first; onto New or an empty
/// cell, last. `None` off the grid.
pub fn drop_index(placed: &[Placed], page: usize, col: u8, row: u8) -> Option<usize> {
    if page >= pages(placed) || col >= COLUMNS || row >= ROWS {
        return None;
    }
    let last = placed
        .iter()
        .filter_map(|p| match p.item {
            Item::Note(i, _) => Some(i),
            _ => None,
        })
        .max()?;
    let under = placed.iter().find(|p| {
        p.page == page && (p.col..p.col + p.w).contains(&col) && (p.row..p.row + p.h).contains(&row)
    });
    Some(match under.map(|p| p.item) {
        Some(Item::Note(i, _)) => i,
        Some(Item::Today | Item::Event) => 0,
        Some(Item::New) | None => last,
    })
}

pub fn pages(placed: &[Placed]) -> usize {
    placed.iter().map(|p| p.page + 1).max().unwrap_or(1)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteLineView {
    /// 0 text, 1 bullet, 2 open box, 3 ticked box, 4 number, 5 quote,
    /// 6 heading, 7 small heading.
    pub mark: i32,
    pub indent: i32,
    pub number: i32,
    /// Markdown for Slint's styled text.
    pub body: String,
}

impl NoteLineView {
    pub fn new(line: &markdown::Line) -> Self {
        let (mark, number) = match line.mark {
            Mark::Text => (0, 0),
            Mark::Bullet => (1, 0),
            Mark::Check(false) => (2, 0),
            Mark::Check(true) => (3, 0),
            Mark::Number(n) => (4, i32::try_from(n).unwrap_or(i32::MAX)),
            Mark::Quote => (5, 0),
            Mark::Heading(1) => (6, 0),
            Mark::Heading(_) => (7, 0),
        };
        NoteLineView {
            mark,
            indent: i32::from(line.indent),
            number,
            body: match line.mark {
                Mark::Heading(_) if !line.body.trim().is_empty() => {
                    format!("**{}**", markdown::inline(line.body.trim()))
                }
                _ => markdown::inline(&line.body),
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteTileView {
    pub id: u64,
    pub name: String,
    pub color: u8,
    pub size: u8,
    pub pinned: bool,
    pub lines: Vec<NoteLineView>,
    pub footer: String,
}

impl NoteTileView {
    pub fn new(pad: &Pad, now: i64) -> Self {
        let (open, all) = markdown::checks(&pad.text);
        let words = notes::words(&pad.text);
        let footer = if all > 0 && open == 0 {
            "All done".into()
        } else if all > 0 {
            format!("{open} of {all} left")
        } else if words == 0 {
            "Empty".into()
        } else {
            let plural = if words == 1 { "" } else { "s" };
            format!("{words} word{plural} · {}", ago(pad.changed, now))
        };
        NoteTileView {
            id: pad.id,
            name: pad.name.clone(),
            color: pad.color,
            size: pad.size,
            pinned: pad.pinned,
            lines: markdown::summary(&pad.text, TILE_LINES)
                .iter()
                .map(NoteLineView::new)
                .collect(),
            footer,
        }
    }
}

/// "just now", "5m ago", "3h ago", "yesterday", "12d ago".
pub fn ago(then: i64, now: i64) -> String {
    let secs = (now - then).max(0);
    match secs {
        0..60 => "just now".into(),
        60..3600 => format!("{}m ago", secs / 60),
        3600..86_400 => format!("{}h ago", secs / 3600),
        86_400..172_800 => "yesterday".into(),
        _ => format!("{}d ago", secs / 86_400),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notes(n: usize) -> Vec<Item> {
        (0..n).map(|i| Item::Note(i, 0)).collect()
    }

    fn at(placed: &[Placed], item: Item) -> (usize, u8, u8) {
        let p = placed.iter().find(|p| p.item == item).expect("placed");
        (p.page, p.col, p.row)
    }

    #[test]
    fn grid_packs_today_first() {
        let placed = pack(&notes(6), false);
        assert_eq!(at(&placed, Item::Today), (0, 0, 0));
        let today = placed.iter().find(|p| p.item == Item::Today).unwrap();
        assert_eq!((today.w, today.h), (2, 2));
        assert_eq!(at(&placed, Item::Note(0, 0)), (0, 2, 0));
        assert_eq!(at(&placed, Item::Note(1, 0)), (0, 3, 0));
        assert_eq!(at(&placed, Item::Note(2, 0)), (0, 2, 1));
        assert_eq!(at(&placed, Item::Note(3, 0)), (0, 3, 1));
        assert_eq!(at(&placed, Item::Note(4, 0)), (1, 0, 0));
        assert_eq!(at(&placed, Item::Note(5, 0)), (1, 1, 0));
        assert_eq!(at(&placed, Item::New), (1, 2, 0));
        assert_eq!(pages(&placed), 2);
    }

    #[test]
    fn wide_tile_wraps() {
        let items = vec![Item::Note(0, 0), Item::Note(1, 1), Item::Note(2, 0)];
        let placed = pack(&items, false);
        assert_eq!(at(&placed, Item::Note(0, 0)), (0, 2, 0));
        assert_eq!(
            at(&placed, Item::Note(1, 1)),
            (0, 2, 1),
            "no room beside the first"
        );
        assert_eq!(
            at(&placed, Item::Note(2, 0)),
            (0, 3, 0),
            "the hole is filled"
        );
        let wide = placed.iter().find(|p| p.item == Item::Note(1, 1)).unwrap();
        assert_eq!((wide.w, wide.h), (2, 1));
    }

    #[test]
    fn big_tile_takes_two_rows() {
        let items = vec![Item::Note(0, 0), Item::Note(1, 2)];
        let placed = pack(&items, false);
        assert_eq!(
            at(&placed, Item::Note(1, 2)),
            (1, 0, 0),
            "needs a fresh page"
        );
        let big = placed.iter().find(|p| p.item == Item::Note(1, 2)).unwrap();
        assert_eq!((big.w, big.h), (2, 2));
    }

    #[test]
    fn board_is_one_row_of_tall_cards() {
        let placed = pack(&notes(3), true);
        assert!(placed.iter().all(|p| p.row == 0 && p.h == 2));
        assert_eq!(at(&placed, Item::Note(0, 0)), (0, 2, 0));
        assert_eq!(at(&placed, Item::Note(2, 0)), (1, 0, 0));
    }

    #[test]
    fn drop_target_is_the_note_under_the_pointer() {
        let items = vec![
            Item::Event,
            Item::Note(0, 0),
            Item::Note(1, 0),
            Item::Note(2, 0),
        ];
        let placed = pack(&items, false);
        assert_eq!(drop_index(&placed, 0, 3, 0), Some(0), "onto the first note");
        assert_eq!(drop_index(&placed, 0, 3, 1), Some(2), "onto the last note");
        assert_eq!(drop_index(&placed, 0, 0, 1), Some(0), "onto Today: first");
        assert_eq!(
            drop_index(&placed, 0, 2, 0),
            Some(0),
            "onto the event: first"
        );
        let new = placed.iter().find(|p| p.item == Item::New).unwrap();
        assert_eq!(
            drop_index(&placed, new.page, new.col, new.row),
            Some(2),
            "onto New: last"
        );
        assert_eq!(drop_index(&placed, 5, 0, 0), None, "off the grid");
    }

    #[test]
    fn tiles_read_their_notes() {
        let now = 10 * 86_400;
        let mut pad = Notebook::default().pads[0].clone();
        pad.text = "# Plan\n- [ ] a\n- [x] b\n<odd> **bold**".into();
        pad.changed = now - 120;
        let tile = NoteTileView::new(&pad, now);
        assert_eq!(tile.footer, "1 of 2 left");
        assert_eq!(tile.lines.len(), 4);
        assert_eq!(tile.lines[0].mark, 6);
        assert_eq!(tile.lines[1].mark, 2);
        assert_eq!(tile.lines[2].mark, 3);
        assert!(slint::StyledText::from_markdown(&tile.lines[3].body).is_ok());
        pad.text = "two words".into();
        assert_eq!(NoteTileView::new(&pad, now).footer, "2 words · 2m ago");
        pad.text = String::new();
        assert_eq!(NoteTileView::new(&pad, now).footer, "Empty");
    }

    #[test]
    fn styled_text_accepts_every_escape() {
        for text in [
            "a <b> [c](d) `e` _f_ #g !h |i| {j} \\k",
            "1. not a list",
            "> not a quote",
            "https://x.io/a_(b)",
            "**unclosed",
        ] {
            let markdown = zeta_workspace::markdown::inline(text);
            assert!(
                slint::StyledText::from_markdown(&markdown).is_ok(),
                "{text} -> {markdown}"
            );
        }
    }

    #[test]
    fn ages_read_naturally() {
        let day = 86_400;
        assert_eq!(ago(100, 100), "just now");
        assert_eq!(ago(0, 59 * 60), "59m ago");
        assert_eq!(ago(0, 3 * 3600), "3h ago");
        assert_eq!(ago(0, day + 10), "yesterday");
        assert_eq!(ago(0, 5 * day), "5d ago");
        assert_eq!(ago(0, 40 * day), "40d ago");
    }
}
