// SPDX-License-Identifier: GPL-3.0-or-later
//! The services behind the tray, owned in one place so a UI can drive them.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use zeta_clipboard::{Entry, History};
use zeta_core::Feature;
use zeta_settings::{IMPLEMENTED_FEATURES, LoadSource, Settings, Store};
use zeta_ui::pages::clipboard::ClipboardAction;
use zeta_win::{AwakeMode, KeepAwake, LayoutService, ScrollHook, Tray, TrayEvent};

use crate::status::FeatureStatus;
use crate::{
    CLEAN_CLIPBOARD_HOTKEY, MIC_MUTE_HOTKEY, PASTE_PLAIN_HOTKEY, bindings, clean_clipboard,
    configure_hotkeys, fmt_rect, layout_service, record_clipboard, scroll_preferences,
    scroll_service_requested, url_rules,
};

/// The operating-system side of the runtime, behind a trait so tests can fake it.
pub trait Services {
    fn scroll_start(&mut self, preferences: zeta_scroll::Preferences) -> Result<(), String>;
    fn scroll_stop(&mut self);
    fn scroll_running(&self) -> bool;
    fn drag_running(&self) -> bool;
    fn side_running(&self) -> bool;
    fn scroll_update(&mut self, preferences: zeta_scroll::Preferences);
    /// Registers the shortcuts; returns the ids another app already owns.
    fn configure_hotkeys(&mut self, settings: &Settings) -> Vec<u32>;
    /// Unregister every shortcut until the next `configure_hotkeys`.
    fn release_hotkeys(&mut self);
    fn hotkey_count(&self) -> usize;
    fn keep_awake_acquire(&mut self, mode: AwakeMode) -> Result<(), String>;
    fn keep_awake_release(&mut self) -> Result<(), String>;
    fn keep_awake_active(&self) -> bool;
    /// Battery percent while unplugged; `None` on mains power.
    fn battery_discharging(&self) -> Option<u8>;
    /// Run text snippets with these (trigger, text) pairs; `None` stops them.
    fn snippets(&mut self, list: Option<crate::snippets::List>);
    /// Side buttons go Back/Forward in these programs; `None` stops it.
    fn side_buttons(&mut self, apps: Option<Vec<String>>);
    /// Scroll by moving the mouse while a trigger is held; `None` stops it.
    fn drag_scroll(&mut self, config: Option<zeta_win::dragscroll::Config>);
}

pub struct RealServices {
    keep_awake: KeepAwake,
    scroll: Option<ScrollHook>,
    snippets: Option<crate::snippets::Snippets>,
    side_buttons: Option<zeta_win::sidebuttons::SideButtons>,
    drag_scroll: Option<zeta_win::dragscroll::DragScroll>,
    hotkeys: zeta_win::hotkeys::Hotkeys,
}

impl RealServices {
    pub fn new(hotkeys: zeta_win::hotkeys::Hotkeys) -> Self {
        Self {
            keep_awake: KeepAwake::new(),
            scroll: None,
            snippets: None,
            side_buttons: None,
            drag_scroll: None,
            hotkeys,
        }
    }
}

impl Services for RealServices {
    fn scroll_start(&mut self, preferences: zeta_scroll::Preferences) -> Result<(), String> {
        let hook = ScrollHook::start(preferences).map_err(|err| err.to_string())?;
        self.scroll = Some(hook);
        Ok(())
    }
    fn scroll_stop(&mut self) {
        self.scroll = None;
    }
    fn scroll_running(&self) -> bool {
        self.scroll.is_some()
    }
    fn drag_running(&self) -> bool {
        self.drag_scroll.is_some()
    }
    fn side_running(&self) -> bool {
        self.side_buttons.is_some()
    }
    fn scroll_update(&mut self, preferences: zeta_scroll::Preferences) {
        if let Some(hook) = &self.scroll {
            hook.update(preferences);
        }
    }
    fn configure_hotkeys(&mut self, settings: &Settings) -> Vec<u32> {
        configure_hotkeys(&mut self.hotkeys, settings)
    }
    fn release_hotkeys(&mut self) {
        self.hotkeys.unregister_all();
    }
    fn hotkey_count(&self) -> usize {
        self.hotkeys.len()
    }
    fn keep_awake_acquire(&mut self, mode: AwakeMode) -> Result<(), String> {
        self.keep_awake.acquire(mode).map_err(|err| err.to_string())
    }
    fn keep_awake_release(&mut self) -> Result<(), String> {
        self.keep_awake.release().map_err(|err| err.to_string())
    }
    fn keep_awake_active(&self) -> bool {
        self.keep_awake.is_active()
    }
    fn battery_discharging(&self) -> Option<u8> {
        zeta_win::battery_discharging()
    }
    fn side_buttons(&mut self, apps: Option<Vec<String>>) {
        match (apps, &self.side_buttons) {
            (None, _) => {
                if self.side_buttons.take().is_some() {
                    out!("side buttons: mouse hook removed");
                }
            }
            (Some(apps), Some(running)) => running.update(&apps),
            (Some(apps), None) => match zeta_win::sidebuttons::SideButtons::start(&apps) {
                Ok(running) => {
                    out!("side buttons: mouse hook installed");
                    self.side_buttons = Some(running);
                }
                Err(err) => elog!("side buttons: cannot start: {err}"),
            },
        }
    }
    fn drag_scroll(&mut self, config: Option<zeta_win::dragscroll::Config>) {
        match (config, &self.drag_scroll) {
            (None, _) => {
                if self.drag_scroll.take().is_some() {
                    out!("drag scroll: mouse hook removed");
                }
            }
            (Some(config), Some(running)) => running.update(config),
            (Some(config), None) => match zeta_win::dragscroll::DragScroll::start(config) {
                Ok(running) => {
                    out!("drag scroll: mouse hook installed");
                    self.drag_scroll = Some(running);
                }
                Err(err) => elog!("drag scroll: cannot start: {err}"),
            },
        }
    }
    fn snippets(&mut self, list: Option<crate::snippets::List>) {
        match (list, &self.snippets) {
            (None, _) => {
                if self.snippets.take().is_some() {
                    out!("snippets: keyboard hook removed");
                }
            }
            (Some(list), Some(running)) => running.set(list),
            (Some(list), None) => match crate::snippets::Snippets::start(list) {
                Ok(running) => {
                    out!("snippets: keyboard hook installed");
                    self.snippets = Some(running);
                }
                Err(err) => elog!("snippets: cannot start: {err}"),
            },
        }
    }
}

pub struct Runtime<S: Services = RealServices> {
    services: S,
    store: Store,
    settings: Settings,
    history: Option<History>,
    shelf: Option<zeta_shelf::Shelf>,
    timer: Option<zeta_timer::Timer>,
    /// Mic mute, while that feature is installed.
    mic: Option<crate::mic::MicMute>,
    /// System readings, started when first asked for while a monitor
    /// feature is installed; shared by the island and the Monitor page.
    monitor: std::cell::RefCell<Option<crate::monitor::Monitor>>,
    layout: Option<LayoutService>,
    scroll_failure: Option<String>,
    awake_failure: Option<String>,
    /// When Keep Awake last went from off to on; its duration counts from here.
    awake_since: Option<Instant>,
    unavailable_hotkeys: Vec<u32>,
    corrupt_reported: bool,
    tray_stale: bool,
    subscribers: Vec<Box<dyn Fn()>>,
}

impl Runtime<RealServices> {
    /// `hotkeys` must be bound to the tray window when Slint owns the loop.
    pub fn start(store: Store, hotkeys: zeta_win::hotkeys::Hotkeys) -> Self {
        Self::with_services(store, RealServices::new(hotkeys))
    }
}

impl<S: Services> Runtime<S> {
    pub fn with_services(store: Store, services: S) -> Self {
        let loaded = store.load();
        for warning in &loaded.warnings {
            elog!("settings: {warning}");
        }
        if loaded.source == LoadSource::Recovered {
            elog!("settings were unreadable; running on defaults (file left untouched)");
        }
        let mut runtime = Self {
            services,
            store,
            settings: loaded.settings,
            history: None,
            shelf: None,
            timer: None,
            mic: None,
            monitor: Default::default(),
            layout: None,
            scroll_failure: None,
            awake_failure: None,
            awake_since: None,
            unavailable_hotkeys: Vec::new(),
            corrupt_reported: loaded.source == LoadSource::Recovered,
            tray_stale: false,
            subscribers: Vec::new(),
        };
        runtime.reconcile();
        out!(
            "hotkeys: {} active, {} unavailable",
            runtime.services.hotkey_count(),
            runtime.unavailable_hotkeys.len()
        );
        runtime
    }

    pub fn drag_running(&self) -> bool {
        self.services.drag_running()
    }

    pub fn wheel_running(&self) -> bool {
        self.services.scroll_running()
    }

    fn has_scrolling_page(&self) -> bool {
        crate::scroll_service_installed(&self.settings)
            || self.settings.is_installed(Feature::MouseNavigation)
    }

    pub fn scrolling_summary(&self) -> String {
        let mut parts = Vec::new();
        if self.drag_running() {
            parts.push("Scroll without a wheel");
        } else if self.settings.mouse.drag_scroll && self.has_scrolling_page() {
            parts.push("Scroll without a wheel failed to start");
        }
        if self.wheel_running() {
            parts.push("Mouse wheel tweaks");
        }
        if self.services.side_running() {
            parts.push("Side buttons");
        } else if self.settings.is_installed(Feature::MouseNavigation)
            && !zeta_ui::pages::scrolling::parse_excluded(&self.settings.mouse.back_forward_apps)
                .is_empty()
        {
            parts.push("Side buttons failed to start");
        }
        if parts.is_empty() {
            "Off".into()
        } else {
            parts.join(" · ")
        }
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    pub fn status(&self, feature: Feature) -> FeatureStatus {
        if !IMPLEMENTED_FEATURES.contains(&feature) || !self.settings.is_installed(feature) {
            return FeatureStatus::Removed;
        }
        let running = match feature {
            Feature::KeepAwake => {
                if let Some(reason) = &self.awake_failure {
                    return FeatureStatus::Failed(reason.clone());
                }
                self.services.keep_awake_active()
            }
            Feature::ScrollInverter
            | Feature::ScrollHorizontal
            | Feature::SmoothScroll
            | Feature::LinearScroll => {
                if let Some(reason) = &self.scroll_failure {
                    return FeatureStatus::Failed(reason.clone());
                }
                self.services.scroll_running()
            }
            Feature::Notch => self.settings.island.enabled,
            _ => true,
        };
        if running {
            FeatureStatus::Running
        } else {
            FeatureStatus::Off
        }
    }

    pub fn set_enabled(&mut self, feature: Feature, on: bool) -> FeatureStatus {
        if !self.settings.is_installed(feature) {
            return FeatureStatus::Removed;
        }
        if feature == Feature::KeepAwake {
            self.set_keep_awake(on);
            self.settings
                .set_enabled(feature, self.services.keep_awake_active());
            self.persist();
        } else {
            self.settings.set_enabled(feature, on);
            self.persist();
            self.reconcile();
        }
        self.tray_stale = true;
        self.notify();
        self.status(feature)
    }

    #[cfg(test)]
    pub fn install(&mut self, feature: Feature) -> FeatureStatus {
        self.change_availability(feature, true)
    }

    #[cfg(test)]
    pub fn remove(&mut self, feature: Feature) {
        self.change_availability(feature, false);
    }

    /// The Features page's Install / Remove buttons.
    pub fn set_feature_installed(&mut self, feature: Feature, install: bool) -> FeatureStatus {
        self.change_availability(feature, install)
    }

    /// Removed features whose settings differ from the defaults; Install brings
    /// them back as they were.
    pub fn settings_kept(&self) -> Vec<Feature> {
        let s = &self.settings;
        let defaults = Settings::default();
        IMPLEMENTED_FEATURES
            .iter()
            .copied()
            .filter(|f| !s.is_installed(*f))
            .filter(|f| match f {
                Feature::KeepAwake => s.keep_awake != defaults.keep_awake,
                Feature::MonitorFocus => s.window_layout.focus != defaults.window_layout.focus,
                Feature::BatteryTracker => s.batteries != defaults.batteries,
                Feature::WindowLayout => {
                    let mut layout = s.window_layout.clone();
                    layout.focus = Default::default();
                    layout != defaults.window_layout
                }
                Feature::UrlCleaner => s.url_cleaner != defaults.url_cleaner,
                Feature::ClipboardHistory => self.history_path().exists(),
                Feature::ScrollInverter => s.scroll.invert_vertical || s.scroll.invert_horizontal,
                Feature::ScrollHorizontal => {
                    s.scroll.horizontal_modifier != defaults.scroll.horizontal_modifier
                }
                Feature::SmoothScroll => s.scroll.smooth,
                Feature::LinearScroll => s.scroll.linear,
                Feature::Notch => s.island != defaults.island,
                Feature::Shelf => self.shelf_path().exists(),
                Feature::NotchTimer => self.timer_path().exists(),
                Feature::MicMute => self.mic_path().exists(),
                Feature::NotchLyrics => s.island.lyrics_online,
                _ => false,
            })
            .collect()
    }

    /// Change the link-cleaning rules and save them; false when nothing changed.
    pub fn edit_url_rules(
        &mut self,
        edit: impl FnOnce(&mut zeta_urlcleaner::Rules) -> bool,
    ) -> bool {
        let mut rules = url_rules(&self.settings);
        if !edit(&mut rules) {
            return false;
        }
        let (global, sites, disabled) = rules.to_settings();
        self.update(|settings| {
            settings.url_cleaner.global_params = global;
            settings.url_cleaner.site_params = sites;
            settings.url_cleaner.disabled_params = disabled;
        });
        true
    }

    /// Shortcut ids Windows refused because another app registered them first.
    pub fn unavailable_hotkeys(&self) -> &[u32] {
        &self.unavailable_hotkeys
    }

    /// When Keep Awake turns itself off; `None` when it is off or has no duration.
    pub fn keep_awake_ends(&self) -> Option<Instant> {
        if !self.services.keep_awake_active() {
            return None;
        }
        let minutes = self.settings.keep_awake.duration_minutes?;
        Some(self.awake_since? + Duration::from_secs(u64::from(minutes) * 60))
    }

    /// Ends Keep Awake when its time is up or the battery falls below the floor.
    pub fn check_keep_awake(&mut self, now: Instant) {
        if !self.services.keep_awake_active() {
            return;
        }
        let awake = &self.settings.keep_awake;
        let expired = match (awake.duration_minutes, self.awake_since) {
            (Some(minutes), Some(since)) => {
                now >= since + Duration::from_secs(u64::from(minutes) * 60)
            }
            _ => false,
        };
        let low = match (awake.battery_floor, self.services.battery_discharging()) {
            (Some(floor), Some(percent)) => percent < floor,
            _ => false,
        };
        if expired || low {
            out!(
                "keep awake: off ({})",
                if expired {
                    "time is up"
                } else {
                    "battery is low"
                }
            );
            self.set_enabled(Feature::KeepAwake, false);
        }
    }

    /// Let go of every shortcut while a new one is being recorded, so
    /// pressing one Zeta already uses does not run it; `false` takes them back.
    pub fn pause_hotkeys(&mut self, paused: bool) {
        if paused {
            self.services.release_hotkeys();
        } else {
            self.unavailable_hotkeys = self.services.configure_hotkeys(&self.settings);
        }
    }

    pub fn update(&mut self, edit: impl FnOnce(&mut Settings)) {
        edit(&mut self.settings);
        self.persist();
        self.reconcile();
        self.notify();
    }

    pub fn remember_section(&mut self, key: &str) {
        if self.settings.island.last_section != key {
            self.settings.island.last_section = key.to_owned();
            self.persist();
        }
    }

    pub fn history(&self) -> Option<&History> {
        self.history.as_ref()
    }

    #[cfg(test)]
    pub fn history_mut(&mut self) -> Option<&mut History> {
        self.history.as_mut()
    }

    /// Call after editing through `history_mut`; saves and tells subscribers.
    pub fn save_history(&mut self) {
        if let Some(history) = &self.history
            && let Err(err) = history.save(&self.history_path())
        {
            elog!("clipboard save failed: {err}");
        }
        self.notify();
    }

    pub fn shelf(&self) -> Option<&zeta_shelf::Shelf> {
        self.shelf.as_ref()
    }

    /// Change the shelf; `edit` returns whether anything changed, and only
    /// then is it saved and subscribers told.
    pub fn shelf_edit(&mut self, edit: impl FnOnce(&mut zeta_shelf::Shelf) -> bool) -> bool {
        let path = self.shelf_path();
        let Some(shelf) = self.shelf.as_mut() else {
            return false;
        };
        if !edit(shelf) {
            return false;
        }
        if let Err(err) = shelf.save(&path) {
            elog!("shelf save failed: {err}");
        }
        self.notify();
        true
    }

    /// The mics are held muted.
    /// Which readings are installed, in [`crate::monitor::MEASURES`] order.
    pub fn measures(&self) -> [bool; 6] {
        crate::monitor::MEASURES.map(|feature| self.settings.is_installed(feature))
    }

    /// The readings while a monitor feature is installed: starts the reader
    /// the first time and stops it once none is.
    pub fn monitor(&self) -> Option<std::cell::Ref<'_, crate::monitor::Monitor>> {
        let any = self.measures().iter().any(|on| *on);
        {
            let mut slot = self.monitor.borrow_mut();
            if !any {
                *slot = None;
                return None;
            }
            slot.get_or_insert_with(crate::monitor::Monitor::start);
        }
        std::cell::Ref::filter_map(self.monitor.borrow(), Option::as_ref).ok()
    }

    pub fn mic_muting(&self) -> bool {
        self.mic.as_ref().is_some_and(crate::mic::MicMute::muting)
    }

    /// A mic refused the last change.
    pub fn mic_failed(&self) -> bool {
        self.mic.as_ref().is_some_and(crate::mic::MicMute::failed)
    }

    /// Mute or unmute every mic; false when mic mute is not installed.
    pub fn set_mic_muting(&mut self, muting: bool) -> bool {
        match &self.mic {
            Some(mic) => {
                mic.set(muting);
                true
            }
            None => false,
        }
    }

    pub fn timer(&self) -> Option<&zeta_timer::Timer> {
        self.timer.as_ref()
    }

    /// Change the timer and save it when `edit` says something changed.
    /// Subscribers are not told: only the island shows the timer, and it
    /// reads it every beat.
    pub fn timer_edit(&mut self, edit: impl FnOnce(&mut zeta_timer::Timer) -> bool) -> bool {
        let path = self.timer_path();
        let Some(timer) = self.timer.as_mut() else {
            return false;
        };
        if !edit(timer) {
            return false;
        }
        if let Err(err) = timer.save(&path) {
            elog!("timer save failed: {err}");
        }
        true
    }

    /// Change the timer without saving: the minutes while the ruler is
    /// dragged. The next saved change writes them too.
    pub fn timer_adjust(&mut self, edit: impl FnOnce(&mut zeta_timer::Timer) -> bool) -> bool {
        self.timer.as_mut().is_some_and(edit)
    }

    /// Pin, delete or clear from the Clipboard page. Copy needs the OS
    /// clipboard, so the caller does it with `clipboard_entry`.
    pub fn clipboard_action(&mut self, action: ClipboardAction) {
        let Some(history) = self.history.as_mut() else {
            return;
        };
        let changed = match action {
            ClipboardAction::Pin(index, at, pinned) => {
                locate(history, index, at).is_some_and(|index| history.set_pinned(index, pinned))
            }
            ClipboardAction::Delete(index, at) => {
                locate(history, index, at).is_some_and(|index| history.remove(index))
            }
            ClipboardAction::ClearUnpinned => {
                history.clear();
                true
            }
            ClipboardAction::Copy(..) => false,
        };
        if changed {
            self.save_history();
        }
    }

    pub fn clipboard_entry(&self, index: usize, at: u64) -> Option<Entry> {
        let history = self.history.as_ref()?;
        history.entries.get(locate(history, index, at)?).cloned()
    }

    /// Where picture entries keep their bytes.
    pub fn clipboard_images_dir(&self) -> PathBuf {
        self.store.root().join("clipboard-images")
    }

    /// `f` runs after any state change so open UI can refresh.
    pub fn subscribe(&mut self, f: Box<dyn Fn()>) {
        self.subscribers.push(f);
    }

    pub fn shutdown(&mut self) {
        let _ = self.services.keep_awake_release();
    }

    pub fn handle_tray(&mut self, event: TrayEvent, tray: &mut Tray) {
        match event {
            TrayEvent::Hotkey(id) if id == CLEAN_CLIPBOARD_HOTKEY => self.clean_link(),
            TrayEvent::Hotkey(id) if id == PASTE_PLAIN_HOTKEY => self.paste_plain(),
            TrayEvent::Hotkey(id) if id == MIC_MUTE_HOTKEY => {
                if let Some(mic) = &self.mic {
                    mic.toggle();
                }
            }
            TrayEvent::Hotkey(id) => self.place_window(id),
            TrayEvent::Clipboard => self.record_clipboard(),
            TrayEvent::Tick => {
                self.refresh_from_disk();
                self.check_keep_awake(Instant::now());
            }
            // The windows are the UI host's; the event loop routes these there.
            TrayEvent::ShowSettings(_)
            | TrayEvent::LeftClick
            | TrayEvent::Quit
            | TrayEvent::RightClick => {}
        }
        self.sync_tray(tray);
    }

    /// Push menu state to the tray after changes made outside a tray event.
    pub fn sync_tray(&mut self, tray: &mut Tray) {
        if !std::mem::take(&mut self.tray_stale) {
            return;
        }
        let settings = &self.settings;
        tray.set_clipboard_listening(
            settings.is_installed(Feature::ClipboardHistory)
                || (settings.is_installed(Feature::UrlCleaner) && settings.url_cleaner.auto_clean),
        );
    }

    fn change_availability(&mut self, feature: Feature, install: bool) -> FeatureStatus {
        if !IMPLEMENTED_FEATURES.contains(&feature) {
            return FeatureStatus::Removed;
        }
        let (mut availability, _) = self.settings.availability();
        if install {
            availability.install(feature);
        } else {
            availability.uninstall(feature);
        }
        self.settings.set_availability(&availability);
        self.persist();
        self.reconcile();
        self.notify();
        self.status(feature)
    }

    fn persist(&self) {
        if let Err(err) = self.store.save(&self.settings) {
            elog!("settings save failed: {err}");
        }
    }

    fn notify(&self) {
        for subscriber in &self.subscribers {
            subscriber();
        }
    }

    /// Where settings and history live (shown on the General page).
    pub fn data_root(&self) -> &std::path::Path {
        self.store.root()
    }

    fn history_path(&self) -> PathBuf {
        self.store.root().join("clipboard.json")
    }

    fn shelf_path(&self) -> PathBuf {
        self.store.root().join("shelf.json")
    }

    fn mic_path(&self) -> PathBuf {
        self.store.root().join("mic.json")
    }

    fn timer_path(&self) -> PathBuf {
        self.store.root().join("timer.json")
    }

    fn set_keep_awake(&mut self, on: bool) {
        let result = if on {
            let mode = if self.settings.keep_awake.include_display {
                AwakeMode::SystemAndDisplay
            } else {
                AwakeMode::System
            };
            self.services.keep_awake_acquire(mode)
        } else {
            self.services.keep_awake_release()
        };
        match result {
            Ok(()) => {
                self.awake_failure = None;
                self.awake_since = if on {
                    self.awake_since.or(Some(Instant::now()))
                } else {
                    None
                };
            }
            Err(err) => {
                elog!(
                    "keep awake {}failed: {err}",
                    if on { "" } else { "release " }
                );
                self.awake_failure = Some(err);
            }
        }
    }

    /// Make the services match `self.settings`.
    fn reconcile(&mut self) {
        let wanted = self.settings.is_installed(Feature::KeepAwake)
            && self.settings.is_enabled(Feature::KeepAwake);
        self.set_keep_awake(wanted);
        self.tray_stale = true;

        match (
            self.settings.is_installed(Feature::ClipboardHistory),
            self.history.is_some(),
        ) {
            (true, false) => {
                let history = History::load(&self.history_path());
                let swept = history.sweep_images();
                self.history = Some(history);
                if swept > 0 {
                    self.save_history();
                }
            }
            (false, true) => self.history = None,
            _ => {}
        }
        match (
            self.settings.is_installed(Feature::Shelf),
            self.shelf.is_some(),
        ) {
            (true, false) => self.shelf = Some(zeta_shelf::Shelf::load(&self.shelf_path())),
            (false, true) => self.shelf = None,
            _ => {}
        }
        match (
            self.settings.is_installed(Feature::NotchTimer),
            self.timer.is_some(),
        ) {
            (true, false) => self.timer = Some(zeta_timer::Timer::load(&self.timer_path())),
            (false, true) => self.timer = None,
            _ => {}
        }
        match (
            self.settings.is_installed(Feature::MicMute),
            self.mic.is_some(),
        ) {
            (true, false) => self.mic = Some(crate::mic::MicMute::start(self.mic_path())),
            (false, true) => {
                // Removing mic mute gives the mics back first.
                if let Some(mic) = self.mic.take() {
                    mic.set(false);
                }
            }
            _ => {}
        }
        self.layout = layout_service(&self.settings);
        let snippets = self.settings.is_installed(Feature::TextSnippets).then(|| {
            self.settings
                .snippets
                .items
                .iter()
                .map(|s| (s.trigger.clone(), s.text.clone()))
                .collect()
        });
        self.services.snippets(snippets);
        // Only while some app is listed: an empty list needs no hook.
        let side =
            zeta_ui::pages::scrolling::parse_excluded(&self.settings.mouse.back_forward_apps);
        self.services.side_buttons(
            (self.settings.is_installed(Feature::MouseNavigation) && !side.is_empty())
                .then_some(side),
        );
        let mouse = &self.settings.mouse;
        let has_page = self.has_scrolling_page();
        self.services
            .drag_scroll((has_page && mouse.drag_scroll).then(|| {
                use zeta_win::dragscroll::{Config, Gesture, Trigger};
                Config {
                    trigger: match mouse.drag_trigger.as_str() {
                        "middle" => Trigger::Middle,
                        "back" => Trigger::Back,
                        "keys" => Trigger::Keys,
                        _ => Trigger::Right,
                    },
                    gesture: match mouse.drag_gesture.as_str() {
                        "circle" => Gesture::Circle,
                        _ => Gesture::Swipe,
                    },
                    speed: match mouse.drag_speed {
                        i8::MIN..=-1 => 0.55,
                        0 => 1.0,
                        _ => 1.8,
                    },
                    reverse: mouse.drag_reverse,
                }
            }));
        self.unavailable_hotkeys = self.services.configure_hotkeys(&self.settings);

        let preferences = scroll_preferences(&self.settings);
        match (
            scroll_service_requested(&self.settings),
            self.services.scroll_running(),
        ) {
            (true, false) => match self.services.scroll_start(preferences) {
                Ok(()) => {
                    self.scroll_failure = None;
                    out!("scroll hook: installed");
                }
                Err(err) => {
                    elog!("scroll hook failed: {err}");
                    self.scroll_failure = Some(err);
                }
            },
            (false, true) => {
                self.services.scroll_stop();
                self.scroll_failure = None;
                out!("scroll hook: removed");
            }
            (true, true) => {
                self.services.scroll_update(preferences);
                out!("scroll settings updated");
            }
            (false, false) => self.scroll_failure = None,
        }
    }

    /// Picks up edits made by the CLI. An unreadable file
    /// keeps the last good settings.
    fn refresh_from_disk(&mut self) {
        let loaded = self.store.load();
        if loaded.source == LoadSource::Recovered {
            if !self.corrupt_reported {
                elog!("settings are unreadable; keeping the last good copy");
                self.corrupt_reported = true;
            }
            return;
        }
        self.corrupt_reported = false;
        if loaded.settings == self.settings {
            return;
        }
        self.settings = loaded.settings;
        self.reconcile();
        self.notify();
    }

    /// On its own thread: it waits for the shortcut's keys to be let go and
    /// for the app to read the text before putting the original back.
    fn paste_plain(&self) {
        if !self.settings.is_installed(Feature::PastePlain) {
            return;
        }
        let spawned = std::thread::Builder::new()
            .name("zeta-paste".into())
            .spawn(|| match zeta_win::paste::paste_plain() {
                Ok(pasted) => out!("paste plain: {pasted:?}"),
                Err(err) => elog!("paste plain: {err}"),
            });
        if let Err(err) = spawned {
            elog!("paste plain: cannot start: {err}");
        }
    }

    fn clean_link(&self) {
        if !self.settings.is_installed(Feature::UrlCleaner) {
            return;
        }
        match clean_clipboard(&url_rules(&self.settings)) {
            Some(removed) => out!("clipboard clean: removed {}", removed.join(", ")),
            None => out!("clipboard clean: nothing to remove"),
        }
    }

    fn place_window(&mut self, id: u32) {
        let Some(layout) = self.layout.as_mut() else {
            return;
        };
        let Some(action) = bindings::action_for(id) else {
            return;
        };
        match layout.apply_foreground(action) {
            Ok(Some(outcome)) => {
                out!("{:<18} -> {}", action.id(), fmt_rect(outcome.actual))
            }
            Ok(None) => out!(
                "{:<18} -> no eligible window (foreground must be visible, resizable, not Zeta)",
                action.id()
            ),
            Err(err) => elog!("{:<18} failed: {err}", action.id()),
        }
    }

    fn record_clipboard(&mut self) {
        // An entry Zeta put back itself is not a new copy.
        if zeta_win::clipboard::is_replayed() {
            return;
        }
        let cleaner_on =
            self.settings.is_installed(Feature::UrlCleaner) && self.settings.url_cleaner.auto_clean;
        let rules = url_rules(&self.settings);
        if let Some(history) = self.history.as_mut() {
            if record_clipboard(history, cleaner_on, &rules).is_some() {
                out!("clipboard: {} entr(ies)", history.len());
                self.notify();
            }
        } else if cleaner_on {
            let _ = clean_clipboard(&rules);
        }
    }
}

/// The row the page meant: `index` unless entries moved since, then by time.
fn locate(history: &History, index: usize, at: u64) -> Option<usize> {
    match history.entries.get(index) {
        Some(entry) if entry.at == at => Some(index),
        _ => history.entries.iter().position(|entry| entry.at == at),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::time::{Duration, Instant};
    use zeta_core::Feature;
    use zeta_settings::Store;
    use zeta_win::{Tray, TrayEvent};

    use crate::status::FeatureStatus;
    use zeta_ui::pages::clipboard::ClipboardAction;

    #[derive(Default)]
    struct FakeState {
        scroll_error: Option<String>,
        scroll_running: bool,
        drag: bool,
        side: bool,
        scroll_stops: u32,
        awake: bool,
        /// Percent while running on battery; `None` when plugged in.
        battery: Option<u8>,
        /// Hotkey ids that "another app" already owns.
        hotkey_failures: Vec<u32>,
    }

    struct Fake(Rc<RefCell<FakeState>>);

    impl Services for Fake {
        fn snippets(&mut self, _: Option<crate::snippets::List>) {}
        fn side_buttons(&mut self, apps: Option<Vec<String>>) {
            self.0.borrow_mut().side = apps.is_some();
        }
        fn drag_scroll(&mut self, cfg: Option<zeta_win::dragscroll::Config>) {
            self.0.borrow_mut().drag = cfg.is_some();
        }
        fn drag_running(&self) -> bool {
            self.0.borrow().drag
        }
        fn side_running(&self) -> bool {
            self.0.borrow().side
        }
        fn scroll_start(&mut self, _: zeta_scroll::Preferences) -> Result<(), String> {
            let mut state = self.0.borrow_mut();
            match state.scroll_error.clone() {
                Some(reason) => Err(reason),
                None => {
                    state.scroll_running = true;
                    Ok(())
                }
            }
        }
        fn scroll_stop(&mut self) {
            let mut state = self.0.borrow_mut();
            state.scroll_running = false;
            state.scroll_stops += 1;
        }
        fn scroll_running(&self) -> bool {
            self.0.borrow().scroll_running
        }
        fn scroll_update(&mut self, _: zeta_scroll::Preferences) {}
        fn configure_hotkeys(&mut self, _: &Settings) -> Vec<u32> {
            self.0.borrow().hotkey_failures.clone()
        }
        fn release_hotkeys(&mut self) {}
        fn hotkey_count(&self) -> usize {
            0
        }
        fn keep_awake_acquire(&mut self, _: zeta_win::AwakeMode) -> Result<(), String> {
            self.0.borrow_mut().awake = true;
            Ok(())
        }
        fn keep_awake_release(&mut self) -> Result<(), String> {
            self.0.borrow_mut().awake = false;
            Ok(())
        }
        fn keep_awake_active(&self) -> bool {
            self.0.borrow().awake
        }
        fn battery_discharging(&self) -> Option<u8> {
            self.0.borrow().battery
        }
    }

    fn sandbox(name: &str) -> Store {
        let root = std::env::temp_dir().join(format!("zeta-runtime-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        Store::at(root)
    }

    fn start(store: Store, state: &Rc<RefCell<FakeState>>) -> Runtime<Fake> {
        Runtime::with_services(store, Fake(state.clone()))
    }

    #[test]
    fn split_tools_keep_their_settings_without_reinstalling_after_restart() {
        let store = sandbox("separate-tools");
        let state = Rc::new(RefCell::new(FakeState::default()));
        let mut runtime = start(store.clone(), &state);
        runtime.update(|s| {
            s.window_layout.focus.enabled = true;
            s.window_layout.focus.display_keys[1] = "Ctrl+F8".into();
            s.batteries.enabled = true;
        });
        runtime.remove(Feature::WindowLayout);
        runtime.remove(Feature::CommandBar);
        assert!(runtime.settings().is_installed(Feature::MonitorFocus));
        assert!(crate::command_bar::available(runtime.settings()));
        for tool in [
            Feature::MonitorFocus,
            Feature::BatteryTracker,
            Feature::WindowPicker,
        ] {
            runtime.remove(tool);
        }
        drop(runtime);
        let mut runtime = start(store, &state);
        assert!(!crate::command_bar::available(runtime.settings()));
        assert!(!crate::batteries::view(runtime.settings()).installed);
        assert!(runtime.settings().is_installed(Feature::ConnectedDevices));
        assert!(runtime.settings_kept().contains(&Feature::MonitorFocus));
        runtime.install(Feature::MonitorFocus);
        runtime.install(Feature::BatteryTracker);
        runtime.install(Feature::CommandBar);
        assert!(runtime.settings().batteries.enabled);
        assert!(runtime.settings().window_layout.focus.enabled);
        assert_eq!(
            runtime.settings().window_layout.focus.display_keys[1],
            "Ctrl+F8"
        );
        assert!(crate::command_bar::available(runtime.settings()));
        assert!(!runtime.settings().is_installed(Feature::WindowPicker));
    }

    #[test]
    fn independent_scrolling_controls_and_last_removal() {
        let store = sandbox("independent-scroll");
        let mut settings = Settings::default();
        settings.scroll.enabled = false;
        settings.mouse.drag_scroll = true;
        settings.mouse.back_forward_apps = "browser.exe".into();
        let mut installed = zeta_core::Availability::new();
        installed.install(Feature::SmoothScroll);
        settings.set_availability(&installed);
        store.save(&settings).unwrap();
        let state = Rc::new(RefCell::new(FakeState::default()));
        let mut runtime = start(store, &state);
        assert_eq!(runtime.scrolling_summary(), "Scroll without a wheel");
        runtime.install(Feature::MouseNavigation);
        assert_eq!(
            runtime.scrolling_summary(),
            "Scroll without a wheel · Side buttons"
        );
        runtime.update(|s| s.scroll.enabled = true);
        assert!(runtime.scrolling_summary().contains("Mouse wheel tweaks"));
        runtime.remove(Feature::SmoothScroll);
        runtime.remove(Feature::MouseNavigation);
        assert!(!runtime.drag_running());
        assert_eq!(runtime.scrolling_summary(), "Off");
        runtime.install(Feature::SmoothScroll);
        assert!(runtime.drag_running());
    }

    #[test]
    fn failed_start_reports_reason() {
        let store = sandbox("failed");
        let mut settings = Settings::default();
        settings.scroll.enabled = true;
        store.save(&settings).unwrap();
        let state = Rc::new(RefCell::new(FakeState {
            scroll_error: Some("hook refused".into()),
            ..Default::default()
        }));
        let mut runtime = start(store, &state);
        let expected = FeatureStatus::Failed("hook refused".into());
        assert_eq!(runtime.install(Feature::ScrollInverter), expected);
        assert_eq!(runtime.status(Feature::ScrollInverter), expected);
    }

    #[test]
    fn remove_stops_and_keeps_settings() {
        let store = sandbox("remove");
        let mut settings = Settings::default();
        settings.scroll.enabled = true;
        settings.scroll.smooth = true;
        let mut availability = zeta_core::Availability::new();
        availability.install(Feature::SmoothScroll);
        settings.set_availability(&availability);
        store.save(&settings).unwrap();
        let state = Rc::new(RefCell::new(FakeState::default()));
        let mut runtime = start(store, &state);
        assert!(state.borrow().scroll_running);

        runtime.remove(Feature::SmoothScroll);
        assert_eq!(
            runtime.status(Feature::SmoothScroll),
            FeatureStatus::Removed
        );
        assert!(!state.borrow().scroll_running);
        assert!(runtime.settings().scroll.smooth);

        assert_eq!(
            runtime.install(Feature::SmoothScroll),
            FeatureStatus::Running
        );
    }

    #[test]
    fn corrupt_settings_keep_last_good() {
        let store = sandbox("corrupt");
        let mut settings = Settings::default();
        settings.window_layout.window_gap = 7.0;
        store.save(&settings).unwrap();
        let state = Rc::new(RefCell::new(FakeState::default()));
        let mut runtime = start(store.clone(), &state);
        std::fs::write(store.settings_path(), "{ not json").unwrap();

        let mut tray = Tray::window_only().unwrap();
        runtime.handle_tray(TrayEvent::Tick, &mut tray);
        assert_eq!(runtime.settings().window_layout.window_gap, 7.0);
        assert_eq!(*runtime.settings(), settings);
    }

    #[test]
    fn keep_awake_toggle_round_trip() {
        let store = sandbox("awake");
        let state = Rc::new(RefCell::new(FakeState::default()));
        let mut runtime = start(store.clone(), &state);
        assert_eq!(runtime.status(Feature::KeepAwake), FeatureStatus::Off);

        assert_eq!(
            runtime.set_enabled(Feature::KeepAwake, true),
            FeatureStatus::Running
        );
        assert!(state.borrow().awake);
        assert!(store.load().settings.is_enabled(Feature::KeepAwake));
    }

    #[test]
    fn remove_then_install_restores_status() {
        let store = sandbox("features-page");
        let mut settings = Settings::default();
        settings.scroll.enabled = true;
        settings.scroll.smooth = true;
        let mut availability = zeta_core::Availability::new();
        availability.install(Feature::SmoothScroll);
        availability.install(Feature::KeepAwake);
        settings.set_availability(&availability);
        store.save(&settings).unwrap();
        let state = Rc::new(RefCell::new(FakeState::default()));
        let mut runtime = start(store, &state);

        assert_eq!(
            runtime.set_feature_installed(Feature::SmoothScroll, false),
            FeatureStatus::Removed
        );
        assert!(runtime.settings_kept().contains(&Feature::SmoothScroll));
        assert!(!runtime.settings_kept().contains(&Feature::KeepAwake));

        assert_eq!(
            runtime.set_feature_installed(Feature::SmoothScroll, true),
            FeatureStatus::Running
        );
        assert!(!runtime.settings_kept().contains(&Feature::SmoothScroll));
    }

    #[test]
    fn keep_awake_turns_off_after_its_duration() {
        let state = Rc::new(RefCell::new(FakeState::default()));
        let mut runtime = start(sandbox("awake-duration"), &state);
        runtime.update(|settings| settings.keep_awake.duration_minutes = Some(30));
        runtime.set_enabled(Feature::KeepAwake, true);
        let started = Instant::now();

        runtime.check_keep_awake(started + Duration::from_secs(29 * 60));
        assert!(state.borrow().awake);
        runtime.check_keep_awake(started + Duration::from_secs(31 * 60));
        assert!(!state.borrow().awake);
        assert_eq!(runtime.status(Feature::KeepAwake), FeatureStatus::Off);
        assert!(!runtime.settings().is_enabled(Feature::KeepAwake));
    }

    #[test]
    fn keep_awake_stops_below_battery_floor() {
        let state = Rc::new(RefCell::new(FakeState::default()));
        let mut runtime = start(sandbox("awake-battery"), &state);
        runtime.update(|settings| settings.keep_awake.battery_floor = Some(20));
        runtime.set_enabled(Feature::KeepAwake, true);

        state.borrow_mut().battery = None; // plugged in
        runtime.check_keep_awake(Instant::now());
        assert!(state.borrow().awake);
        state.borrow_mut().battery = Some(25);
        runtime.check_keep_awake(Instant::now());
        assert!(state.borrow().awake);
        state.borrow_mut().battery = Some(15);
        runtime.check_keep_awake(Instant::now());
        assert!(!state.borrow().awake);
    }

    #[test]
    fn hotkeys_taken_by_other_apps_are_reported() {
        let state = Rc::new(RefCell::new(FakeState {
            hotkey_failures: vec![12],
            ..FakeState::default()
        }));
        let runtime = start(sandbox("hotkeys-taken"), &state);
        assert_eq!(runtime.unavailable_hotkeys(), [12]);
    }

    fn clipboard_runtime(name: &str) -> (Runtime<Fake>, Rc<RefCell<FakeState>>) {
        let state = Rc::new(RefCell::new(FakeState::default()));
        let mut runtime = start(sandbox(name), &state);
        runtime.set_feature_installed(Feature::ClipboardHistory, true);
        (runtime, state)
    }

    fn texts(runtime: &Runtime<Fake>) -> Vec<String> {
        let history = runtime.history().expect("clipboard history is installed");
        history.iter().map(|entry| entry.text.clone()).collect()
    }

    #[test]
    fn chosen_island_section_survives_restart() {
        let state = Rc::new(RefCell::new(FakeState::default()));
        let mut runtime = start(sandbox("island-section"), &state);
        assert_eq!(runtime.settings().island.last_section, "shelf");
        runtime.remember_section("system");
        let store = Store::at(runtime.data_root().to_path_buf());
        drop(runtime);
        let restarted = start(store, &state);
        assert_eq!(restarted.settings().island.last_section, "system");
    }

    #[test]
    fn shelf_changes_are_saved_and_removal_drops_it() {
        let state = Rc::new(RefCell::new(FakeState::default()));
        let mut runtime = start(sandbox("shelf"), &state);
        runtime.set_feature_installed(Feature::Shelf, true);
        let added =
            runtime.shelf_edit(|shelf| shelf.add_paths(&[PathBuf::from("shelf-a.png")], 5) > 0);
        assert!(added);
        assert_eq!(runtime.shelf().map(|s| s.items.len()), Some(1));
        let saved = zeta_shelf::Shelf::load(&runtime.data_root().join("shelf.json"));
        assert_eq!(saved.items.len(), 1);
        runtime.set_feature_installed(Feature::Shelf, false);
        assert!(runtime.shelf().is_none());
        assert_eq!(runtime.settings_kept(), [Feature::Shelf]);
    }

    #[test]
    fn a_running_timer_is_saved_and_removal_drops_it() {
        let state = Rc::new(RefCell::new(FakeState::default()));
        let mut runtime = start(sandbox("timer"), &state);
        runtime.set_feature_installed(Feature::NotchTimer, true);
        assert!(runtime.timer_edit(|timer| {
            timer.start(1_000);
            true
        }));
        let saved = zeta_timer::Timer::load(&runtime.data_root().join("timer.json"));
        assert!(saved.is_active());
        runtime.set_feature_installed(Feature::NotchTimer, false);
        assert!(runtime.timer().is_none());
        assert!(!runtime.timer_edit(|_| true));
        assert_eq!(runtime.settings_kept(), [Feature::NotchTimer]);
    }

    #[test]
    fn the_island_reads_off_when_switched_off() {
        let state = Rc::new(RefCell::new(FakeState::default()));
        let mut runtime = start(sandbox("island"), &state);
        runtime.set_feature_installed(Feature::Notch, true);
        assert_eq!(runtime.status(Feature::Notch), FeatureStatus::Running);
        runtime.update(|s| s.island.enabled = false);
        assert_eq!(runtime.status(Feature::Notch), FeatureStatus::Off);
    }

    #[test]
    fn pinned_survive_clear() {
        let (mut runtime, _state) = clipboard_runtime("clip-clear");
        let history = runtime.history_mut().unwrap();
        history.push("keep", 1);
        history.push("drop", 2);

        runtime.clipboard_action(ClipboardAction::Pin(1, 1, true));
        runtime.clipboard_action(ClipboardAction::ClearUnpinned);
        assert_eq!(texts(&runtime), ["keep"]);
        let saved = History::load(&runtime.history_path());
        assert_eq!(saved.len(), 1, "the clear was saved");
    }

    #[test]
    fn stale_click_finds_the_entry_by_time() {
        let (mut runtime, _state) = clipboard_runtime("clip-stale");
        let history = runtime.history_mut().unwrap();
        history.push("a", 1);
        history.push("b", 2);
        // The page showed [b, a]; "c" arrives before the click on "a" (index 1).
        runtime.history_mut().unwrap().push("c", 3);
        runtime.clipboard_action(ClipboardAction::Delete(1, 1));
        assert_eq!(texts(&runtime), ["c", "b"]);
    }

    #[test]
    fn url_rule_edits_are_saved() {
        let state = Rc::new(RefCell::new(FakeState::default()));
        let mut runtime = start(sandbox("url-rules"), &state);
        assert!(runtime.edit_url_rules(|rules| rules.add("example.com", "ref")));
        assert!(
            runtime
                .settings()
                .url_cleaner
                .site_params
                .contains("example.com|ref")
        );
        assert!(!runtime.edit_url_rules(|rules| rules.add("example.com", "ref")));
    }
}
