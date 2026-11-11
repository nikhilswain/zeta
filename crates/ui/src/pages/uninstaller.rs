// SPDX-License-Identifier: GPL-3.0-or-later
//! Uninstaller page: installed apps and packages, searched, filtered by where
//! they came from and sorted.

use std::time::SystemTime;

use zeta_cleaner::{Installed, Remove, Source};

use crate::pages::cleaner::{age_text, size_text};

/// The sort menu, in order.
pub const SORTS: [&str; 4] = ["Biggest first", "Newest first", "Oldest first", "Name"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppRow {
    pub title: String,
    pub detail: String,
    pub size: String,
    pub can_open: bool,
    /// Removing it needs administrator rights: the page offers its command.
    pub admin: bool,
}

/// The source menu: "All", then each source that has something.
pub fn source_menu(items: &[Installed]) -> (Vec<String>, Vec<Option<Source>>) {
    let mut labels = vec![format!("All ({})", items.len())];
    let mut sources = vec![None];
    for source in Source::ALL {
        let count = items.iter().filter(|i| i.source == source).count();
        if count > 0 {
            labels.push(format!("{} ({count})", source.label()));
            sources.push(Some(source));
        }
    }
    (labels, sources)
}

/// Indices into `items` to show.
pub fn view(items: &[Installed], query: &str, source: Option<Source>, sort: usize) -> Vec<usize> {
    let query = query.trim().to_lowercase();
    let mut out: Vec<usize> = (0..items.len())
        .filter(|&i| source.is_none_or(|s| items[i].source == s))
        .filter(|&i| {
            let item = &items[i];
            query.is_empty()
                || item.name.to_lowercase().contains(&query)
                || item.publisher.to_lowercase().contains(&query)
                || item.id.to_lowercase().contains(&query)
        })
        .collect();
    let name = |i: usize| items[i].name.to_lowercase();
    match sort {
        0 => out.sort_by(|&a, &b| {
            items[b]
                .bytes
                .cmp(&items[a].bytes)
                .then(name(a).cmp(&name(b)))
        }),
        1 => out.sort_by(|&a, &b| {
            items[b]
                .installed
                .cmp(&items[a].installed)
                .then(name(a).cmp(&name(b)))
        }),
        // Unknown dates last, not first.
        2 => out.sort_by(|&a, &b| {
            let key = |i: usize| (items[i].installed.is_none(), items[i].installed);
            key(a).cmp(&key(b)).then(name(a).cmp(&name(b)))
        }),
        _ => out.sort_by_key(|&i| name(i)),
    }
    out
}

pub fn row(item: &Installed, now: SystemTime) -> AppRow {
    let mut parts = vec![item.source.label().to_string()];
    if !item.version.is_empty() {
        parts.push(item.version.clone());
    }
    if !item.publisher.is_empty() {
        parts.push(item.publisher.clone());
    }
    if item.installed.is_some() {
        parts.push(format!("installed {}", age_text(item.installed, now)));
    }
    AppRow {
        title: item.name.clone(),
        detail: parts.join("  ·  "),
        size: item.bytes.map_or_else(String::new, size_text),
        can_open: item.location.is_some(),
        admin: matches!(item.remove, Remove::Admin(_)),
    }
}

/// What the page asks before removing `item`.
pub fn question(item: &Installed) -> String {
    match &item.remove {
        Remove::Uninstaller { .. } => format!(
            "Uninstall {}? Its own uninstaller opens, and Windows may ask for your permission.",
            item.name
        ),
        Remove::Command { program, args } => {
            let shown: Vec<&str> = args
                .iter()
                .map(String::as_str)
                .filter(|a| *a != "/C")
                .collect();
            let shown = if program == "cmd" {
                shown.join(" ")
            } else {
                format!("{program} {}", shown.join(" "))
            };
            format!(
                "Uninstall {}? Zeta runs \u{201c}{shown}\u{201d}.",
                item.name
            )
        }
        Remove::Admin(command) => format!(
            "{} came from Chocolatey, which needs administrator rights to uninstall, and Zeta never takes them. Copy the command and run it in a terminal opened as administrator: {command}",
            item.name
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::time::Duration;

    fn item(source: Source, name: &str, mb: Option<u64>, days: Option<u64>) -> Installed {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1000 * 86_400);
        Installed {
            source,
            id: name.to_lowercase(),
            name: name.into(),
            version: "1.0".into(),
            publisher: String::new(),
            bytes: mb.map(|m| m << 20),
            installed: days.map(|d| now - Duration::from_secs(d * 86_400)),
            location: Some(PathBuf::from("C:\\x")),
            remove: match source {
                Source::Chocolatey => {
                    Remove::Admin(format!("choco uninstall {} -y", name.to_lowercase()))
                }
                Source::Npm => Remove::Command {
                    program: "cmd".into(),
                    args: ["/C", "npm", "uninstall", "-g", name]
                        .map(String::from)
                        .to_vec(),
                },
                _ => Remove::Uninstaller {
                    program: "u.exe".into(),
                    args: String::new(),
                },
            },
        }
    }

    #[test]
    fn views_filter_and_sort() {
        let items = [
            item(Source::Windows, "Zoom", Some(300), Some(400)),
            item(Source::Chocolatey, "Git", Some(100), Some(20)),
            item(Source::Npm, "typescript", Some(50), None),
            item(Source::Windows, "Blender", None, Some(5)),
        ];
        assert_eq!(view(&items, "", None, 0), [0, 1, 2, 3]);
        assert_eq!(view(&items, "", None, 1), [3, 1, 0, 2]);
        assert_eq!(view(&items, "", None, 2), [0, 1, 3, 2]);
        assert_eq!(view(&items, "", None, 3), [3, 1, 2, 0]);
        assert_eq!(view(&items, "", Some(Source::Windows), 3), [3, 0]);
        assert_eq!(view(&items, "TYPE", None, 0), [2]);
        let (labels, sources) = source_menu(&items);
        assert_eq!(
            labels,
            [
                "All (4)",
                "Windows app (2)",
                "Chocolatey (1)",
                "npm global (1)"
            ]
        );
        assert_eq!(sources[2], Some(Source::Chocolatey));
    }

    #[test]
    fn rows_and_questions_say_what_happens() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1000 * 86_400);
        let git = item(Source::Chocolatey, "Git", Some(100), Some(60));
        let r = row(&git, now);
        assert_eq!(r.detail, "Chocolatey  ·  1.0  ·  installed 2 months ago");
        assert_eq!(r.size, "100 MB");
        assert!(r.admin);
        assert!(question(&git).ends_with("choco uninstall git -y"));
        let ts = item(Source::Npm, "typescript", None, None);
        assert_eq!(row(&ts, now).size, "");
        assert_eq!(
            question(&ts),
            "Uninstall typescript? Zeta runs \u{201c}npm uninstall -g typescript\u{201d}."
        );
    }
}
