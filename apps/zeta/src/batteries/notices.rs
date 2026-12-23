use super::{BatterySettings, Level};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub icon: &'static str,
    pub text: String,
    pub percent: u8,
}

impl Change {
    pub(super) fn pinned(item: &Level) -> Self {
        let icon = if item.charging {
            "\u{E945}"
        } else if item.pc {
            "\u{E83F}"
        } else {
            "\u{E702}"
        };
        Self::new(
            item,
            icon,
            if item.pc {
                "PC".into()
            } else {
                short(&item.name)
            },
        )
    }

    fn new(item: &Level, icon: &'static str, label: String) -> Self {
        Self {
            icon,
            text: format!("{label} {}%", item.percent),
            percent: item.percent,
        }
    }
}

fn short(name: &str) -> String {
    if name.chars().count() <= 11 {
        return name.into();
    }
    format!("{}…", name.chars().take(10).collect::<String>())
}

#[derive(Default)]
pub(super) struct Tracker {
    previous: Vec<Level>,
    ready: bool,
}

impl Tracker {
    pub fn update(
        &mut self,
        items: &[Level],
        prefs: &BatterySettings,
        ready: bool,
    ) -> Option<Change> {
        let mut change = None;
        let mut low = None;
        for item in items {
            let before = self
                .previous
                .iter()
                .find(|old| old.name == item.name && old.pc == item.pc);
            if let Some(old) = before {
                if item.pc && prefs.charging && old.state() != item.state() {
                    change = Some(Change::new(
                        item,
                        if item.charging {
                            "\u{E945}"
                        } else {
                            "\u{E83F}"
                        },
                        item.state().into(),
                    ));
                }
                if prefs.low > 0
                    && !item.plugged
                    && item.percent <= prefs.low
                    && (old.plugged || old.percent > prefs.low)
                {
                    low = Some(Change::new(
                        item,
                        "\u{E7BA}",
                        if item.pc {
                            "Low".into()
                        } else {
                            short(&item.name)
                        },
                    ));
                }
            } else if self.ready && !item.pc && prefs.connections {
                change = Some(Change::pinned(item));
            }
        }
        self.previous = items.to_vec();
        self.ready = ready;
        low.or(change)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn device(percent: u8) -> Level {
        Level {
            name: "Headset".into(),
            percent,
            plugged: false,
            charging: false,
            pc: false,
        }
    }
    #[test]
    fn initial_list_is_quiet_and_reconnection_announces_once() {
        let mut t = Tracker::default();
        let p = BatterySettings::default();
        let d = [device(80)];
        assert_eq!(t.update(&[], &p, false), None);
        assert_eq!(t.update(&d, &p, true), None);
        t.update(&[], &p, true);
        assert_eq!(t.update(&d, &p, true).unwrap().text, "Headset 80%");
        assert_eq!(t.update(&d, &p, true), None);
    }
    #[test]
    fn alert_only_on_threshold_crossing() {
        let mut t = Tracker::default();
        let p = BatterySettings::default();
        t.update(&[device(21)], &p, true);
        assert_eq!(t.update(&[device(20)], &p, true).unwrap().percent, 20);
        assert_eq!(t.update(&[device(19)], &p, true), None);
    }
    #[test]
    fn capped_laptop_is_plugged_in_not_charging() {
        let mut t = Tracker::default();
        let p = BatterySettings::default();
        let mut pc = Level {
            pc: true,
            ..device(80)
        };
        t.update(&[pc.clone()], &p, true);
        pc.plugged = true;
        assert_eq!(
            t.update(&[pc.clone()], &p, true).unwrap().text,
            "Plugged in 80%"
        );
        pc.charging = true;
        assert_eq!(
            t.update(&[pc.clone()], &p, true).unwrap().text,
            "Charging 80%"
        );
        pc.charging = false;
        pc.percent = 100;
        assert_eq!(
            t.update(&[pc], &p, true).unwrap().text,
            "Fully charged 100%"
        );
    }
}
