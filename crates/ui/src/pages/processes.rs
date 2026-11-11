// SPDX-License-Identifier: GPL-3.0-or-later
//! Kill process page: running processes as rows, busiest first, with the
//! ones Windows needs kept out of reach.

use std::collections::HashMap;

/// One process, as read from Windows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcInput {
    pub pid: u32,
    pub parent: u32,
    pub name: String,
    pub path: Option<String>,
    /// Processor time so far, 100 ns units.
    pub cpu_time: u64,
    pub memory: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ProcRow {
    pub name: String,
    /// Every process in the row: one, or all of a grouped app's.
    pub pids: Vec<u32>,
    /// Share of the whole processor since the last read, 0..100.
    pub cpu: f32,
    pub memory: u64,
    pub path: Option<String>,
    /// Windows itself or Zeta: shown, but never ended.
    pub protected: bool,
}

/// Processes Windows cannot run without; ending one would crash or log out
/// the session.
const CRITICAL: [&str; 14] = [
    "system",
    "system idle process",
    "registry",
    "memory compression",
    "secure system",
    "smss.exe",
    "csrss.exe",
    "wininit.exe",
    "winlogon.exe",
    "services.exe",
    "lsass.exe",
    "lsaiso.exe",
    "dwm.exe",
    "fontdrvhost.exe",
];

pub fn protected(pid: u32, name: &str, own: u32) -> bool {
    pid <= 4 || pid == own || CRITICAL.contains(&name.to_lowercase().as_str())
}

/// Rows for `now`, with CPU worked out against the `before` read taken
/// `elapsed_ticks` (100 ns) earlier on `cores` logical processors.
pub fn proc_rows(
    now: &[ProcInput],
    before: &HashMap<u32, u64>,
    elapsed_ticks: u64,
    cores: u32,
    own: u32,
    query: &str,
    grouped: bool,
) -> Vec<ProcRow> {
    let budget = (elapsed_ticks as f64 * f64::from(cores.max(1))).max(1.0);
    let query = query.trim().to_lowercase();
    let mut rows: Vec<ProcRow> = Vec::new();
    let mut by_name: HashMap<String, usize> = HashMap::new();
    for p in now {
        if !query.is_empty()
            && !p.name.to_lowercase().contains(&query)
            && !p.pid.to_string().starts_with(&query)
        {
            continue;
        }
        let used = before
            .get(&p.pid)
            .map_or(0, |was| p.cpu_time.saturating_sub(*was));
        let cpu = if elapsed_ticks == 0 {
            0.0
        } else {
            (used as f64 / budget * 100.0).min(100.0) as f32
        };
        let shielded = protected(p.pid, &p.name, own);
        let key = p.name.to_lowercase();
        if grouped && let Some(&at) = by_name.get(&key) {
            let row = &mut rows[at];
            row.pids.push(p.pid);
            row.cpu += cpu;
            row.memory += p.memory;
            row.protected |= shielded;
            if row.path.is_none() {
                row.path.clone_from(&p.path);
            }
            continue;
        }
        by_name.insert(key, rows.len());
        rows.push(ProcRow {
            name: p.name.clone(),
            pids: vec![p.pid],
            cpu,
            memory: p.memory,
            path: p.path.clone(),
            protected: shielded,
        });
    }
    rows.sort_by(|a, b| {
        b.cpu
            .total_cmp(&a.cpu)
            .then(b.memory.cmp(&a.memory))
            .then(a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    rows
}

/// `root` and everything it started, deepest first, so children cannot be
/// re-parented or restart one another mid-way.
pub fn tree(root: u32, all: &[ProcInput]) -> Vec<u32> {
    let mut order = Vec::new();
    let mut stack = vec![(root, false)];
    while let Some((pid, expanded)) = stack.pop() {
        if expanded {
            order.push(pid);
            continue;
        }
        if order.contains(&pid) || stack.iter().any(|(p, e)| *p == pid && *e) {
            continue;
        }
        stack.push((pid, true));
        for child in all
            .iter()
            .filter(|p| p.parent == pid && p.pid != pid && p.pid != 0)
        {
            stack.push((child.pid, false));
        }
    }
    order
}

pub fn memory_text(bytes: u64) -> String {
    const MB: f64 = 1024.0 * 1024.0;
    let mb = bytes as f64 / MB;
    if mb >= 1024.0 {
        format!("{:.1} GB", mb / 1024.0)
    } else {
        format!("{mb:.0} MB")
    }
}

pub fn cpu_text(cpu: f32) -> String {
    if cpu < 0.05 {
        "0%".into()
    } else if cpu < 10.0 {
        format!("{cpu:.1}%")
    } else {
        format!("{cpu:.0}%")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(pid: u32, parent: u32, name: &str, cpu_time: u64, memory: u64) -> ProcInput {
        ProcInput {
            pid,
            parent,
            name: name.into(),
            path: None,
            cpu_time,
            memory,
        }
    }

    #[test]
    fn rows_are_busiest_first_and_group_by_app() {
        let now = [
            p(10, 1, "chrome.exe", 300, 100),
            p(11, 10, "chrome.exe", 500, 200),
            p(20, 1, "node.exe", 100, 50),
            p(30, 1, "csrss.exe", 0, 10),
            p(99, 1, "zeta.exe", 0, 10),
        ];
        let before: HashMap<u32, u64> = [(10, 100), (11, 100), (20, 0)].into();
        // 1000 ticks on 2 cores: 2000 ticks of budget.
        let flat = proc_rows(&now, &before, 1000, 2, 99, "", false);
        assert_eq!(flat[0].pids, vec![11]);
        assert_eq!(flat[0].cpu, 20.0);
        assert_eq!(flat.len(), 5);
        let grouped = proc_rows(&now, &before, 1000, 2, 99, "", true);
        assert_eq!(grouped[0].name, "chrome.exe");
        assert_eq!(grouped[0].pids, vec![10, 11]);
        assert_eq!(grouped[0].cpu, 30.0);
        assert_eq!(grouped[0].memory, 300);
        assert!(
            grouped
                .iter()
                .find(|r| r.name == "csrss.exe")
                .unwrap()
                .protected
        );
        assert!(
            grouped
                .iter()
                .find(|r| r.name == "zeta.exe")
                .unwrap()
                .protected
        );
        assert!(!grouped[0].protected);
        let found = proc_rows(&now, &before, 1000, 2, 99, "NODE", true);
        assert_eq!(found.len(), 1);
        assert_eq!(
            proc_rows(&now, &before, 1000, 2, 99, "2", false)[0].pids,
            vec![20]
        );
    }

    #[test]
    fn a_tree_ends_children_before_their_parent() {
        let all = [
            p(1, 0, "a", 0, 0),
            p(2, 1, "b", 0, 0),
            p(3, 2, "c", 0, 0),
            p(4, 1, "d", 0, 0),
            p(5, 9, "other", 0, 0),
            // A pid reused as its own parent must not loop.
            p(6, 6, "self", 0, 0),
        ];
        let order = tree(1, &all);
        assert_eq!(order.len(), 4);
        assert_eq!(order.last(), Some(&1));
        let at = |pid| order.iter().position(|p| *p == pid).unwrap();
        assert!(at(3) < at(2));
        assert_eq!(tree(6, &all), vec![6]);
    }

    #[test]
    fn sizes_and_shares_read_well() {
        assert_eq!(memory_text(300 * 1024 * 1024), "300 MB");
        assert_eq!(memory_text(3 * 1024 * 1024 * 1024 / 2), "1.5 GB");
        assert_eq!(cpu_text(0.01), "0%");
        assert_eq!(cpu_text(3.25), "3.2%");
        assert_eq!(cpu_text(42.4), "42%");
    }
}
