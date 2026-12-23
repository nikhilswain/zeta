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
            display_keys: [1, 2, 3].map(|n| format!("Ctrl+Alt+Shift+{n}")),
            remember: true,
            smart: false,
            excluded: String::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
