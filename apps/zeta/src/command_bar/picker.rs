// SPDX-License-Identifier: GPL-3.0-or-later
use super::{Act, Choice, Look, OpenWindow, Path, choice};

fn program(w: &OpenWindow) -> Option<&str> {
    Path::new(w.path.as_deref()?)
        .file_stem()?
        .to_str()
        .filter(|s| !s.eq_ignore_ascii_case("ApplicationFrameHost"))
}

pub(super) fn window_choice(w: &OpenWindow) -> Choice {
    let mut detail = "Window".to_string();
    if let Some(name) = program(w) {
        detail.push_str("  ·  ");
        detail.push_str(name);
    }
    if let Some(display) = w.display {
        detail.push_str(&format!("  ·  Display {display}"));
    }
    Choice {
        look: w.path.clone().map_or(Look::Glyph, Look::Cached),
        ..choice(&w.title, detail, "\u{E737}", Act::Window(w.handle))
    }
}

pub(super) fn matches(query: &str, windows: &[OpenWindow], current: Option<isize>) -> Vec<Choice> {
    if query.trim().is_empty() {
        let mut ordered: Vec<_> = windows.iter().collect();
        ordered.sort_by_key(|w| Some(w.handle) == current);
        return ordered.into_iter().map(window_choice).collect();
    }
    let search: Vec<_> = windows
        .iter()
        .map(|w| {
            let mut text = format!("{} {}", w.title, program(w).unwrap_or_default());
            if let Some(display) = w.display {
                text.push_str(&format!(" Display {display}"));
            }
            text
        })
        .collect();
    zeta_ui::launcher::rank(query, &search)
        .into_iter()
        .map(|i| window_choice(&windows[i]))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(handle: isize, title: &str, path: &str, display: usize) -> OpenWindow {
        OpenWindow {
            handle,
            title: title.into(),
            pid: 1,
            path: Some(path.into()),
            display: Some(display),
        }
    }

    #[test]
    fn another_window_is_first_but_all_remain_reachable() {
        let windows: Vec<_> = (1..=45)
            .map(|handle| window(handle, "Untitled", "Editor.exe", 1))
            .collect();
        let choices = matches("", &windows, Some(1));
        assert_eq!(choices.len(), 45);
        assert_eq!(choices[0].act, Act::Window(2));
        assert_eq!(choices.last().unwrap().act, Act::Window(1));
        assert!(matches("", &[], None).is_empty());
    }

    #[test]
    fn filters_by_app_title_or_display_and_never_offers_a_web_search() {
        let windows = [
            window(11, "Chat", "Discord.exe", 1),
            window(22, "notes.rs", "Code.exe", 2),
        ];
        for (query, handle) in [("discord", 11), ("notes", 22), ("Display 2", 22)] {
            let found = matches(query, &windows, Some(11));
            assert_eq!(found.len(), 1);
            assert_eq!(found[0].act, Act::Window(handle));
        }
        assert!(matches("2 + 2", &windows, None).is_empty());
        assert!(matches("nothing here", &windows, None).is_empty());
    }
}
