// SPDX-License-Identifier: GPL-3.0-or-later
//! Walking folders without ever following a link: finding, measuring and
//! deleting.

use std::collections::HashSet;
use std::fs::{self, Metadata};
use std::os::windows::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::SystemTime;

use crate::places::{Env, places};
use crate::rules::{Here, project_junk};
use crate::{Event, Found, Group};

const READONLY: u32 = 0x1;
const HIDDEN: u32 = 0x2;
const SYSTEM: u32 = 0x4;
const DIRECTORY: u32 = 0x10;
/// Symbolic links, junctions and cloud placeholders: never walked into.
const REPARSE: u32 = 0x400;
const DEPTH: usize = 16;

fn is_link(meta: &Metadata) -> bool {
    meta.file_attributes() & REPARSE != 0
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Size {
    pub bytes: u64,
    pub files: u64,
    pub newest: Option<SystemTime>,
}

/// Everything under `path`, links not followed.
pub fn measure(path: &Path, cancel: &AtomicBool) -> Size {
    let mut size = Size::default();
    let mut stack = vec![path.to_path_buf()];
    while let Some(dir) = stack.pop() {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(meta) = entry.metadata() else { continue };
            if is_link(&meta) {
                continue;
            }
            if meta.is_dir() {
                stack.push(entry.path());
            } else {
                size.bytes += meta.len();
                size.files += 1;
                if let Ok(when) = meta.modified() {
                    size.newest = size.newest.max(Some(when));
                }
            }
        }
    }
    size
}

/// Folders a scan never walks into, by name, anywhere.
const SKIP: [&str; 22] = [
    ".git",
    // Tools' own settings and plugins, not projects.
    ".config",
    ".local",
    "appdata",
    "$recycle.bin",
    "system volume information",
    ".cargo",
    ".rustup",
    ".nuget",
    ".m2",
    "scoop",
    ".vscode",
    ".vscode-insiders",
    ".cursor",
    ".conda",
    "anaconda3",
    "miniconda3",
    ".pyenv",
    ".bun",
    ".deno",
    // Not build output we can vouch for, and huge: never walked into.
    "node_modules",
    ".cache",
];

/// Folders a scan never walks into when they sit at a drive's top.
const SKIP_AT_TOP: [&str; 7] = [
    "windows",
    "program files",       // safety-allow: a folder the scan refuses to enter
    "program files (x86)", // safety-allow: a folder the scan refuses to enter
    "programdata",         // safety-allow: a folder the scan refuses to enter
    "recovery",
    "perflogs",
    "$winreagent",
];

/// Look through the known caches, then every project under `roots`.
pub fn scan(roots: &[PathBuf], env: &Env, cancel: &AtomicBool, mut on: impl FnMut(Event)) {
    let known = places(env);
    for place in &known {
        if cancel.load(Ordering::Relaxed) {
            return;
        }
        let Ok(meta) = fs::symlink_metadata(&place.path) else {
            continue;
        };
        if !meta.is_dir() || is_link(&meta) {
            continue;
        }
        on(Event::Looking {
            dirs: 0,
            at: place.path.clone(),
        });
        let size = measure(&place.path, cancel);
        if size.files > 0 {
            on(Event::Found(Found {
                group: place.group,
                label: place.label.to_string(),
                owner: String::new(),
                path: place.path.clone(),
                bytes: size.bytes,
                files: size.files,
                changed: size.newest,
                shared: false,
            }));
        }
    }
    let known: HashSet<String> = known
        .iter()
        .map(|p| p.path.to_string_lossy().to_lowercase())
        .collect();
    let mut dirs = 0u64;
    for root in outermost(roots) {
        let mut stack = vec![(root, 0usize, false)];
        while let Some((dir, depth, in_repo)) = stack.pop() {
            if cancel.load(Ordering::Relaxed) {
                return;
            }
            dirs += 1;
            if dirs.is_multiple_of(256) {
                on(Event::Looking {
                    dirs,
                    at: dir.clone(),
                });
            }
            let Ok(entries) = fs::read_dir(&dir) else {
                continue;
            };
            let mut names = Vec::new();
            let mut subdirs = Vec::new();
            let mut changed = None;
            let mut program = false;
            for entry in entries.flatten() {
                let Ok(meta) = entry.metadata() else { continue };
                let name = entry.file_name().to_string_lossy().to_lowercase();
                if meta.is_dir() {
                    if !is_link(&meta) {
                        subdirs.push((entry.path(), name.clone(), meta.file_attributes()));
                    }
                } else {
                    changed = changed.max(meta.modified().ok());
                    program |= name.ends_with(".exe") || name.ends_with(".dll");
                }
                names.push(name);
            }
            let in_repo = in_repo || names.iter().any(|n| n == ".git");
            // An installed program's folder, not a project: leave it alone.
            if depth > 0 && program && !in_repo {
                continue;
            }
            let here = Here {
                siblings: &names,
                in_repo,
            };
            let owner = dir.file_name().map_or_else(
                || dir.to_string_lossy().into_owned(),
                |n| n.to_string_lossy().into_owned(),
            );
            let top = dir.parent().is_none();
            for (path, name, attributes) in subdirs {
                let inside = |n: &str| path.join(n).exists();
                if let Some(label) = project_junk(&name, &here, &inside) {
                    let size = measure(&path, cancel);
                    on(Event::Found(Found {
                        group: Group::Project,
                        label: label.to_string(),
                        owner: owner.clone(),
                        shared: label == "node_modules" && path.join(".pnpm").exists(),
                        path,
                        bytes: size.bytes,
                        files: size.files,
                        changed,
                    }));
                    continue;
                }
                let hidden_system = attributes & (HIDDEN | SYSTEM) == HIDDEN | SYSTEM;
                if depth + 1 >= DEPTH
                    || hidden_system
                    || SKIP.contains(&name.as_str())
                    || (top && SKIP_AT_TOP.contains(&name.as_str()))
                    || known.contains(&path.to_string_lossy().to_lowercase())
                {
                    continue;
                }
                stack.push((path, depth + 1, in_repo));
            }
        }
    }
}

/// The roots, without any that sit inside another.
fn outermost(roots: &[PathBuf]) -> Vec<PathBuf> {
    let key = |p: &Path| {
        let mut s = p.to_string_lossy().to_lowercase();
        if !s.ends_with('\\') {
            s.push('\\');
        }
        s
    };
    let mut out: Vec<PathBuf> = Vec::new();
    for root in roots {
        let k = key(root);
        let covered = roots
            .iter()
            .any(|other| other != root && k.starts_with(&key(other)) && key(other) != k);
        let twice = out.iter().any(|o| key(o) == k);
        if !covered && !twice {
            out.push(root.clone());
        }
    }
    out
}

/// A path the cleaner may delete: a full path at least three folders deep,
/// so never a drive, a user folder or a top-level folder.
pub fn deletable(path: &Path) -> bool {
    path.is_absolute()
        && path
            .components()
            .filter(|c| matches!(c, Component::Normal(_)))
            .count()
            >= 3
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Deleted {
    pub freed: u64,
    /// Files Windows would not delete: open in an app, or protected.
    pub failed: u64,
}

/// Delete `path` and everything in it, permanently. A link inside (pnpm's
/// junctions, a symlink) is removed itself; what it points at is untouched.
/// Files that cannot go are counted and left; the rest still goes.
pub fn delete(path: &Path, cancel: &AtomicBool, mut progress: impl FnMut(u64)) -> Deleted {
    let mut done = Deleted::default();
    if !deletable(path) {
        done.failed = 1;
        return done;
    }
    let Ok(meta) = fs::symlink_metadata(path) else {
        return done;
    };
    if is_link(&meta) {
        if remove_link(path, &meta).is_err() {
            done.failed += 1;
        }
        return done;
    }
    let mut stack = vec![(path.to_path_buf(), false)];
    let mut since = 0u64;
    while let Some((dir, emptied)) = stack.pop() {
        if emptied {
            let _ = fs::remove_dir(&dir);
            continue;
        }
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        stack.push((dir.clone(), true));
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = entry.metadata() else {
                done.failed += 1;
                continue;
            };
            if is_link(&meta) {
                if remove_link(&path, &meta).is_err() {
                    done.failed += 1;
                }
            } else if meta.is_dir() {
                stack.push((path, false));
            } else {
                if meta.file_attributes() & READONLY != 0 {
                    let mut perms = meta.permissions();
                    #[allow(clippy::permissions_set_readonly_false)]
                    perms.set_readonly(false);
                    let _ = fs::set_permissions(&path, perms);
                }
                if fs::remove_file(&path).is_ok() {
                    done.freed += meta.len();
                } else {
                    done.failed += 1;
                }
                since += 1;
                if since >= 2000 {
                    since = 0;
                    progress(done.freed);
                }
            }
        }
    }
    done
}

/// Removes the link itself: a folder link with `remove_dir`, which on
/// Windows unlinks a junction or symlink without touching its target.
fn remove_link(path: &Path, meta: &Metadata) -> std::io::Result<()> {
    // `is_dir` is false for a link; the attribute says what it was made as.
    if meta.file_attributes() & DIRECTORY != 0 {
        fs::remove_dir(path)
    } else {
        fs::remove_file(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Tree(PathBuf);

    impl Tree {
        fn new(name: &str) -> Tree {
            let root =
                std::env::temp_dir().join(format!("zeta-cleaner-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            fs::create_dir_all(&root).unwrap();
            Tree(root)
        }
        fn file(&self, rel: &str, bytes: usize) -> PathBuf {
            let path = self.0.join(rel);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, vec![b'x'; bytes]).unwrap();
            path
        }
        fn env(&self) -> Env {
            let none = self.0.join("no-caches");
            Env {
                home: none.clone(),
                local: none.clone(),
                roaming: none.clone(),
                temp: none.clone(),
                program_data: none.clone(),
                cargo_home: none.clone(),
                scoop: none.clone(),
                gopath: none,
                npm_roots: Vec::new(),
            }
        }
    }

    impl Drop for Tree {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn junction(link: &Path, target: &Path) {
        use std::os::windows::process::CommandExt;
        let status = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .stdout(std::process::Stdio::null())
            .creation_flags(0x0800_0000)
            .status()
            .unwrap();
        assert!(status.success());
    }

    #[test]
    fn a_scan_finds_build_folders_but_not_programs_or_lookalikes() {
        let t = Tree::new("scan");
        t.file("web/package.json", 2);
        t.file("web/package-lock.json", 2);
        t.file("web/node_modules/a/index.js", 10);
        t.file("web/node_modules/a/node_modules/b/index.js", 5);
        t.file("rust/Cargo.toml", 2);
        t.file("rust/target/CACHEDIR.TAG", 1);
        t.file("rust/target/debug/app.exe", 7);
        t.file("plain/target/notes.txt", 3);
        t.file("Tool/tool.exe", 1);
        t.file("Tool/resources/app/package.json", 1);
        t.file("Tool/resources/app/package-lock.json", 1);
        t.file("Tool/resources/app/node_modules/x.js", 1);
        let mut found = Vec::new();
        scan(
            std::slice::from_ref(&t.0),
            &t.env(),
            &AtomicBool::new(false),
            |e| {
                if let Event::Found(f) = e {
                    found.push(f);
                }
            },
        );
        found.sort_by(|a, b| a.path.cmp(&b.path));
        let names: Vec<_> = found
            .iter()
            .map(|f| (f.owner.as_str(), f.label.as_str(), f.bytes))
            .collect();
        assert_eq!(
            names,
            [
                ("rust", "Rust build (target)", 8),
                ("web", "node_modules", 15)
            ]
        );
        assert!(found[1].changed.is_some());
    }

    #[test]
    fn deleting_removes_links_but_never_what_they_point_at() {
        let t = Tree::new("delete");
        let keep = t.file("outside/keep.txt", 4);
        t.file("web/node_modules/a/index.js", 10);
        let ro = t.file("web/node_modules/a/readonly.txt", 6);
        let mut perms = fs::metadata(&ro).unwrap().permissions();
        perms.set_readonly(true);
        fs::set_permissions(&ro, perms).unwrap();
        let modules = t.0.join("web").join("node_modules");
        junction(&modules.join("linked"), &t.0.join("outside"));
        let size = measure(&modules, &AtomicBool::new(false));
        assert_eq!(size.bytes, 16, "a link is not counted");
        let done = delete(&modules, &AtomicBool::new(false), |_| {});
        assert_eq!(
            done,
            Deleted {
                freed: 16,
                failed: 0
            }
        );
        assert!(!modules.exists());
        assert!(keep.exists(), "the junction's target survives");
        assert!(!deletable(Path::new("C:\\Users")));
        assert!(!deletable(Path::new("relative\\a\\b")));
        assert!(deletable(Path::new("E:\\Projects\\web\\node_modules")));
    }

    #[test]
    fn inner_roots_are_walked_once() {
        let roots = [
            PathBuf::from("C:\\Users\\me"),
            PathBuf::from("C:\\Users\\me\\code"),
            PathBuf::from("E:\\"),
            PathBuf::from("e:\\"),
        ];
        assert_eq!(
            outermost(&roots),
            [PathBuf::from("C:\\Users\\me"), PathBuf::from("E:\\")]
        );
    }

    /// Read-only: prints what a scan of this PC finds.
    #[test]
    #[ignore = "reads this PC's folders; run with --ignored --nocapture"]
    fn live_scan_of_this_pc() {
        let env = Env::from_system().unwrap();
        let mut roots = vec![env.home.clone()];
        roots.extend(
            ["D:\\", "E:\\", "F:\\"]
                .iter()
                .map(PathBuf::from)
                .filter(|p| p.exists()),
        );
        let started = std::time::Instant::now();
        let mut found = Vec::new();
        let mut dirs = 0;
        scan(&roots, &env, &AtomicBool::new(false), |e| match e {
            Event::Found(f) => found.push(f),
            Event::Looking { dirs: d, .. } => dirs = dirs.max(d),
        });
        found.sort_by_key(|f| std::cmp::Reverse(f.bytes));
        let total: u64 = found.iter().map(|f| f.bytes).sum();
        println!(
            "{} found, {} MB, {dirs} folders, {:?}",
            found.len(),
            total >> 20,
            started.elapsed()
        );
        for f in found.iter().take(60) {
            println!(
                "{:>8} MB  {:?}  {:<26} {}",
                f.bytes >> 20,
                f.group,
                f.label,
                f.path.display()
            );
        }
    }
}
