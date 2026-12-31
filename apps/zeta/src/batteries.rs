mod notices;
mod scan;
use std::cell::RefCell;
use std::time::{Duration, Instant};

use zeta_core::Feature;
use zeta_settings::{BatterySettings, Settings};
use zeta_ui::island::system::RowView;
use zeta_win::devices::{Bus, Device};

pub use notices::Change;
use notices::Tracker;
use zeta_ui::window::{BatteryChange, BatteryView};

pub fn update(p: &mut BatterySettings, change: BatteryChange) {
    match change {
        BatteryChange::Enabled(v) => p.enabled = v,
        BatteryChange::Charging(v) => p.charging = v,
        BatteryChange::Connections(v) => p.connections = v,
        BatteryChange::Low(n) => p.low = n,
        BatteryChange::Pin(name) => p.pin = name,
    }
}

pub fn view(s: &Settings) -> BatteryView {
    let prefs = &s.batteries;
    BatteryView {
        installed: s.is_installed(Feature::BatteryTracker),
        pc: s.is_installed(Feature::MonitorPower),
        accessories: s.is_installed(Feature::ConnectedDevices),
        enabled: prefs.enabled,
        plugged: prefs.charging,
        connected: prefs.connections,
        warning: prefs.low,
        pinned: prefs.pin.clone(),
        names: STATE.with_borrow(|state| state.levels.iter().map(|l| l.name.clone()).collect()),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Level {
    name: String,
    percent: u8,
    plugged: bool,
    charging: bool,
    pc: bool,
}

impl Level {
    fn state(&self) -> &'static str {
        if !self.pc {
            "Connected"
        } else if self.charging {
            "Charging"
        } else if self.plugged && self.percent == 100 {
            "Fully charged"
        } else if self.plugged {
            "Plugged in"
        } else {
            "On battery"
        }
    }
    fn row(&self, threshold: u8) -> RowView {
        RowView {
            name: self.name.clone(),
            detail: self.state().into(),
            value: format!("{}%", self.percent),
            level: Some(f32::from(self.percent) / 100.0),
            alert: threshold > 0 && !self.plugged && self.percent <= threshold,
        }
    }
}

#[derive(Default)]
struct State {
    scan: scan::Scan,
    tracker: Tracker,
    levels: Vec<Level>,
    message: Option<(Instant, Change)>,
    revision: u64,
}
thread_local! {static STATE:RefCell<State>=RefCell::new(State::default());}

pub fn tick(settings: &Settings) {
    let devices = settings.is_installed(Feature::ConnectedDevices);
    let power = settings.is_installed(Feature::MonitorPower);
    let offers = settings.is_installed(Feature::BatteryTracker)
        && settings.is_installed(Feature::Notch)
        && settings.island.enabled;
    let prefs = &settings.batteries;
    STATE.with_borrow_mut(|state| {
        if !devices {
            state.scan = scan::Scan::default();
        }
        if !offers || !prefs.enabled || !(power || devices) {
            if !state.levels.is_empty() {
                state.revision += 1;
            }
            state.levels.clear();
            state.tracker = Tracker::default();
            state.message = None;
            return;
        }
        let mut levels = Vec::new();
        if power && let Some(pc) = zeta_win::stats::battery() {
            levels.push(Level {
                name: "This PC".into(),
                percent: pc.percent,
                plugged: pc.plugged,
                charging: pc.charging,
                pc: true,
            });
        }
        if devices {
            state.scan.refresh();
            for d in &state.scan.devices {
                if let Some(percent) = d.percent
                    && d.connected == Some(true)
                {
                    levels.push(Level {
                        name: d.name.clone(),
                        percent,
                        plugged: false,
                        charging: false,
                        pc: false,
                    });
                }
            }
        }
        if let Some(change) = state
            .tracker
            .update(&levels, prefs, !devices || state.scan.ready())
        {
            state.message = Some((Instant::now(), change));
        }
        if state.levels != levels {
            state.revision += 1;
            state.levels = levels;
        }
    });
}

pub fn revision() -> u64 {
    STATE.with_borrow(|state| state.revision)
}

pub fn rows(prefs: &BatterySettings) -> Vec<RowView> {
    STATE.with_borrow(|state| {
        state
            .levels
            .iter()
            .map(|item| item.row(prefs.low))
            .collect()
    })
}

pub fn has_levels() -> bool {
    STATE.with_borrow(|state| !state.levels.is_empty())
}

pub fn status(prefs: &BatterySettings, show_pin: bool) -> Option<Change> {
    if !prefs.enabled {
        return None;
    }
    STATE.with_borrow(|state| {
        if let Some((at, change)) = &state.message
            && at.elapsed() < Duration::from_secs(4)
        {
            return Some(change.clone());
        }
        if !show_pin || prefs.pin.is_empty() {
            return None;
        }
        state
            .levels
            .iter()
            .find(|level| level.name == prefs.pin)
            .map(Change::pinned)
    })
}

pub fn devices() -> Vec<RowView> {
    STATE.with_borrow_mut(|state| {
        state.scan.refresh();
        state.scan.devices.iter().map(device_row).collect()
    })
}

fn device_row(d: &Device) -> RowView {
    let kind = match (d.bus, d.connected) {
        (Bus::Bluetooth, Some(true)) => "Connected",
        (Bus::Bluetooth, Some(false)) => "Disconnected",
        _ => d.kind,
    };
    let bus = match d.bus {
        Bus::Usb => "USB",
        Bus::Bluetooth => "Bluetooth",
    };
    let level = d.percent.filter(|_| d.connected == Some(true));
    RowView {
        name: d.name.clone(),
        detail: [kind, d.maker.as_str()]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" · "),
        value: level.map_or_else(|| bus.into(), |n| format!("{bus} · {n}%")),
        level: level.map(|n| f32::from(n) / 100.0),
        alert: false,
    }
}
