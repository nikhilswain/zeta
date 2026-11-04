// SPDX-License-Identifier: GPL-3.0-or-later
//! The permissions the hub's transparency portal explains.
//!
//! Windows has no TCC, but the *portal* (which feature needs what, right now) is
//! a product feature worth keeping. The Windows variants are capability grants,
//! not consent dialogs; see `analysis/16-windows-target.md`.

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Permission {
    /// Read other apps' windows, send input, install low-level hooks.
    Accessibility,
    /// Capture the screen (screenshots, OCR, previews, recorder).
    ScreenRecording,
    /// Read broad user-scope file trees (cleaner, uninstaller leftovers).
    FullDiskAccess,
    /// A chosen folder (downloads watcher, wallpaper library).
    FilesAndFolders,
    /// Toast notifications.
    Notifications,
    /// Drive Explorer/File Explorer automation.
    AutomationFinder,
    /// Drive a media player (macOS: Music/MediaRemote).
    AutomationPlayback,
    /// System audio capture / loopback.
    AudioCapture,
    Microphone,
    Camera,
    /// Package manager + installed-app mutating actions.
    AppManagement,
    Calendar,
}

impl Permission {
    pub const ALL: [Permission; 12] = [
        Permission::Accessibility,
        Permission::ScreenRecording,
        Permission::FullDiskAccess,
        Permission::FilesAndFolders,
        Permission::Notifications,
        Permission::AutomationFinder,
        Permission::AutomationPlayback,
        Permission::AudioCapture,
        Permission::Microphone,
        Permission::Camera,
        Permission::AppManagement,
        Permission::Calendar,
    ];

    /// Stable id, matching the upstream `AppPermission.rawValue` where one exists.
    pub const fn id(self) -> &'static str {
        match self {
            Permission::Accessibility => "accessibility",
            Permission::ScreenRecording => "screenRecording",
            Permission::FullDiskAccess => "fullDiskAccess",
            Permission::FilesAndFolders => "filesAndFolders",
            Permission::Notifications => "notifications",
            Permission::AutomationFinder => "automationFinder",
            Permission::AutomationPlayback => "automationPlayback",
            Permission::AudioCapture => "audioCapture",
            Permission::Microphone => "microphone",
            Permission::Camera => "camera",
            Permission::AppManagement => "appManagement",
            Permission::Calendar => "calendar",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn permission_ids_are_unique() {
        let ids: HashSet<&str> = Permission::ALL.iter().map(|p| p.id()).collect();
        assert_eq!(ids.len(), Permission::ALL.len());
    }

    #[test]
    fn matches_upstream_permission_set() {
        assert_eq!(Permission::ALL.len(), 12);
        assert_eq!(Permission::Accessibility.id(), "accessibility");
        assert_eq!(Permission::AudioCapture.id(), "audioCapture");
    }
}
