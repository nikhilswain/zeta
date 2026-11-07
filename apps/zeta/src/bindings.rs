// SPDX-License-Identifier: GPL-3.0-or-later
//! Default layout shortcuts. Ids are stable because they are also the ids the
//! message pump receives in `WM_HOTKEY`.

use zeta_layout::LayoutAction;
use zeta_win::hotkeys::{
    ALT, CTRL, KEY_C, KEY_DOWN, KEY_ENTER, KEY_I, KEY_J, KEY_K, KEY_LEFT, KEY_M, KEY_R, KEY_RIGHT,
    KEY_U, KEY_UP, SHIFT,
};

pub struct Binding {
    pub id: u32,
    pub action: LayoutAction,
    pub modifiers: u32,
    pub key: u32,
    pub name: &'static str,
}

const fn binding(
    id: u32,
    action: LayoutAction,
    modifiers: u32,
    key: u32,
    name: &'static str,
) -> Binding {
    Binding {
        id,
        action,
        modifiers,
        key,
        name,
    }
}

/// Ctrl+Alt mirrors the upstream Control+Option chord, which Windows leaves
/// free (Win+arrows belong to Snap, so they are not used).
pub const BINDINGS: &[Binding] = &[
    binding(
        1,
        LayoutAction::LeftHalf,
        CTRL | ALT,
        KEY_LEFT,
        "Ctrl+Alt+Left",
    ),
    binding(
        2,
        LayoutAction::RightHalf,
        CTRL | ALT,
        KEY_RIGHT,
        "Ctrl+Alt+Right",
    ),
    binding(3, LayoutAction::TopHalf, CTRL | ALT, KEY_UP, "Ctrl+Alt+Up"),
    binding(
        4,
        LayoutAction::BottomHalf,
        CTRL | ALT,
        KEY_DOWN,
        "Ctrl+Alt+Down",
    ),
    binding(5, LayoutAction::TopLeft, CTRL | ALT, KEY_U, "Ctrl+Alt+U"),
    binding(6, LayoutAction::TopRight, CTRL | ALT, KEY_I, "Ctrl+Alt+I"),
    binding(7, LayoutAction::BottomLeft, CTRL | ALT, KEY_J, "Ctrl+Alt+J"),
    binding(
        8,
        LayoutAction::BottomRight,
        CTRL | ALT,
        KEY_K,
        "Ctrl+Alt+K",
    ),
    binding(
        9,
        LayoutAction::Maximize,
        CTRL | ALT,
        KEY_ENTER,
        "Ctrl+Alt+Enter",
    ),
    binding(10, LayoutAction::Center, CTRL | ALT, KEY_C, "Ctrl+Alt+C"),
    binding(
        11,
        LayoutAction::MarginMaximize,
        CTRL | ALT,
        KEY_M,
        "Ctrl+Alt+M",
    ),
    binding(12, LayoutAction::Restore, CTRL | ALT, KEY_R, "Ctrl+Alt+R"),
    binding(
        13,
        LayoutAction::PreviousDisplay,
        CTRL | ALT | SHIFT,
        KEY_LEFT,
        "Ctrl+Alt+Shift+Left",
    ),
    binding(
        14,
        LayoutAction::NextDisplay,
        CTRL | ALT | SHIFT,
        KEY_RIGHT,
        "Ctrl+Alt+Shift+Right",
    ),
];

pub fn action_for(id: u32) -> Option<LayoutAction> {
    BINDINGS.iter().find(|b| b.id == id).map(|b| b.action)
}
