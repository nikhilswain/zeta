// SPDX-License-Identifier: GPL-3.0-or-later
//! The Cleaner page's state and callbacks. Scans and deletes run on threads
//! in the app; their news comes back through [`SettingsUi::cleaner_sink`] and
//! lands here even while the settings window is closed.

use std::cell::RefCell;
use std::collections::HashSet;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::SystemTime;

use slint::{ComponentHandle, Weak};
use zeta_cleaner::{Found, Group};

use super::{SettingsUi, model};
use crate::pages::cleaner::{row, section, size_text, total};
use crate::{CleanRowData, SettingsWindow, Sweep};

/// What the Cleaner page asks of the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CleanerAction {
    Scan,
    /// Stop the scan or the delete under way.
    Stop,
    /// The person said yes: delete these, permanently.
    Delete(Vec<PathBuf>),
    AddRoot,
    RemoveRoot(usize),
    /// The folder picker came back with this.
    RootPicked(String),
    Reveal(PathBuf),
}

/// News from a scan or a delete; sent from any thread.
#[derive(Debug, Clone)]
pub enum CleanerNews {
    Looking(String),
    Found(Vec<Found>),
    ScanDone {
        stopped: bool,
    },
    Deleting(String),
    /// Folders now gone, folders left with their new size and file count,
    /// and what to say.
    Deleted {
        gone: Vec<PathBuf>,
        left: Vec<(PathBuf, u64, u64)>,
        notice: String,
    },
}

#[derive(Default)]
struct Clean {
    found: Vec<Found>,
    checked: HashSet<PathBuf>,
    /// Indices into `found` shown in each list.
    lists: [Vec<usize>; 3],
    scanning: bool,
    deleting: bool,
    scanned: bool,
    status: String,
    pending: Option<Vec<PathBuf>>,
    window: Option<Weak<SettingsWindow>>,
}

thread_local! {
    static CLEAN: RefCell<Clean> = RefCell::default();
}

const GROUPS: [Group; 3] = [Group::Project, Group::Cache, Group::Installer];

fn folders(count: usize) -> String {
    format!("{count} folder{}", if count == 1 { "" } else { "s" })
}

impl Clean {
    /// Ticked rows that are on screen: only these are ever deleted.
    fn picked(&self) -> Vec<usize> {
        self.lists
            .iter()
            .flatten()
            .copied()
            .filter(|&i| self.checked.contains(&self.found[i].path))
            .collect()
    }

    fn apply(&mut self, news: CleanerNews) {
        match news {
            CleanerNews::Looking(text) => {
                if self.scanning {
                    self.status = text;
                }
            }
            CleanerNews::Found(more) => self.found.extend(more),
            CleanerNews::ScanDone { stopped } => {
                self.scanning = false;
                let all: Vec<usize> = (0..self.found.len()).collect();
                let (count, bytes) = total(&self.found, &all);
                self.status = format!(
                    "{}Found {} in {}.",
                    if stopped { "Stopped. " } else { "" },
                    size_text(bytes),
                    folders(count)
                );
            }
            CleanerNews::Deleting(text) => self.status = text,
            CleanerNews::Deleted { gone, left, notice } => {
                self.found.retain(|f| !gone.contains(&f.path));
                self.checked.retain(|p| !gone.contains(p));
                for (path, bytes, files) in left {
                    if let Some(f) = self.found.iter_mut().find(|f| f.path == path) {
                        f.bytes = bytes;
                        f.files = files;
                    }
                }
                self.deleting = false;
                self.status = notice;
            }
        }
    }
}

fn show(window: &SettingsWindow, clean: &mut Clean) {
    let sweep = window.global::<Sweep>();
    let now = SystemTime::now();
    let old_only = sweep.get_old_only();
    for (n, group) in GROUPS.into_iter().enumerate() {
        clean.lists[n] = section(&clean.found, group, old_only, now);
    }
    let rows = |n: usize| {
        model(
            clean.lists[n]
                .iter()
                .map(|&i| {
                    let f = &clean.found[i];
                    let r = row(f, clean.checked.contains(&f.path), now);
                    CleanRowData {
                        title: r.title.into(),
                        detail: r.detail.into(),
                        size: r.size.into(),
                        checked: r.checked,
                    }
                })
                .collect(),
        )
    };
    let sum = |n: usize| {
        let (count, bytes) = total(&clean.found, &clean.lists[n]);
        if count == 0 {
            String::new()
        } else {
            format!("{} in {}", size_text(bytes), folders(count))
        }
    };
    sweep.set_projects(rows(0));
    sweep.set_caches(rows(1));
    sweep.set_installers(rows(2));
    sweep.set_projects_total(sum(0).into());
    sweep.set_caches_total(sum(1).into());
    sweep.set_installers_total(sum(2).into());
    let (count, bytes) = total(&clean.found, &clean.picked());
    sweep.set_selected(if count == 0 {
        "".into()
    } else {
        format!("{} · {}", folders(count), size_text(bytes)).into()
    });
    sweep.set_scanning(clean.scanning);
    sweep.set_deleting(clean.deleting);
    sweep.set_scanned(clean.scanned);
    sweep.set_status(clean.status.as_str().into());
}

/// Apply `change` and redraw the page, when its window is open.
fn update(change: impl FnOnce(&mut Clean)) {
    CLEAN.with(|c| {
        let mut c = c.borrow_mut();
        change(&mut c);
        if let Some(window) = c.window.clone().and_then(|w| w.upgrade()) {
            show(&window, &mut c);
        }
    });
}

impl SettingsUi {
    /// The folders to look in; `defaults` when the person has not chosen.
    pub fn set_cleaner_roots(&self, roots: &[String], defaults: bool) {
        let sweep = self.window.global::<Sweep>();
        sweep.set_roots(model(roots.iter().map(|r| r.as_str().into()).collect()));
        sweep.set_default_roots(defaults);
    }

    /// Where scan and delete threads send their news.
    pub fn cleaner_sink(&self) -> impl Fn(CleanerNews) + Send + Clone + 'static {
        |news| {
            let _ = slint::invoke_from_event_loop(move || update(|c| c.apply(news)));
        }
    }

    /// Hands a folder from the picker's thread back to the page.
    pub fn cleaner_root_sender(&self) -> impl Fn(String) + Send + 'static {
        let weak = self.window.as_weak();
        move |path| {
            let _ = weak.upgrade_in_event_loop(move |window| {
                window.global::<Sweep>().invoke_root_picked(path.into());
            });
        }
    }

    /// Sample findings for the screenshot run.
    pub fn smoke_cleaner(&self, found: Vec<Found>) {
        update(|c| {
            c.checked = found.iter().take(2).map(|f| f.path.clone()).collect();
            c.found = found;
            c.scanned = true;
            c.status = "Found 3.1 GB in 5 folders.".into();
        });
    }

    pub fn on_cleaner(&self, f: impl Fn(CleanerAction) + 'static) {
        update(|c| c.window = Some(self.window.as_weak()));
        let f = Rc::new(f);
        let sweep = self.window.global::<Sweep>();
        let g = f.clone();
        sweep.on_scan(move || {
            update(|c| {
                c.found.clear();
                c.scanning = true;
                c.scanned = true;
                c.status = "Looking…".into();
            });
            g(CleanerAction::Scan);
        });
        let g = f.clone();
        sweep.on_stop(move || g(CleanerAction::Stop));
        let g = f.clone();
        sweep.on_add_root(move || g(CleanerAction::AddRoot));
        let g = f.clone();
        sweep.on_remove_root(move |i| {
            if let Ok(i) = usize::try_from(i) {
                g(CleanerAction::RemoveRoot(i));
            }
        });
        let g = f.clone();
        sweep.on_root_picked(move |path| g(CleanerAction::RootPicked(path.to_string())));
        sweep.on_toggle(|list, index, on| {
            update(|c| {
                let path = usize::try_from(list)
                    .ok()
                    .zip(usize::try_from(index).ok())
                    .and_then(|(l, i)| c.lists.get(l)?.get(i).copied())
                    .map(|i| c.found[i].path.clone());
                if let Some(path) = path {
                    if on {
                        c.checked.insert(path);
                    } else {
                        c.checked.remove(&path);
                    }
                }
            });
        });
        sweep.on_select_all(|list, on| {
            update(|c| {
                let Some(rows) = usize::try_from(list).ok().and_then(|l| c.lists.get(l)) else {
                    return;
                };
                let paths: Vec<PathBuf> = rows.iter().map(|&i| c.found[i].path.clone()).collect();
                for path in paths {
                    if on {
                        c.checked.insert(path);
                    } else {
                        c.checked.remove(&path);
                    }
                }
            });
        });
        sweep.on_filter(|_| update(|_| {}));
        let weak = self.window.as_weak();
        sweep.on_delete(move || {
            let Some(window) = weak.upgrade() else { return };
            update(|c| {
                let picked = c.picked();
                if picked.is_empty() {
                    return;
                }
                let (count, bytes) = total(&c.found, &picked);
                c.pending = Some(picked.iter().map(|&i| c.found[i].path.clone()).collect());
                window.global::<Sweep>().set_confirm(
                    format!(
                        "Delete {} ({}) permanently? They don't go to the Recycle Bin. Files an open app is using are skipped.",
                        folders(count),
                        size_text(bytes)
                    )
                    .into(),
                );
            });
        });
        let (weak, g) = (self.window.as_weak(), f.clone());
        sweep.on_answer(move |yes| {
            if let Some(window) = weak.upgrade() {
                window.global::<Sweep>().set_confirm("".into());
            }
            let mut paths = None;
            update(|c| {
                paths = c.pending.take().filter(|_| yes);
                if paths.is_some() {
                    c.deleting = true;
                    c.status = "Deleting…".into();
                }
            });
            if let Some(paths) = paths {
                g(CleanerAction::Delete(paths));
            }
        });
        sweep.on_reveal(move |list, index| {
            let mut path = None;
            update(|c| {
                path = usize::try_from(list)
                    .ok()
                    .zip(usize::try_from(index).ok())
                    .and_then(|(l, i)| c.lists.get(l)?.get(i).copied())
                    .map(|i| c.found[i].path.clone());
            });
            if let Some(path) = path {
                f(CleanerAction::Reveal(path));
            }
        });
    }
}
