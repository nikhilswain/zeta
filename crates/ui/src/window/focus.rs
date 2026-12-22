use super::{SettingsUi, model};
use crate::{FocusKey, MonitorFocus};
use slint::ComponentHandle;
use std::rc::Rc;

#[derive(Clone, PartialEq, Eq)]
pub struct FocusView {
    pub enabled: bool,
    pub remember: bool,
    pub discord: bool,
    pub youtube: bool,
    pub direct: bool,
    pub keys: [(String, bool); 4],
    pub excluded: String,
}

pub enum FocusChange {
    Enable(bool),
    Remember(bool),
    Discord(bool),
    YouTube(bool),
    Direct(bool),
    Key(usize, String),
    Exclude(String),
}

impl SettingsUi {
    pub fn set_monitor_focus(&self, view: FocusView) {
        if self.state.borrow().focus.as_ref() == Some(&view) {
            return;
        }
        let g = self.window.global::<MonitorFocus>();
        g.set_on(view.enabled);
        g.set_remember(view.remember);
        g.set_discord(view.discord);
        g.set_youtube(view.youtube);
        g.set_direct(view.direct);
        g.set_keys(model(
            view.keys
                .iter()
                .map(|(key, taken)| FocusKey {
                    chord: key.as_str().into(),
                    taken: *taken,
                })
                .collect(),
        ));
        g.set_excluded(view.excluded.as_str().into());
        self.state.borrow_mut().focus = Some(view);
    }

    pub fn on_monitor_focus(&self, f: impl Fn(FocusChange) + 'static) {
        let g = self.window.global::<MonitorFocus>();
        let f = Rc::new(f);
        let toggle = |map: fn(bool) -> FocusChange| {
            let f = f.clone();
            move |v| f(map(v))
        };
        g.on_enable(toggle(FocusChange::Enable));
        g.on_remember_last(toggle(FocusChange::Remember));
        g.on_chat(toggle(FocusChange::Discord));
        g.on_search(toggle(FocusChange::YouTube));
        g.on_target(toggle(FocusChange::Direct));
        let pick = f.clone();
        g.on_pick(move |i, key| pick(FocusChange::Key(i as usize, key.to_string())));
        g.on_exclude(move |v| f(FocusChange::Exclude(v.to_string())));
    }
}
