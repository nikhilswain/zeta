use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FocusSettings {
    pub enabled: bool,
    pub key: String,
    pub direct: bool,
    pub display_keys: [String; 3],
    pub remember: bool,
    pub smart: bool,
    pub excluded: String,
}

impl Default for FocusSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            key: "Ctrl+Alt+F".into(),
            direct: false,
            display_keys: ["Left", "Right", "Up"].map(|key| format!("Ctrl+Space+{key}")),
            remember: true,
            smart: false,
            excluded: String::new(),
        }
    }
}

impl FocusSettings {
    pub(crate) fn upgrade_shortcuts(&mut self) {
        for (i, key) in self.display_keys.iter_mut().enumerate() {
            if *key == format!("Ctrl+Alt+Shift+{}", i + 1) {
                *key = Self::default().display_keys[i].clone();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrate_only_the_old_default_for_each_display() {
        let mut focus = FocusSettings {
            display_keys: ["Ctrl+Alt+Shift+1", "Ctrl+F9", "Ctrl+Alt+Shift+3"].map(String::from),
            ..FocusSettings::default()
        };
        focus.upgrade_shortcuts();
        assert_eq!(
            focus.display_keys,
            ["Ctrl+Space+Left", "Ctrl+F9", "Ctrl+Space+Up"]
        );
        assert_eq!(FocusSettings::default().display_keys[1], "Ctrl+Space+Right");
    }

    #[test]
    fn app_specific_choices_do_not_opt_in_every_app() {
        let mut preferences: FocusSettings = serde_json::from_str(
            r#"{"enabled":true,"discord":true,"youtube":true,"excluded":"skip.exe"}"#,
        )
        .unwrap();
        assert!(preferences.enabled);
        assert!(!preferences.smart);
        assert_eq!(preferences.excluded, "skip.exe");
        preferences.smart = true;
        let saved = serde_json::to_string(&preferences).unwrap();
        assert_eq!(
            serde_json::from_str::<FocusSettings>(&saved).unwrap(),
            preferences
        );
    }
}
