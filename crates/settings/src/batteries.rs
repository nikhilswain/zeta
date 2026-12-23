use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BatterySettings {
    pub enabled: bool,
    pub charging: bool,
    pub connections: bool,
    pub low: u8,
    pub pin: String,
}

impl Default for BatterySettings {
    fn default() -> Self {
        Self {
            enabled: false,
            charging: true,
            connections: true,
            low: 20,
            pin: String::new(),
        }
    }
}
