// SPDX-License-Identifier: GPL-3.0-or-later
//! The 46 placements, with the upstream `AppFeature`-style stable ids.

/// What a placement needs from the platform.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Capability {
    /// Move without resizing (center, restore).
    Position,
    /// Set an explicit frame.
    Frame,
    /// Ask the system for full screen; no frame is computed.
    FullScreen,
}

macro_rules! actions {
    ($($variant:ident => $id:literal,)*) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum LayoutAction {
            $($variant,)*
        }

        impl LayoutAction {
            pub const ALL: &'static [Self] = &[$(Self::$variant),*];

            /// Upstream `WindowLayoutAction.rawValue`; persisted in settings.
            pub const fn id(self) -> &'static str {
                match self { $(Self::$variant => $id,)* }
            }

            pub fn from_id(id: &str) -> Option<Self> {
                Self::ALL.iter().copied().find(|action| action.id() == id)
            }

            pub const fn capability(self) -> Capability {
                match self {
                    Self::Center | Self::Restore => Capability::Position,
                    Self::FullScreen => Capability::FullScreen,
                    _ => Capability::Frame,
                }
            }
        }
    };
}

actions! {
    LeftHalf => "leftHalf",
    RightHalf => "rightHalf",
    TopHalf => "topHalf",
    BottomHalf => "bottomHalf",
    CenterHalf => "centerHalf",
    LeftThird => "leftThird",
    CenterThird => "centerThird",
    RightThird => "rightThird",
    LeftTwoThirds => "leftTwoThirds",
    RightTwoThirds => "rightTwoThirds",
    CenterTwoThirds => "centerTwoThirds",
    TopThird => "topThird",
    MiddleThird => "middleThird",
    BottomThird => "bottomThird",
    TopTwoThirds => "topTwoThirds",
    BottomTwoThirds => "bottomTwoThirds",
    TopQuarter => "topQuarter",
    UpperMiddleQuarter => "upperMiddleQuarter",
    LowerMiddleQuarter => "lowerMiddleQuarter",
    BottomQuarter => "bottomQuarter",
    LeftQuarter => "leftQuarter",
    LeftMiddleQuarter => "leftMiddleQuarter",
    RightMiddleQuarter => "rightMiddleQuarter",
    RightQuarter => "rightQuarter",
    TopLeftSixth => "topLeftSixth",
    TopCenterSixth => "topCenterSixth",
    TopRightSixth => "topRightSixth",
    BottomLeftSixth => "bottomLeftSixth",
    BottomCenterSixth => "bottomCenterSixth",
    BottomRightSixth => "bottomRightSixth",
    TopLeft => "topLeft",
    TopRight => "topRight",
    BottomLeft => "bottomLeft",
    BottomRight => "bottomRight",
    Maximize => "maximize",
    MarginMaximize => "marginMaximize",
    FullScreen => "fullScreen",
    Center => "center",
    PreviousDisplay => "previousDisplay",
    NextDisplay => "nextDisplay",
    Restore => "restore",
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn all_actions_with_stable_ids() {
        // Depends on the `actions!` table above: a duplicated or renamed id
        // would silently orphan a saved shortcut.
        assert_eq!(LayoutAction::ALL.len(), 41);
        let ids: HashSet<&str> = LayoutAction::ALL.iter().map(|a| a.id()).collect();
        assert_eq!(ids.len(), LayoutAction::ALL.len());
        for action in LayoutAction::ALL {
            assert_eq!(LayoutAction::from_id(action.id()), Some(*action));
        }
    }

    #[test]
    fn capability_matches_upstream() {
        assert_eq!(LayoutAction::Center.capability(), Capability::Position);
        assert_eq!(LayoutAction::Restore.capability(), Capability::Position);
        assert_eq!(
            LayoutAction::FullScreen.capability(),
            Capability::FullScreen
        );
        assert_eq!(LayoutAction::LeftHalf.capability(), Capability::Frame);
        assert_eq!(LayoutAction::MarginMaximize.capability(), Capability::Frame);
    }

    #[test]
    fn ids_are_lower_camel_case() {
        for action in LayoutAction::ALL {
            let id = action.id();
            assert!(
                id.chars().next().is_some_and(|c| c.is_ascii_lowercase()),
                "{id}"
            );
            assert!(!id.contains('_'), "{id}");
        }
        assert_eq!(LayoutAction::from_id("nope"), None);
    }
}
