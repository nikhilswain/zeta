// SPDX-License-Identifier: GPL-3.0-or-later
//! Cleaner: finds what developer tools leave behind and can make again
//! (project build folders, download caches, installer leftovers), measures
//! it, and deletes it permanently without ever following a link out.

mod installed;
mod places;
mod rules;
mod walk;

use std::path::PathBuf;
use std::time::SystemTime;

pub use installed::{Installed, Remove, Source, WinEntry, packages, split_uninstall, windows_app};
pub use places::{Env, Place, default_roots, places};
pub use rules::{Here, project_junk};
pub use walk::{Deleted, Size, deletable, delete, measure, scan};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Group {
    /// Build output inside a project: node_modules, target, .venv.
    Project,
    /// A tool's download or build cache.
    Cache,
    /// What package managers keep after installing: installers, failed installs.
    Installer,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub group: Group,
    /// What it is: "node_modules", "npm cache", "winget downloads".
    pub label: String,
    /// The project folder's name; empty for caches.
    pub owner: String,
    pub path: PathBuf,
    pub bytes: u64,
    pub files: u64,
    /// The project's own files' last change, or a cache's newest file.
    pub changed: Option<SystemTime>,
    /// pnpm: files hard-linked from its shared store, so deleting frees less.
    pub shared: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// Still looking: folders read so far, and where.
    Looking {
        dirs: u64,
        at: PathBuf,
    },
    Found(Found),
}
