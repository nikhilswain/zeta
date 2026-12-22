use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FocusSettings {
    pub enabled: bool,
    pub key: String,
    pub direct: bool,
    pub display_keys: [String; 3],
    pub remember: bool,
    pub discord: bool,
    pub youtube: bool,
    pub excluded: String,
}

impl Default for FocusSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            key: "Ctrl+Alt+F".into(),
            direct: false,
            display_keys: [1, 2, 3].map(|n| format!("Ctrl+Alt+Shift+{n}")),
            remember: true,
            discord: false,
            youtube: false,
            excluded: String::new(),
        }
    }
}
