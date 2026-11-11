// SPDX-License-Identifier: GPL-3.0-or-later
//! Cleaner page: what a scan found, as three lists, biggest first.

use std::collections::HashSet;
use std::path::PathBuf;
use std::time::SystemTime;

use zeta_cleaner::{Found, Group};

/// "Untouched" means no change to the project's own files in this many days.
pub const OLD_DAYS: u64 = 30;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CleanRow {
    pub path: PathBuf,
    pub title: String,
    pub detail: String,
    pub size: String,
    pub checked: bool,
}

fn days_since(changed: Option<SystemTime>, now: SystemTime) -> Option<u64> {
    changed.map(|c| now.duration_since(c).map_or(0, |d| d.as_secs() / 86_400))
}

/// Indices into `found` for one group, biggest first; with `old_only`,
/// projects changed in the last [`OLD_DAYS`] days are left out.
pub fn section(found: &[Found], group: Group, old_only: bool, now: SystemTime) -> Vec<usize> {
    let mut out: Vec<usize> = (0..found.len())
        .filter(|&i| found[i].group == group)
        .filter(|&i| {
            !old_only
                || group != Group::Project
                || days_since(found[i].changed, now).is_none_or(|d| d >= OLD_DAYS)
        })
        .collect();
    out.sort_by_key(|&i| std::cmp::Reverse(found[i].bytes));
    out
}

pub fn row(f: &Found, checked: bool, now: SystemTime) -> CleanRow {
    let age = age_text(f.changed, now);
    let (title, detail) = match f.group {
        Group::Project => {
            let project = f
                .path
                .parent()
                .map_or_else(String::new, |p| p.display().to_string());
            let mut detail = format!("{}  ·  {project}  ·  changed {age}", f.label);
            if f.shared {
                detail.push_str("  ·  shares files with the pnpm store, so frees less");
            }
            (f.owner.clone(), detail)
        }
        _ => (
            f.label.clone(),
            format!("{}  ·  last used {age}", f.path.display()),
        ),
    };
    CleanRow {
        path: f.path.clone(),
        title,
        detail,
        size: size_text(f.bytes),
        checked,
    }
}

pub fn size_text(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    let b = bytes as f64;
    if b < KB * KB {
        format!("{} KB", (b / KB).ceil() as u64)
    } else if b < KB * KB * KB {
        format!("{:.0} MB", b / KB / KB)
    } else {
        format!("{:.1} GB", b / KB / KB / KB)
    }
}

pub fn age_text(changed: Option<SystemTime>, now: SystemTime) -> String {
    let Some(days) = days_since(changed, now) else {
        return "at an unknown time".into();
    };
    let plural = |n: u64, unit: &str| format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" });
    match days {
        0 => "today".into(),
        1 => "yesterday".into(),
        2..30 => plural(days, "day"),
        30..365 => plural(days / 30, "month"),
        _ => plural(days / 365, "year"),
    }
}

/// How many of `indices`, and their size.
pub fn total(found: &[Found], indices: &[usize]) -> (usize, u64) {
    (indices.len(), indices.iter().map(|&i| found[i].bytes).sum())
}

/// The ticked folders still in the list, and their size.
pub fn selected(found: &[Found], checked: &HashSet<PathBuf>) -> (usize, u64) {
    let picked: Vec<usize> = (0..found.len())
        .filter(|&i| checked.contains(&found[i].path))
        .collect();
    total(found, &picked)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    const DAY: u64 = 86_400;

    fn found(
        group: Group,
        owner: &str,
        path: &str,
        mb: u64,
        days_ago: u64,
        now: SystemTime,
    ) -> Found {
        Found {
            group,
            label: if group == Group::Project {
                "node_modules".into()
            } else {
                "npm cache".into()
            },
            owner: owner.into(),
            path: PathBuf::from(path),
            bytes: mb << 20,
            files: 1,
            changed: Some(now - Duration::from_secs(days_ago * DAY)),
            shared: false,
        }
    }

    #[test]
    fn sections_are_biggest_first_and_can_hide_recent_projects() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1000 * DAY);
        let all = [
            found(
                Group::Project,
                "web",
                "E:\\p\\web\\node_modules",
                300,
                2,
                now,
            ),
            found(
                Group::Project,
                "old",
                "E:\\p\\old\\node_modules",
                100,
                90,
                now,
            ),
            found(Group::Cache, "", "C:\\npm-cache", 900, 1, now),
            found(
                Group::Project,
                "big",
                "E:\\p\\big\\node_modules",
                500,
                400,
                now,
            ),
        ];
        assert_eq!(section(&all, Group::Project, false, now), [3, 0, 1]);
        assert_eq!(section(&all, Group::Project, true, now), [3, 1]);
        // The filter is for projects only.
        assert_eq!(section(&all, Group::Cache, true, now), [2]);
        assert_eq!(total(&all, &[3, 1]), (2, 600 << 20));
        let checked: HashSet<PathBuf> =
            [PathBuf::from("C:\\npm-cache"), PathBuf::from("C:\\gone")].into();
        assert_eq!(selected(&all, &checked), (1, 900 << 20));
        let r = row(&all[1], true, now);
        assert_eq!(r.title, "old");
        assert_eq!(
            r.detail,
            "node_modules  ·  E:\\p\\old  ·  changed 3 months ago"
        );
        assert_eq!(r.size, "100 MB");
        assert_eq!(
            row(&all[2], false, now).detail,
            "C:\\npm-cache  ·  last used yesterday"
        );
    }

    #[test]
    fn sizes_and_ages_read_well() {
        assert_eq!(size_text(1), "1 KB");
        assert_eq!(size_text(5 << 20), "5 MB");
        assert_eq!(size_text(3 << 29), "1.5 GB");
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(2000 * DAY);
        let ago = |d: u64| age_text(Some(now - Duration::from_secs(d * DAY)), now);
        assert_eq!(ago(0), "today");
        assert_eq!(ago(5), "5 days ago");
        assert_eq!(ago(45), "1 month ago");
        assert_eq!(ago(800), "2 years ago");
        assert_eq!(age_text(None, now), "at an unknown time");
    }
}
