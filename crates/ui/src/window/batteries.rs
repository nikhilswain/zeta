use super::{SettingsUi, model};
use crate::Batteries;
use slint::ComponentHandle;
use std::rc::Rc;

#[derive(Clone, PartialEq)]
pub struct BatteryView {
    pub installed: bool,
    pub pc: bool,
    pub accessories: bool,
    pub enabled: bool,
    pub plugged: bool,
    pub connected: bool,
    pub warning: u8,
    pub names: Vec<String>,
    pub pinned: String,
}

pub enum BatteryChange {
    Enabled(bool),
    Charging(bool),
    Connections(bool),
    Low(u8),
    Pin(String),
}

impl SettingsUi {
    pub fn set_batteries(&self, mut view: BatteryView) {
        if !view.pinned.is_empty() && !view.names.contains(&view.pinned) {
            view.names.push(view.pinned.clone());
        }
        if self.state.borrow().batteries.as_ref() == Some(&view) {
            return;
        }
        let b = self.window.global::<Batteries>();
        b.set_available(view.installed);
        b.set_pc(view.pc);
        b.set_accessories(view.accessories);
        b.set_enabled(view.enabled);
        b.set_plugged(view.plugged);
        b.set_connected(view.connected);
        b.set_warning(i32::from(view.warning / 10).min(3));
        b.set_names(model(
            std::iter::once("Off".into())
                .chain(view.names.iter().map(|s| s.as_str().into()))
                .collect(),
        ));
        b.set_pin(
            view.names
                .iter()
                .position(|v| *v == view.pinned)
                .map_or(0, |n| n as i32 + 1),
        );
        self.state.borrow_mut().batteries = Some(view);
    }
    pub fn on_batteries(&self, f: impl Fn(BatteryChange) + 'static) {
        let b = self.window.global::<Batteries>();
        let f = Rc::new(f);
        let toggle = |map: fn(bool) -> BatteryChange| {
            let f = f.clone();
            move |on| f(map(on))
        };
        b.on_toggle(toggle(BatteryChange::Enabled));
        b.on_charging(toggle(BatteryChange::Charging));
        b.on_connections(toggle(BatteryChange::Connections));
        let low = f.clone();
        b.on_low(move |i| low(BatteryChange::Low((i.clamp(0, 3) * 10) as u8)));
        b.on_pinned(move |s| f(BatteryChange::Pin(s.to_string())));
    }
}
