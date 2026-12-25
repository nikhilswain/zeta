// SPDX-License-Identifier: GPL-3.0-or-later
//! Pins and search for the command bar: names for pinned things, checking
//! what is typed in to pin, and ranking matches as you search.

/// A pin is a web address when it starts like one; anything else is a path.
pub fn is_link(target: &str) -> bool {
    let lower = target.to_ascii_lowercase();
    lower.starts_with("https://") || lower.starts_with("http://")
}

/// A name to show for a pin: the site for an address, else the file's name
/// without its extension (or the folder's name).
pub fn name_for(target: &str) -> String {
    if is_link(target) {
        let rest = target.split_once("://").map_or(target, |(_, r)| r);
        let host = rest.split(['/', '?', '#']).next().unwrap_or(rest);
        let host = host.rsplit('@').next().unwrap_or(host);
        return host.strip_prefix("www.").unwrap_or(host).to_string();
    }
    let trimmed = target.trim_end_matches(['\\', '/']);
    let last = trimmed.rsplit(['\\', '/']).next().unwrap_or(trimmed);
    match last.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && !ext.contains(' ') && ext.len() <= 5 => {
            stem.to_string()
        }
        _ if last.is_empty() => trimmed.to_string(),
        _ => last.to_string(),
    }
}

/// What was typed to pin, tidied: a web address, or a full path (quotes
/// from Explorer's "Copy as path" removed). Whether the path exists is
/// for the caller to check.
pub fn parse_entry(text: &str) -> Result<String, &'static str> {
    let text = text.trim().trim_matches('"').trim();
    if text.is_empty() {
        return Err("Type a web address or a path");
    }
    if is_link(text) {
        return if text.contains(char::is_whitespace) {
            Err("A web address has no spaces")
        } else {
            Ok(text.to_string())
        };
    }
    let bytes = text.as_bytes();
    let drive = bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/');
    if drive || text.starts_with(r"\\") {
        Ok(text.to_string())
    } else {
        Err("Use a full path like C:\\Users\\…, or an address starting with https://")
    }
}

/// The names that match `query`, best first: the name starts with it, then
/// a word does, then it appears anywhere, then its letters appear in order.
/// An empty query keeps everything in its order.
pub fn rank<T: AsRef<str>>(query: &str, names: &[T]) -> Vec<usize> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return (0..names.len()).collect();
    }
    let mut scored: Vec<(u8, usize)> = names
        .iter()
        .enumerate()
        .filter_map(|(i, name)| score(&query, &name.as_ref().to_lowercase()).map(|s| (s, i)))
        .collect();
    scored.sort();
    scored.into_iter().map(|(_, i)| i).collect()
}

fn score(query: &str, name: &str) -> Option<u8> {
    if name.starts_with(query) {
        return Some(0);
    }
    if name
        .split(|c: char| !c.is_alphanumeric())
        .any(|word| word.starts_with(query))
    {
        return Some(1);
    }
    if name.contains(query) {
        return Some(2);
    }
    let mut letters = name.chars();
    query
        .chars()
        .filter(|c| !c.is_whitespace())
        .all(|q| letters.any(|c| c == q))
        .then_some(3)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pins_get_names() {
        assert_eq!(name_for(r"C:\Program Files\App\Code.exe"), "Code"); // safety-allow: sample path in a test
        assert_eq!(name_for(r"C:\Users\me\Desktop\Arc.lnk"), "Arc");
        assert_eq!(name_for(r"D:\Projects\zeta\"), "zeta");
        assert_eq!(name_for(r"D:\notes v1.2 final"), "notes v1.2 final");
        assert_eq!(name_for("D:\\"), "D:");
        assert_eq!(name_for("https://www.github.com/x?y"), "github.com");
        assert_eq!(name_for("http://user@mail.example.org"), "mail.example.org");
    }

    #[test]
    fn entries_are_checked() {
        assert_eq!(
            parse_entry(r#" "C:\Users\me\a.txt" "#).as_deref(),
            Ok(r"C:\Users\me\a.txt")
        );
        assert_eq!(
            parse_entry(r"\\server\share").as_deref(),
            Ok(r"\\server\share")
        );
        assert_eq!(parse_entry("https://x.dev").as_deref(), Ok("https://x.dev"));
        assert!(parse_entry("https://x .dev").is_err());
        assert!(parse_entry("notepad").is_err());
        assert!(parse_entry("  ").is_err());
    }

    #[test]
    fn search_ranks_the_best_first() {
        let names = [
            "Visual Studio Code",
            "Discord",
            "Color picker",
            "Downloads",
            "vscode",
        ];
        assert_eq!(rank("", &names), [0, 1, 2, 3, 4]);
        assert_eq!(rank("d", &names), [1, 3, 0, 4]);
        assert_eq!(rank("code", &names), [0, 4]);
        assert_eq!(rank("vsc", &names), [4, 0]);
        assert!(rank("zzz", &names).is_empty());
    }
}

#[cfg(test)]
mod picker_tests {
    use crate::{BarItemData, CommandBar};
    use slint::{
        ComponentHandle, VecModel,
        platform::{Key, WindowEvent},
    };
    use std::{cell::Cell, rc::Rc};

    #[test]
    fn windows_only_keeps_the_query_and_wraps_keyboard_selection() {
        i_slint_backend_testing::init_no_event_loop();
        let bar = CommandBar::new().unwrap();
        bar.set_query("notes".into());
        bar.set_items(Rc::new(VecModel::from(vec![BarItemData::default(); 3])).into());
        let searches = Rc::new(Cell::new(0));
        let count = searches.clone();
        bar.on_searched(move |query| {
            assert_eq!(query, "notes");
            count.set(count.get() + 1);
        });
        bar.show().unwrap();
        let down = |key: Key| {
            bar.window()
                .dispatch_event(WindowEvent::KeyPressed { text: key.into() })
        };
        let up = |key: Key| {
            bar.window()
                .dispatch_event(WindowEvent::KeyReleased { text: key.into() })
        };
        let tab = || {
            down(Key::Tab);
            up(Key::Tab);
        };
        let switch = || {
            down(Key::Control);
            tab();
            up(Key::Control);
        };
        switch();
        assert!(bar.get_windows_only());
        down(Key::Shift);
        tab();
        up(Key::Shift);
        assert_eq!(bar.get_selected(), 2);
        tab();
        assert_eq!(bar.get_selected(), 0);
        switch();
        assert!(!bar.get_windows_only());
        assert_eq!(bar.get_query(), "notes");
        assert_eq!(searches.get(), 2);
        bar.hide().unwrap();
    }
}
