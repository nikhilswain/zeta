// SPDX-License-Identifier: GPL-3.0-or-later
//! Things dropped on the shelf that are not files yet (a picture or a link
//! dragged from a browser, selected text) are kept as files in a folder the
//! shelf owns, so they can be dragged out again like any other file.

use std::io;
use std::path::{Path, PathBuf};

/// A file name Windows accepts, from whatever the source called it.
pub fn safe_name(name: &str) -> String {
    const LIMIT: usize = 120;
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => ' ',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    let mut name = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    name = name.trim_matches(|c| c == '.' || c == ' ').to_string();
    if name.chars().count() > LIMIT {
        let (stem, ext) = split_ext(&name);
        let keep = LIMIT.saturating_sub(ext.chars().count());
        name = stem.chars().take(keep).collect::<String>() + ext;
    }
    if name.is_empty() {
        return "Dropped item".into();
    }
    let stem = split_ext(&name).0.to_ascii_uppercase();
    let reserved = ["CON", "PRN", "AUX", "NUL"].contains(&stem.as_str())
        || ((stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.len() == 4
            && stem.as_bytes()[3].is_ascii_digit());
    if reserved {
        let (stem, ext) = split_ext(&name);
        name = format!("{stem} item{ext}");
    }
    name
}

/// "cat.png" -> ("cat", ".png"); a name without a dot has no extension.
fn split_ext(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(dot) if dot > 0 => name.split_at(dot),
        _ => (name, ""),
    }
}

/// Write `bytes` into `dir` as `name`, numbering it when the name is taken.
pub fn keep(dir: &Path, name: &str, bytes: &[u8]) -> io::Result<PathBuf> {
    use std::io::Write as _;
    std::fs::create_dir_all(dir)?;
    let name = safe_name(name);
    let (stem, ext) = split_ext(&name);
    for n in 1..10_000 {
        let candidate = if n == 1 {
            dir.join(&name)
        } else {
            dir.join(format!("{stem} ({n}){ext}"))
        };
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(mut file) => {
                if let Err(err) = file.write_all(bytes) {
                    drop(file);
                    let _ = std::fs::remove_file(&candidate);
                    return Err(err);
                }
                return Ok(candidate);
            }
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err),
        }
    }
    Err(io::Error::other("no free name"))
}

/// An internet shortcut for a dropped link: its file name and contents.
pub fn link_file(url: &str, title: Option<&str>) -> (String, Vec<u8>) {
    let host = || {
        let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
        rest.split(['/', '?', '#'])
            .next()
            .unwrap_or(rest)
            .to_string()
    };
    let label = title
        .map(str::trim)
        .filter(|title| !title.is_empty())
        .map_or_else(host, str::to_string);
    let name = format!("{}.url", safe_name(&label));
    let body = format!("[InternetShortcut]\r\nURL={url}\r\n");
    (name, body.into_bytes())
}

/// A text file for dropped text, named after its first words.
pub fn text_file(text: &str) -> (String, Vec<u8>) {
    let words = text
        .split_whitespace()
        .take(6)
        .collect::<Vec<_>>()
        .join(" ");
    let stem = if words.is_empty() {
        "Text".to_string()
    } else {
        safe_name(&words)
    };
    (format!("{stem}.txt"), text.as_bytes().to_vec())
}

/// The shelf made this file itself, so removing the item may delete it.
pub fn is_kept(path: &Path, dir: &Path) -> bool {
    let lower = |p: &Path| p.to_string_lossy().replace('/', "\\").to_lowercase();
    path.parent()
        .is_some_and(|parent| lower(parent) == lower(dir))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_lose_what_windows_refuses() {
        assert_eq!(safe_name("a/b\\c:d*e?f\"g<h>i|j"), "a b c d e f g h i j");
        assert_eq!(safe_name("  report.pdf. "), "report.pdf");
        assert_eq!(safe_name("tab\there"), "tab here");
        assert_eq!(safe_name("..."), "Dropped item");
        assert_eq!(safe_name(""), "Dropped item");
        assert!(safe_name(&"x".repeat(400)).chars().count() <= 120);
        assert_eq!(safe_name("CON"), "CON item", "reserved device names");
    }

    #[test]
    fn keeping_numbers_a_taken_name() {
        let dir = std::env::temp_dir().join(format!("zeta-keep-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let first = keep(&dir, "cat.png", b"one").unwrap();
        let second = keep(&dir, "cat.png", b"two").unwrap();
        let third = keep(&dir, "cat.png", b"three").unwrap();
        assert_eq!(first.file_name().unwrap(), "cat.png");
        assert_eq!(second.file_name().unwrap(), "cat (2).png");
        assert_eq!(third.file_name().unwrap(), "cat (3).png");
        assert_eq!(std::fs::read(&second).unwrap(), b"two");
        assert!(is_kept(&second, &dir));
        assert!(!is_kept(Path::new("C:/Users/me/cat.png"), &dir));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn links_become_internet_shortcuts() {
        let (name, body) = link_file("https://example.com/a?b=1", Some("Example: home"));
        assert_eq!(name, "Example home.url");
        assert_eq!(
            String::from_utf8(body).unwrap(),
            "[InternetShortcut]\r\nURL=https://example.com/a?b=1\r\n"
        );
        let (name, _) = link_file("https://www.rust-lang.org/learn", None);
        assert_eq!(name, "www.rust-lang.org.url");
    }

    #[test]
    fn text_is_named_after_its_first_words() {
        let (name, body) = text_file("  Meet at the north gate at nine, bring the keys\nthanks");
        assert_eq!(name, "Meet at the north gate at.txt");
        assert_eq!(
            String::from_utf8(body).unwrap(),
            "  Meet at the north gate at nine, bring the keys\nthanks"
        );
        assert_eq!(text_file("   ").0, "Text.txt");
    }
}
