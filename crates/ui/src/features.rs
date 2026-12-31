// SPDX-License-Identifier: GPL-3.0-or-later
//! Rows for the Features page.

use zeta_core::{Feature, FeatureGroup, WindowsSupport, is_implemented, windows_support};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeaturesTab {
    All,
    Installed,
    Available,
    ComingLater,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowState {
    Installed,
    Available,
    ComingLater,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeatureRow {
    pub feature: Feature,
    pub title: String,
    pub blurb: String,
    pub state: RowState,
    /// Removed, but its saved settings are still on disk.
    pub settings_kept: bool,
}

pub fn feature_rows(
    installed: &[Feature],
    ever_configured: &[Feature],
    tab: FeaturesTab,
) -> Vec<(FeatureGroup, Vec<FeatureRow>)> {
    let mut out = Vec::new();
    for group in FeatureGroup::ALL {
        let rows: Vec<FeatureRow> = Feature::ALL
            .into_iter()
            .filter(|f| f.group() == group)
            .filter_map(|f| row_for(f, installed, ever_configured, tab))
            .collect();
        if !rows.is_empty() {
            out.push((group, rows));
        }
    }
    out
}

fn row_for(
    feature: Feature,
    installed: &[Feature],
    ever_configured: &[Feature],
    tab: FeaturesTab,
) -> Option<FeatureRow> {
    if windows_support(feature) == WindowsSupport::Drop || zeta_core::merged_into(feature).is_some()
    {
        return None;
    }
    let is_installed = installed.contains(&feature);
    let state = if !is_implemented(feature) {
        RowState::ComingLater
    } else if is_installed {
        RowState::Installed
    } else {
        RowState::Available
    };
    let shown = match tab {
        FeaturesTab::All => true,
        FeaturesTab::Installed => state == RowState::Installed,
        FeaturesTab::Available => state == RowState::Available,
        FeaturesTab::ComingLater => state == RowState::ComingLater,
    };
    shown.then(|| FeatureRow {
        feature,
        title: title_of(feature),
        blurb: blurb_of(feature).into(),
        state,
        settings_kept: !is_installed && ever_configured.contains(&feature),
    })
}

/// Hand-written names for the implemented features; the rest are derived from the id.
pub fn title_of(f: Feature) -> String {
    match f {
        Feature::KeepAwake => "Keep awake".into(),
        Feature::MonitorFocus => "Monitor focus".into(),
        Feature::BatteryTracker => "Battery tracker".into(),
        Feature::WindowPicker => "Window picker".into(),
        Feature::WindowLayout => "Window layout".into(),
        Feature::ClipboardHistory => "Clipboard history".into(),
        Feature::UrlCleaner => "Clean URLs".into(),
        Feature::ScrollInverter => "Reverse scrolling".into(),
        Feature::ScrollHorizontal => "Horizontal scrolling".into(),
        Feature::SmoothScroll => "Smooth scrolling".into(),
        Feature::LinearScroll => "Linear scrolling".into(),
        Feature::Switcher => "Window switcher".into(),
        Feature::WindowMaximizer => "Window maximizer".into(),
        Feature::AutoQuit => "Auto quit".into(),
        Feature::ScrollZoom => "Scroll to zoom".into(),
        Feature::FocusFollowsMouse => "Focus follows mouse".into(),
        Feature::MouseAcceleration => "Mouse acceleration".into(),
        Feature::MouseNavigation => "Side buttons".into(),
        Feature::MouseButtonShortcuts => "Mouse button shortcuts".into(),
        Feature::MiddleClick => "Middle click".into(),
        Feature::MouseClickDebounce => "Click debounce".into(),
        Feature::KeyboardDebounce => "Keyboard debounce".into(),
        Feature::TextSnippets => "Text snippets".into(),
        Feature::SuperKey => "Super key".into(),
        Feature::PastePlain => "Paste as plain text".into(),
        Feature::Shelf => "Shelf".into(),
        Feature::Mixer => "Volume mixer".into(),
        Feature::SoundOutputSwitcher => "Sound output switcher".into(),
        Feature::AudioPriority => "Audio device priority".into(),
        Feature::MicMute => "Mute microphone".into(),
        Feature::Brightness => "Displays".into(),
        Feature::QuickLauncher => "Quick launcher".into(),
        Feature::QuickToggles => "Quick toggles".into(),
        Feature::QuitApps => "Quit apps".into(),
        Feature::ColorPicker => "Color picker".into(),
        Feature::ScreenOCR => "Screen text capture".into(),
        Feature::CleaningMode => "Cleaning mode".into(),
        Feature::MediaTools => "Media tools".into(),
        Feature::Cleaner => "Cleaner".into(),
        Feature::Uninstaller => "Uninstaller".into(),
        Feature::Homebrew => "Package updates".into(),
        Feature::AppUpdates => "App updates".into(),
        Feature::Screenshot => "Screenshots".into(),
        Feature::CameraPreview => "Camera preview".into(),
        Feature::RadialMenu => "Radial menu".into(),
        Feature::Scratchpad => "Scratchpad".into(),
        Feature::CommandBar => "Command bar".into(),
        Feature::ScreenRecorder => "Screen recorder".into(),
        Feature::Wallpaper => "Wallpaper".into(),
        Feature::KillProcess => "Kill process".into(),
        Feature::PortManager => "Port manager".into(),
        Feature::Notch => "Island".into(),
        Feature::NotchCalendar => "Island calendar".into(),
        Feature::NotchNotifications => "Island notifications".into(),
        Feature::NotchGestures => "Island gestures".into(),
        Feature::NotchTimer => "Timer".into(),
        Feature::NotchAccessories => "Accessory battery".into(),
        Feature::NotchLyrics => "Lyrics".into(),
        Feature::NotchQueue => "Media queue".into(),
        Feature::NotchLiveEqualizer => "Live equalizer".into(),
        Feature::NotchDownloads => "Island downloads".into(),
        Feature::NotchAgents => "Coding agents".into(),
        Feature::NotchWatch => "Screen watch".into(),
        Feature::MonitorCPU => "CPU monitor".into(),
        Feature::MonitorGPU => "GPU monitor".into(),
        Feature::MonitorMemory => "Memory monitor".into(),
        Feature::MonitorNetwork => "Network monitor".into(),
        Feature::MonitorDisk => "Disk monitor".into(),
        Feature::MonitorPower => "Power monitor".into(),
        Feature::ConnectedDevices => "Connected devices".into(),
        Feature::ScreenTime => "Screen time".into(),
        _ => humanize(f.id()),
    }
}

pub(crate) fn blurb_of(f: Feature) -> &'static str {
    match f {
        Feature::KeepAwake => "Stop the PC from sleeping, for a set time or until you turn it off.",
        Feature::MonitorFocus => {
            "Move keyboard focus to another display without moving the pointer."
        }
        Feature::BatteryTracker => "Pin a battery level and get low charge alerts on the Island.",
        Feature::WindowPicker => "Find an open window by app, title or display and switch to it.",
        Feature::WindowLayout => "Snap windows to halves, thirds and corners with shortcuts.",
        Feature::ClipboardHistory => "Remember what you copy and paste it again later.",
        Feature::UrlCleaner => "Strip tracking parameters from copied links.",
        Feature::ScrollInverter => "Flip the direction of the mouse wheel.",
        Feature::ScrollHorizontal => "Scroll sideways by holding a key while using the wheel.",
        Feature::SmoothScroll => "Ease wheel scrolling instead of jumping.",
        Feature::LinearScroll => "Make every wheel notch scroll the same distance.",
        Feature::Switcher => "Switch apps and windows with a shortcut and previews.",
        Feature::WindowMaximizer => "Make the maximize button fill the screen the way you like.",
        Feature::AutoQuit => "Quit apps when their last window closes.",
        Feature::ScrollZoom => "Zoom in and out by scrolling with a modifier key.",
        Feature::FocusFollowsMouse => "Focus the window under the pointer without clicking.",
        Feature::MouseAcceleration => "Tune how pointer speed responds to mouse movement.",
        Feature::MouseNavigation => "Use the side mouse buttons for back and forward.",
        Feature::MouseButtonShortcuts => "Assign keyboard shortcuts to extra mouse buttons.",
        Feature::MiddleClick => "Get a middle click from a touchpad or another button.",
        Feature::MouseClickDebounce => "Ignore accidental double clicks from a worn mouse.",
        Feature::KeyboardDebounce => "Ignore accidental double key presses.",
        Feature::TextSnippets => "Type short abbreviations that expand into longer text.",
        Feature::SuperKey => "Turn Caps Lock into a shortcut key.",
        Feature::PastePlain => "Ctrl+Alt+V pastes copied text without its fonts, colours or links.",
        Feature::Shelf => "Park files in a floating shelf while you move them around.",
        Feature::Mixer => "Each app's volume, the output and the mic, in the island.",
        Feature::SoundOutputSwitcher => "Pick where sound plays from the island's Music card.",
        Feature::AudioPriority => "Automatically use your preferred audio devices.",
        Feature::MicMute => "Mute every mic at once with Ctrl+Alt+Shift+M.",
        Feature::Brightness => {
            "Set each monitor's brightness, picture mode and input without its buttons."
        }
        Feature::QuickLauncher => "Ctrl+Alt+O opens your pinned apps, files, folders and sites.",
        Feature::QuickToggles => "Flip common switches like dark mode from one place.",
        Feature::QuitApps => "Close several running apps in one go.",
        Feature::ColorPicker => {
            "Ctrl+Alt+P picks any color on screen and copies it as HEX, RGB or HSL."
        }
        Feature::ScreenOCR => "Ctrl+Alt+T copies text or a QR code from anything on screen.",
        Feature::CleaningMode => "Lock the keyboard while you wipe it down.",
        Feature::MediaTools => "Compress videos, images and GIFs.",
        Feature::Cleaner => "Find and delete build folders, tool caches and installer leftovers.",
        Feature::Uninstaller => {
            "See every installed app and package, and uninstall it its own way."
        }
        Feature::Homebrew => "Keep your command-line packages up to date.",
        Feature::AppUpdates => "Every app winget can update, in one list, one click each.",
        Feature::Screenshot => "Ctrl+Alt+S captures part of the screen to mark up, copy or save.",
        Feature::CameraPreview => "Check your camera in a small floating window.",
        Feature::RadialMenu => "Open a pie menu of actions at the pointer.",
        Feature::Scratchpad => "Jot notes in a window that Ctrl+Alt+N shows and hides.",
        Feature::CommandBar => {
            "Alt+Space or Ctrl+Alt+O: one box for apps, pins, windows, sums and emoji."
        }
        Feature::ScreenRecorder => "Ctrl+Alt+Shift+R records part of the screen to an MP4 video.",
        Feature::Wallpaper => "Change and schedule your desktop wallpaper.",
        Feature::KillProcess => {
            "Search running processes and end them, one, a whole app or a process tree."
        }
        Feature::PortManager => "See which apps listen on which network ports.",
        Feature::Notch => "A small floating island at the top of the screen.",
        Feature::NotchCalendar => "Show your next events in the island.",
        Feature::NotchNotifications => "Show incoming notifications in the island.",
        Feature::NotchGestures => "Control the island with swipes and gestures.",
        Feature::NotchTimer => "Countdowns, focus sessions and a stopwatch in the island.",
        Feature::NotchAccessories => "Show Bluetooth accessory battery levels.",
        Feature::NotchLyrics => "Show synced lyrics for the song that is playing.",
        Feature::NotchQueue => "See and reorder what plays next.",
        Feature::NotchLiveEqualizer => "Show a live equalizer for what is playing.",
        Feature::NotchDownloads => "What is downloading and what just arrived, in the island.",
        Feature::NotchAgents => "Your coding agents: tokens, API value, limits and live work.",
        Feature::NotchWatch => "Get notified when a part of the screen changes.",
        Feature::MonitorCPU => "Watch processor usage.",
        Feature::MonitorGPU => "Watch graphics usage.",
        Feature::MonitorMemory => "Watch memory use.",
        Feature::MonitorNetwork => "Watch network speed and usage.",
        Feature::MonitorDisk => "Watch free space and disk activity.",
        Feature::MonitorPower => "Watch battery level and charging.",
        Feature::ConnectedDevices => "See USB and Bluetooth devices that are connected.",
        Feature::ScreenTime => "See how long you use each app, per day, kept on this PC.",
        _ => "",
    }
}

/// `windowLayout` becomes `Window layout`.
fn humanize(id: &str) -> String {
    let mut out = String::new();
    for c in id.chars() {
        if c.is_uppercase() && !out.is_empty() {
            out.push(' ');
            out.extend(c.to_lowercase());
        } else if out.is_empty() {
            out.extend(c.to_uppercase());
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all_rows(tab: FeaturesTab, installed: &[Feature]) -> Vec<FeatureRow> {
        feature_rows(installed, &[], tab)
            .into_iter()
            .flat_map(|(_, rows)| rows)
            .collect()
    }

    #[test]
    fn drop_features_never_listed() {
        for tab in [
            FeaturesTab::All,
            FeaturesTab::Installed,
            FeaturesTab::Available,
            FeaturesTab::ComingLater,
        ] {
            assert!(
                all_rows(tab, &[Feature::KeepAwake])
                    .iter()
                    .all(|r| windows_support(r.feature) != WindowsSupport::Drop)
            );
        }
        assert!(
            !all_rows(FeaturesTab::All, &[])
                .iter()
                .any(|r| r.feature == Feature::DockPreview)
        );
    }

    #[test]
    fn coming_later_tab_lists_unimplemented_portable() {
        let rows = all_rows(FeaturesTab::ComingLater, &[]);
        assert!(!rows.is_empty());
        for r in &rows {
            assert!(!is_implemented(r.feature));
            assert_ne!(windows_support(r.feature), WindowsSupport::Drop);
            assert_eq!(r.state, RowState::ComingLater);
        }
        assert!(rows.iter().any(|r| r.feature == Feature::Switcher));
    }

    #[test]
    fn the_quick_launcher_is_not_listed_as_its_own_feature() {
        for tab in [
            FeaturesTab::All,
            FeaturesTab::Installed,
            FeaturesTab::Available,
            FeaturesTab::ComingLater,
        ] {
            let rows = all_rows(tab, &[Feature::QuickLauncher]);
            assert!(rows.iter().all(|r| r.feature != Feature::QuickLauncher));
        }
    }

    #[test]
    fn every_listed_feature_has_copy() {
        for f in Feature::ALL {
            if windows_support(f) == WindowsSupport::Drop {
                continue;
            }
            assert!(!title_of(f).is_empty(), "{} has no title", f.id());
            let blurb = blurb_of(f);
            assert!(blurb.ends_with('.'), "{} has no blurb", f.id());
            assert!(blurb.len() <= 75, "{} blurb is long", f.id());
        }
    }

    #[test]
    fn removed_feature_shows_settings_kept() {
        let groups = feature_rows(&[], &[Feature::KeepAwake], FeaturesTab::Available);
        let row = groups
            .into_iter()
            .flat_map(|(_, rows)| rows)
            .find(|r| r.feature == Feature::KeepAwake)
            .expect("keep awake is available");
        assert_eq!(row.state, RowState::Available);
        assert!(row.settings_kept);

        let installed = feature_rows(
            &[Feature::KeepAwake],
            &[Feature::KeepAwake],
            FeaturesTab::Installed,
        );
        assert!(
            installed
                .iter()
                .flat_map(|(_, r)| r)
                .all(|r| !r.settings_kept)
        );
    }
}
