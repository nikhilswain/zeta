// SPDX-License-Identifier: GPL-3.0-or-later
//! What a feature is doing right now, in words the panel can show.

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FeatureStatus {
    Running,
    Off,
    Removed,
    Failed(String),
}

impl FeatureStatus {
    pub fn label(&self) -> &str {
        match self {
            Self::Running => "On",
            Self::Off => "Off",
            Self::Removed => "Removed",
            Self::Failed(reason) => reason,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::FeatureStatus;

    #[test]
    fn labels_read_naturally() {
        assert_eq!(FeatureStatus::Running.label(), "On");
        assert_eq!(FeatureStatus::Off.label(), "Off");
        assert_eq!(FeatureStatus::Removed.label(), "Removed");
        assert_eq!(FeatureStatus::Failed("no hook".into()).label(), "no hook");
    }
}
