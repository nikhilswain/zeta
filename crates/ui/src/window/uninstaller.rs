// SPDX-License-Identifier: GPL-3.0-or-later
//! The Uninstaller page's state and callbacks. Listing and removing run on
//! threads in the app and report through [`SettingsUi::apps_sink`].

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::SystemTime;

use slint::{ComponentHandle, Weak};
use zeta_cleaner::{Installed, Remove, Source};

use super::{SettingsUi, model};
use crate::pages::cleaner::size_text;
use crate::pages::uninstaller::{SORTS, question, row, source_menu, view};
use crate::{AppRowData, Apps, SettingsWindow};

/// What the Uninstaller page asks of the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppsAction {
    List,
    /// The person said yes: remove it its own way.
    Uninstall(Installed),
    /// Put this text on the clipboard.
    Copy(String),
    /// Open this folder.
    Open(PathBuf),
}

/// News from listing or removing; sent from any thread.
#[derive(Debug, Clone)]
pub enum AppsNews {
    Listed(Vec<Installed>),
    /// Sizes measured after the list: source, id, bytes.
    Sized(Vec<(Source, String, u64)>),
    Status(String),
    /// An uninstall finished; what to say.
    Done(String),
}

#[derive(Default)]
struct State {
    items: Vec<Installed>,
    shown: Vec<usize>,
    labels: Vec<String>,
    sources: Vec<Option<Source>>,
    loading: bool,
    listed: bool,
    busy: bool,
    status: String,
    pending: Option<Installed>,
    window: Option<Weak<SettingsWindow>>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::default();
}

impl State {
    fn apply(&mut self, news: AppsNews) {
        match news {
            AppsNews::Listed(items) => {
                self.items = items;
                self.loading = false;
                self.listed = true;
            }
            AppsNews::Sized(sizes) => {
                for (source, id, bytes) in sizes {
                    if let Some(item) = self
                        .items
                        .iter_mut()
                        .find(|i| i.source == source && i.id == id)
                    {
                        item.bytes = Some(bytes);
                    }
                }
            }
            AppsNews::Status(text) => self.status = text,
            AppsNews::Done(text) => {
                self.busy = false;
                self.status = text;
            }
        }
    }
}

fn show(window: &SettingsWindow, s: &mut State) {
    let apps = window.global::<Apps>();
    let chosen = usize::try_from(apps.get_source())
        .ok()
        .and_then(|i| s.sources.get(i).copied())
        .flatten();
    let (labels, sources) = source_menu(&s.items);
    let index = sources.iter().position(|&x| x == chosen).unwrap_or(0);
    if labels != s.labels {
        apps.set_sources(model(labels.iter().map(|l| l.as_str().into()).collect()));
        s.labels = labels;
    }
    s.sources = sources;
    apps.set_source(index as i32);
    let sort = usize::try_from(apps.get_sort()).unwrap_or(0);
    s.shown = view(&s.items, apps.get_query().as_str(), s.sources[index], sort);
    let now = SystemTime::now();
    apps.set_rows(model(
        s.shown
            .iter()
            .map(|&i| {
                let r = row(&s.items[i], now);
                AppRowData {
                    title: r.title.into(),
                    detail: r.detail.into(),
                    size: r.size.into(),
                    can_open: r.can_open,
                    admin: r.admin,
                }
            })
            .collect(),
    ));
    let status = if s.loading {
        "Reading what is installed…".to_string()
    } else if !s.status.is_empty() {
        s.status.clone()
    } else {
        let bytes: u64 = s.items.iter().filter_map(|i| i.bytes).sum();
        format!(
            "{} installed  ·  {} that Zeta can measure",
            s.items.len(),
            size_text(bytes)
        )
    };
    apps.set_status(status.into());
    apps.set_loading(s.loading);
    apps.set_busy(s.busy);
}

fn update(change: impl FnOnce(&mut State)) {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        change(&mut s);
        if let Some(window) = s.window.clone().and_then(|w| w.upgrade()) {
            show(&window, &mut s);
        }
    });
}

impl SettingsUi {
    /// Where list and uninstall threads send their news.
    pub fn apps_sink(&self) -> impl Fn(AppsNews) + Send + Clone + 'static {
        |news| {
            let _ = slint::invoke_from_event_loop(move || update(|s| s.apply(news)));
        }
    }

    /// True once, the first time the page needs its list.
    pub fn apps_wants_list(&self) -> bool {
        let mut wants = false;
        update(|s| {
            if !s.listed && !s.loading {
                s.loading = true;
                wants = true;
            }
        });
        wants
    }

    /// Sample apps for the screenshot run.
    pub fn smoke_apps(&self, items: Vec<Installed>) {
        update(|s| {
            s.items = items;
            s.listed = true;
        });
    }

    pub fn on_apps(&self, f: impl Fn(AppsAction) + 'static) {
        let apps = self.window.global::<Apps>();
        apps.set_sorts(model(SORTS.iter().map(|&s| s.into()).collect()));
        update(|s| s.window = Some(self.window.as_weak()));
        let f = Rc::new(f);
        apps.on_search(|_| update(|_| {}));
        apps.on_changed(|| update(|_| {}));
        let g = f.clone();
        apps.on_refresh(move || {
            update(|s| {
                s.loading = true;
                s.status.clear();
            });
            g(AppsAction::List);
        });
        let weak = self.window.as_weak();
        apps.on_uninstall(move |index| {
            let Some(window) = weak.upgrade() else { return };
            update(|s| {
                let Some(item) = usize::try_from(index)
                    .ok()
                    .and_then(|i| s.shown.get(i))
                    .map(|&i| s.items[i].clone())
                else {
                    return;
                };
                let apps = window.global::<Apps>();
                apps.set_confirm_copy(matches!(item.remove, Remove::Admin(_)));
                apps.set_confirm(question(&item).into());
                s.pending = Some(item);
            });
        });
        let (weak, g) = (self.window.as_weak(), f.clone());
        apps.on_answer(move |yes| {
            if let Some(window) = weak.upgrade() {
                window.global::<Apps>().set_confirm("".into());
            }
            let mut act = None;
            update(|s| {
                let Some(item) = s.pending.take().filter(|_| yes) else {
                    return;
                };
                act = Some(match &item.remove {
                    Remove::Admin(command) => {
                        s.status = format!("Copied: {command}");
                        AppsAction::Copy(command.clone())
                    }
                    _ => {
                        s.busy = true;
                        s.status = format!("Uninstalling {}…", item.name);
                        AppsAction::Uninstall(item)
                    }
                });
            });
            if let Some(act) = act {
                g(act);
            }
        });
        apps.on_open(move |index| {
            let mut path = None;
            update(|s| {
                path = usize::try_from(index)
                    .ok()
                    .and_then(|i| s.shown.get(i))
                    .and_then(|&i| s.items[i].location.clone());
            });
            if let Some(path) = path {
                f(AppsAction::Open(path));
            }
        });
    }
}
