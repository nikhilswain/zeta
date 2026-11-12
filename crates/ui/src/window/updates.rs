// SPDX-License-Identifier: GPL-3.0-or-later
//! The App updates page's state and callbacks. Listing and updating run on
//! threads in the app and report through [`SettingsUi::updates_sink`].

use std::cell::RefCell;
use std::rc::Rc;

use slint::{ComponentHandle, Weak};

use super::{SettingsUi, model};
use crate::updates::Upgrade;
use crate::{SettingsWindow, UpdateRowData, Updates};

/// What the App updates page asks of the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdatesAction {
    List,
    /// The person said yes: update this one.
    Update(Upgrade),
}

/// News from listing or updating; sent from any thread.
#[derive(Debug, Clone)]
pub enum UpdatesNews {
    /// The list, or why there is none.
    Listed(Result<Vec<Upgrade>, String>),
    /// An update finished; what to say.
    Done(String),
}

#[derive(Default)]
struct State {
    items: Vec<Upgrade>,
    loading: bool,
    listed: bool,
    running: Option<String>,
    status: String,
    pending: Option<Upgrade>,
    window: Option<Weak<SettingsWindow>>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::default();
}

impl State {
    fn apply(&mut self, news: UpdatesNews) {
        match news {
            UpdatesNews::Listed(Ok(items)) => {
                self.items = items;
                self.loading = false;
                self.listed = true;
            }
            UpdatesNews::Listed(Err(why)) => {
                self.items.clear();
                self.loading = false;
                self.listed = true;
                self.status = why;
            }
            UpdatesNews::Done(text) => {
                self.running = None;
                self.status = text;
            }
        }
    }
}

fn show(window: &SettingsWindow, s: &State) {
    let g = window.global::<Updates>();
    g.set_rows(model(
        s.items
            .iter()
            .map(|u| UpdateRowData {
                title: u.name.as_str().into(),
                detail: format!("{}  \u{b7}  {}", u.id, u.source).into(),
                versions: format!("{}  \u{2192}  {}", u.version, u.available).into(),
                running: s.running.as_deref() == Some(u.id.as_str()),
            })
            .collect(),
    ));
    let status = if s.loading {
        "Asking winget what can be updated\u{2026}".to_string()
    } else if !s.status.is_empty() {
        s.status.clone()
    } else {
        match s.items.len() {
            0 => "Everything winget knows about is up to date.".to_string(),
            1 => "1 app can be updated.".to_string(),
            n => format!("{n} apps can be updated."),
        }
    };
    g.set_status(status.into());
    g.set_loading(s.loading);
    g.set_busy(s.running.is_some());
}

fn update(change: impl FnOnce(&mut State)) {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        change(&mut s);
        if let Some(window) = s.window.clone().and_then(|w| w.upgrade()) {
            show(&window, &s);
        }
    });
}

impl SettingsUi {
    /// Where list and update threads send their news.
    pub fn updates_sink(&self) -> impl Fn(UpdatesNews) + Send + Clone + 'static {
        |news| {
            let _ = slint::invoke_from_event_loop(move || update(|s| s.apply(news)));
        }
    }

    /// True once, the first time the page needs its list.
    pub fn updates_wants_list(&self) -> bool {
        let mut wants = false;
        update(|s| {
            if !s.listed && !s.loading {
                s.loading = true;
                wants = true;
            }
        });
        wants
    }

    /// Sample rows for the screenshot run.
    pub fn smoke_updates(&self, items: Vec<Upgrade>) {
        update(|s| {
            s.items = items;
            s.listed = true;
            s.loading = false;
        });
    }

    pub fn on_updates(&self, f: impl Fn(UpdatesAction) + 'static) {
        let g = self.window.global::<Updates>();
        update(|s| s.window = Some(self.window.as_weak()));
        let f = Rc::new(f);
        let h = f.clone();
        g.on_refresh(move || {
            update(|s| {
                s.loading = true;
                s.status.clear();
            });
            h(UpdatesAction::List);
        });
        let weak = self.window.as_weak();
        g.on_update(move |index| {
            let Some(window) = weak.upgrade() else { return };
            update(|s| {
                let Some(item) = usize::try_from(index)
                    .ok()
                    .and_then(|i| s.items.get(i))
                    .cloned()
                else {
                    return;
                };
                window.global::<Updates>().set_confirm(
                    format!(
                        "Update {} from {} to {}? winget runs its installer, which may ask for administrator rights. It can't be undone from here.",
                        item.name, item.version, item.available
                    )
                    .into(),
                );
                s.pending = Some(item);
            });
        });
        let weak = self.window.as_weak();
        g.on_answer(move |yes| {
            if let Some(window) = weak.upgrade() {
                window.global::<Updates>().set_confirm("".into());
            }
            let mut act = None;
            update(|s| {
                let Some(item) = s.pending.take().filter(|_| yes) else {
                    return;
                };
                s.running = Some(item.id.clone());
                s.status = format!("Updating {}\u{2026}", item.name);
                act = Some(UpdatesAction::Update(item));
            });
            if let Some(act) = act {
                f(act);
            }
        });
    }
}
