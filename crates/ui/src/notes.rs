// SPDX-License-Identifier: GPL-3.0-or-later
//! Release notes shown on Home, parsed from the repo-root `release-notes.md`.

pub const NOTES: &str = include_str!("../../../release-notes.md");

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    pub bullets: Vec<String>,
}

/// Releases in file order (newest first); `## x.y.z` starts one, `- ` lines are bullets.
pub fn parse_notes(md: &str) -> Vec<Release> {
    let mut out: Vec<Release> = Vec::new();
    for line in md.lines() {
        let line = line.trim();
        if let Some(version) = line.strip_prefix("## ") {
            out.push(Release {
                version: version.trim().to_string(),
                bullets: Vec::new(),
            });
        } else if let Some(bullet) = line.strip_prefix("- ")
            && let Some(release) = out.last_mut()
        {
            release.bullets.push(bullet.trim().to_string());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_notes_newest_first() {
        let md = "# Notes\n\n## 0.2.0\n\n- Newer thing\n- Another\n\n## 0.1.0\n- First\n";
        let rel = parse_notes(md);
        assert_eq!(rel.len(), 2);
        assert_eq!(rel[0].version, "0.2.0");
        assert_eq!(rel[0].bullets, ["Newer thing", "Another"]);
        assert_eq!(rel[1].version, "0.1.0");
        assert_eq!(rel[1].bullets, ["First"]);
    }

    #[test]
    fn shipped_notes_start_with_this_version() {
        let newest = &parse_notes(NOTES)[0];
        assert_eq!(newest.version, env!("CARGO_PKG_VERSION"));
        assert!(!newest.bullets.is_empty());
    }
}
