// SPDX-License-Identifier: GPL-3.0-or-later
//! Owns the settings window inside the tray process: created on first use,
//! hidden (not destroyed) on close, Mica re-applied when the theme changes.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use zeta_core::{Feature, IMPLEMENTED};
use zeta_settings::Appearance;
use zeta_ui::flyout::{self, FlyoutUi, Rect};
use zeta_ui::home::{FeatureStatus, StatusSource, home_cards};
use zeta_ui::island::system;
use zeta_ui::nav::{Page, PageId};
use zeta_ui::pages::clean_url::{
    CleanUrlChange, CleanUrlView, link_picker, rule_groups, strip_chosen,
};
use zeta_ui::pages::clipboard::{ClipboardAction, Thumbnail, dib_thumbnail};
use zeta_ui::pages::island::{IslandChange, IslandView};
use zeta_ui::pages::keep_awake::{KeepAwakeChange, KeepAwakeView, remaining_text};
use zeta_ui::pages::monitor::MonitorView;
use zeta_ui::pages::ports::PortInput;
use zeta_ui::pages::processes::ProcInput;
use zeta_ui::pages::scrolling::{
    ScrollChange, ScrollView, add_excluded, join_excluded, master_state, parse_excluded,
    scroll_sections,
};
use zeta_ui::pages::window_layout::{WindowLayoutChange, WindowLayoutView, shortcut_rows};
use zeta_ui::slint;
use zeta_ui::slint::winit_030::WinitWindowAccessor;
use zeta_ui::window::{
    AppsAction, CleanerAction, FeedRow, PortsAction, ProcsAction, ScratchpadChange, SettingsUi,
    WorkspaceSwitch, WorkspaceView,
};

/// Calendar feeds cycle through this many event colours.
const CALENDAR_COLORS: u8 = 6;
use zeta_win::fluent::{self, Backdrop, Material};
use zeta_win::{Tray, TrayEvent};

use crate::runtime::Runtime;
use crate::url_rules;

/// What the backdrop was last applied for; a change means re-apply.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Look {
    backdrop: Backdrop,
    dark: bool,
}

pub struct UiHost {
    runtime: Rc<RefCell<Runtime>>,
    tray: Rc<RefCell<Tray>>,
    ui: Option<Rc<SettingsUi>>,
    look: Rc<RefCell<Option<Look>>>,
    flyout: Option<Rc<FlyoutUi>>,
    /// When the flyout last closed by losing focus: a click on the tray icon
    /// closes it that way first, and must not reopen it.
    flyout_closed: Rc<Cell<Option<Instant>>>,
    /// Focus loss closes the flyout only once it has been brought forward;
    /// a blur while it is still being shown is not the user clicking away.
    flyout_armed: Rc<Cell<bool>>,
    /// `--ui-smoke`: show off-screen and never take focus.
    quiet: bool,
    preview: Rc<PreviewState>,
}

/// The Island page's picture of the island: the island that draws it, made
/// the first time the page shows, and what it last drew.
#[derive(Default)]
struct PreviewState {
    island: RefCell<Option<crate::island_host::Preview>>,
    drawn: RefCell<Option<crate::island_host::PreviewAsk>>,
}

/// Is the feature behind one of the island's sections installed?
fn section_installed(runtime: &Runtime, key: &str) -> bool {
    let settings = runtime.settings();
    match key {
        "workspace" => settings.is_installed(Feature::Scratchpad),
        "timer" => settings.is_installed(Feature::NotchTimer),
        "mixer" => settings.is_installed(Feature::Mixer),
        "system" => runtime.measures().iter().any(|on| *on),
        "downloads" => settings.is_installed(Feature::NotchDownloads),
        "agents" => settings.is_installed(Feature::NotchAgents),
        "screentime" => settings.is_installed(Feature::ScreenTime),
        _ => true,
    }
}

/// What each of the nine places around the island holds: left, right, below.
fn quick_slots(island: &zeta_settings::IslandSettings) -> [usize; 9] {
    let mut slots = [0; 9];
    for (side, keys) in [
        &island.quick_left,
        &island.quick_right,
        &island.quick_bottom,
    ]
    .into_iter()
    .enumerate()
    {
        slots[side * 3..side * 3 + 3].copy_from_slice(&zeta_ui::pages::island::quick_slots(keys));
    }
    slots
}

/// Change the buttons around the island: left, right and below.
fn quick_edit(
    island: &mut zeta_settings::IslandSettings,
    edit: impl FnOnce(&mut [Vec<String>; 3]),
) {
    use std::mem::take;
    let mut sides = [
        take(&mut island.quick_left),
        take(&mut island.quick_right),
        take(&mut island.quick_bottom),
    ];
    edit(&mut sides);
    let [left, right, bottom] = sides;
    (island.quick_left, island.quick_right, island.quick_bottom) = (left, right, bottom);
}

/// Redraw the Island page's picture when what it shows has changed.
fn sync_preview(ui: &Rc<SettingsUi>, runtime: &Runtime, state: &PreviewState) {
    use zeta_ui::island::{music::Tab, quick};
    let settings = runtime.settings();
    if !ui.showing(PageId::Island) || !settings.is_installed(Feature::Notch) {
        return;
    }
    let order = quick::ordered(&settings.island.sections);
    let Some(key) = order.get(ui.island_section()) else {
        return;
    };
    let ask = crate::island_host::PreviewAsk {
        island: settings.island.clone(),
        tab: quick::action(key).map_or(Tab::Shelf, |a| Tab::from_index(a.3)),
        on: [
            "timer",
            "mixer",
            "system",
            "downloads",
            "workspace",
            "agents",
            "screentime",
        ]
        .map(|key| section_installed(runtime, key)),
        room: ui.island_preview_room(),
        shelf: runtime
            .shelf()
            .map(|shelf| shelf.items.clone())
            .unwrap_or_default(),
    };
    if state.drawn.borrow().as_ref() == Some(&ask) {
        return;
    }
    let mut island = state.island.borrow_mut();
    if island.is_none() {
        *island = crate::island_host::Preview::new();
    }
    let Some(preview) = island.as_ref() else {
        return;
    };
    let weak = Rc::downgrade(ui);
    preview.draw(&ask, move |image| {
        if let Some(ui) = weak.upgrade() {
            ui.set_island_preview(image);
        }
    });
    *state.drawn.borrow_mut() = Some(ask);
}

impl UiHost {
    pub fn new(runtime: Rc<RefCell<Runtime>>, tray: Rc<RefCell<Tray>>) -> Self {
        Self {
            runtime,
            tray,
            ui: None,
            look: Rc::default(),
            flyout: None,
            flyout_closed: Rc::default(),
            flyout_armed: Rc::default(),
            quiet: false,
            preview: Rc::default(),
        }
    }

    /// Show (or bring forward) the window, on `page` when it names one.
    pub fn show(&mut self, page: Option<&str>) {
        let ui = match &self.ui {
            Some(ui) => ui.clone(),
            None => match self.create() {
                Some(ui) => ui,
                None => return,
            },
        };
        refresh(&ui, &self.runtime.borrow());
        ui.set_animations(!self.quiet && fluent::animations_enabled());
        let page = page.and_then(Page::from_key).unwrap_or(Page::Home);
        if self.quiet {
            ui.window()
                .set_position(slint::PhysicalPosition::new(-4000, -4000));
        }
        // The scheme must be right before the first frame: pages built under
        // the wrong one keep some of its colours.
        ui.set_dark(is_dark(self.runtime.borrow().settings().appearance));
        ui.show(page);
        sync_preview(&ui, &self.runtime.borrow(), &self.preview);
        if !self.quiet {
            ui.window().with_winit_window(|window| {
                window.set_minimized(false);
                window.focus_window();
            });
        }

        // The native window exists only once the event loop has run it.
        let (weak, look, runtime) = (Rc::downgrade(&ui), self.look.clone(), self.runtime.clone());
        slint::Timer::single_shot(Duration::ZERO, move || {
            if let Some(ui) = weak.upgrade() {
                let appearance = runtime.borrow().settings().appearance;
                apply_look(&ui, &look, appearance, true);
            }
        });
    }

    /// For `--ui-smoke`: show `page` off-screen without taking focus.
    pub fn show_quietly(&mut self, page: &str) {
        self.quiet = true;
        self.show(Some(page));
    }

    /// The Workspace page's Calendars alone, with sample feeds.
    pub fn smoke_processes(&self) {
        if let Some(ui) = &self.ui {
            ui.smoke_processes();
        }
    }

    /// A sample day for the screenshot run; nothing is tracked then.
    pub fn smoke_screen_time(&self) {
        let Some(ui) = &self.ui else { return };
        let today = 20_781;
        let log = crate::island_host::smoke_usage(today);
        ui.set_screen_time(&log, today);
        ui.set_screen_time_reminders(&log, today, &Default::default(), &[], true);
        ui.set_screen_time_options(3, true, &["Steam".into()]);
    }

    /// Sample screens for the screenshot run; no monitor is asked.
    pub fn smoke_displays(&self) {
        use zeta_ui::window::{DisplayView, ListView};
        let Some(ui) = &self.ui else { return };
        let list = |labels: &[&str], now: usize| ListView {
            labels: labels.iter().map(|s| s.to_string()).collect(),
            values: (0..labels.len() as u32).collect(),
            now: Some(now),
        };
        ui.smoke_displays(vec![
            DisplayView {
                name: "Built-in display".into(),
                built_in: true,
                brightness: Some((60, 100)),
                ..DisplayView::default()
            },
            DisplayView {
                name: "SA272U P1".into(),
                built_in: false,
                brightness: Some((80, 100)),
                contrast: Some((50, 100)),
                volume: Some((70, 100)),
                muted: Some(false),
                mode: list(&["Standard", "Mode 1", "Mode 2", "Mode 3"], 0),
                color: list(&["6500 K (normal)", "7500 K", "9300 K (cool)", "User"], 0),
                input: list(&["DisplayPort", "HDMI"], 1),
            },
        ]);
    }

    /// Sample updates for the screenshot run; winget is not asked.
    pub fn smoke_updates(&self) {
        let Some(ui) = &self.ui else { return };
        let row = |name: &str, id: &str, from: &str, to: &str| zeta_ui::updates::Upgrade {
            name: name.into(),
            id: id.into(),
            version: from.into(),
            available: to.into(),
            source: "winget".into(),
        };
        ui.smoke_updates(vec![
            row("Git", "Git.Git", "2.55.0.3", "2.56.0.4"),
            row(
                "Windows Terminal",
                "Microsoft.WindowsTerminal",
                "1.24.12741.0",
                "1.25.3131.0",
            ),
            row("VLC media player", "VideoLAN.VLC", "3.0.23", "3.0.24"),
        ]);
    }

    pub fn smoke_apps(&self) {
        let Some(ui) = &self.ui else { return };
        let now = std::time::SystemTime::now();
        let day = std::time::Duration::from_secs(86_400);
        use zeta_cleaner::{Installed, Remove, Source};
        let app = |source,
                   name: &str,
                   version: &str,
                   publisher: &str,
                   mb: Option<u64>,
                   days: u32,
                   remove| Installed {
            source,
            id: name.to_lowercase(),
            name: name.into(),
            version: version.into(),
            publisher: publisher.into(),
            bytes: mb.map(|m| m << 20),
            installed: Some(now - day * days),
            location: Some(std::env::temp_dir()),
            remove,
        };
        let own = || Remove::Uninstaller {
            program: "uninstall.exe".into(),
            args: String::new(),
        };
        ui.smoke_apps(vec![
            app(
                Source::Windows,
                "Blender",
                "4.2",
                "Blender Foundation",
                Some(1200),
                300,
                own(),
            ),
            app(
                Source::Windows,
                "Zoom Workplace",
                "6.2",
                "Zoom",
                Some(420),
                520,
                own(),
            ),
            app(
                Source::Chocolatey,
                "Git",
                "2.47.0",
                "",
                Some(310),
                400,
                Remove::Admin("choco uninstall git -y".into()),
            ),
            app(
                Source::Scoop,
                "ripgrep",
                "14.1.0",
                "",
                Some(6),
                90,
                Remove::Command {
                    program: "cmd".into(),
                    args: ["/C", "scoop", "uninstall", "ripgrep"]
                        .map(String::from)
                        .to_vec(),
                },
            ),
            app(
                Source::Npm,
                "typescript",
                "5.6.2",
                "",
                None,
                30,
                Remove::Command {
                    program: "cmd".into(),
                    args: ["/C", "npm", "uninstall", "-g", "typescript"]
                        .map(String::from)
                        .to_vec(),
                },
            ),
        ]);
    }

    pub fn smoke_cleaner(&self) {
        let Some(ui) = &self.ui else { return };
        let now = std::time::SystemTime::now();
        let day = std::time::Duration::from_secs(86_400);
        let found =
            |group, label: &str, owner: &str, path: &str, mb: u64, days: u32| zeta_cleaner::Found {
                group,
                label: label.into(),
                owner: owner.into(),
                path: path.into(),
                bytes: mb << 20,
                files: 100,
                changed: Some(now - day * days),
                shared: false,
            };
        use zeta_cleaner::Group::{Cache, Installer, Project};
        ui.set_cleaner_roots(&[r"C:\Users\me".into(), r"E:\".into()], true);
        ui.smoke_cleaner(vec![
            found(
                Project,
                "node_modules",
                "dmap",
                "E:\\Projects\\dmap\\node_modules",
                566,
                70,
            ),
            found(
                Project,
                "Next.js build",
                "json-graph",
                "E:\\Projects\\json-graph\\.next",
                465,
                120,
            ),
            found(
                Project,
                "node_modules",
                "zeta-web",
                "E:\\Projects\\zeta-web\\node_modules",
                300,
                3,
            ),
            found(
                Cache,
                "npm cache",
                "",
                "C:\\Users\\me\\AppData\\Local\\npm-cache",
                1500,
                1,
            ),
            found(
                Installer,
                "winget downloads",
                "",
                "C:\\Users\\me\\AppData\\Local\\Temp\\WinGet",
                320,
                40,
            ),
        ]);
    }

    pub fn smoke_calendars(&self) {
        if let Some(ui) = &self.ui {
            ui.smoke_calendars();
        }
    }

    /// The Island page's sections alone, with `row` chosen.
    pub fn smoke_island_sections(&self, row: usize) {
        if let Some(ui) = &self.ui {
            ui.smoke_island_sections(row);
            sync_preview(ui, &self.runtime.borrow(), &self.preview);
        }
    }

    /// What the settings window shows right now.
    pub fn snapshot(&self) -> Result<slint::SharedPixelBuffer<slint::Rgba8Pixel>, String> {
        let ui = self.ui.as_ref().ok_or("the settings window is not open")?;
        ui.window().take_snapshot().map_err(|err| err.to_string())
    }

    /// The flyout off-screen with a sample screen, for the screenshot run.
    pub fn smoke_flyout(&mut self) -> Option<Rc<FlyoutUi>> {
        let flyout = self.create_flyout()?;
        fill_flyout(&flyout, &self.runtime.borrow());
        flyout.set_screens(vec![flyout::Screen {
            index: 0,
            name: "Built-in display".into(),
            now: 60,
            max: 100,
        }]);
        flyout.set_volume(Some((0.62, false)));
        flyout.set_usage(Some(flyout::usage_line(
            11_520,
            &[
                ("Visual Studio Code".into(), 6_300),
                ("Chrome".into(), 3_120),
            ],
        )));
        flyout.set_look(false, is_dark(self.runtime.borrow().settings().appearance));
        flyout
            .window()
            .set_position(slint::PhysicalPosition::new(-4000, -4000));
        flyout.window().show().ok()?;
        Some(flyout)
    }

    /// Tray left click: open the flyout above the icon, or close it.
    pub fn toggle_flyout(&mut self) {
        if let Some(open) = &self.flyout {
            if open.window().is_visible() {
                let _ = open.window().hide();
                return;
            }
            let just_closed = self.flyout_closed.get();
            if just_closed.is_some_and(|at| at.elapsed() < Duration::from_millis(400)) {
                return;
            }
        }
        let flyout = match &self.flyout {
            Some(flyout) => flyout.clone(),
            None => match self.create_flyout() {
                Some(flyout) => flyout,
                None => return,
            },
        };
        fill_flyout(&flyout, &self.runtime.borrow());
        let brightness = {
            let runtime = self.runtime.borrow();
            flyout::shows(
                "brightness",
                &StatusSource::installed(&*runtime),
                &runtime.settings().tray_panel.hidden,
            )
        };
        if brightness {
            // What was last seen at once, then what the screens say now.
            flyout.set_screens(crate::displays::dimmable(&crate::displays::last()));
            let sink = flyout.screens_sink();
            crate::displays::submit(zeta_ui::window::DisplaysAction::Read, move |news| {
                if let zeta_ui::window::DisplaysNews::Listed(views) = news {
                    sink(crate::displays::dimmable(&views));
                }
            });
        } else {
            flyout.set_screens(Vec::new());
        }
        let dark = is_dark(self.runtime.borrow().settings().appearance);
        flyout.set_look(true, dark);
        self.flyout_armed.set(false);
        if let Err(err) = flyout.window().show() {
            elog!("flyout failed: {err}");
            return;
        }
        // Styles, backdrop and position need the native window, which exists
        // once the event loop has run the show.
        let (weak, runtime, tray, armed) = (
            Rc::downgrade(&flyout),
            self.runtime.clone(),
            self.tray.clone(),
            self.flyout_armed.clone(),
        );
        slint::Timer::single_shot(Duration::ZERO, move || {
            let Some(flyout) = weak.upgrade() else { return };
            let Some(hwnd) = hwnd_of(flyout.window()) else {
                return;
            };
            fluent::make_popup(hwnd);
            let dark = is_dark(runtime.borrow().settings().appearance);
            let backdrop = fluent::backdrop_for(
                Material::Flyout,
                zeta_win::windows_build_number(),
                fluent::transparency_enabled(),
                fluent::high_contrast(),
            );
            let applied = fluent::apply_backdrop(hwnd, backdrop, dark);
            if let Err(err) = &applied {
                elog!("flyout backdrop failed: {err}");
            }
            flyout.set_look(applied.is_ok() && backdrop != Backdrop::Opaque, dark);
            place_flyout(&flyout, &tray.borrow());
            fluent::bring_forward(hwnd);
            armed.set(true);
            // A style change shows nothing until the next frame is asked for,
            // and winit may rewrite the styles once it has drawn.
            flyout.window().request_redraw();
            slint::Timer::single_shot(Duration::from_millis(50), move || {
                fluent::make_popup(hwnd);
            });
        });
    }

    fn create_flyout(&mut self) -> Option<Rc<FlyoutUi>> {
        let flyout = match FlyoutUi::new() {
            Ok(flyout) => Rc::new(flyout),
            Err(err) => {
                elog!("flyout failed: {err}");
                return None;
            }
        };
        let (closed, armed) = (self.flyout_closed.clone(), self.flyout_armed.clone());
        flyout.window().on_winit_window_event(move |window, event| {
            use zeta_ui::slint::winit_030::{EventResult, winit::event::WindowEvent};
            if matches!(event, WindowEvent::Focused(false)) && armed.get() && window.is_visible() {
                closed.set(Some(Instant::now()));
                let _ = window.hide();
            }
            EventResult::Propagate
        });

        let (weak, runtime, tray) = (
            Rc::downgrade(&flyout),
            self.runtime.clone(),
            self.tray.clone(),
        );
        flyout.on_press(move |key, on| {
            if matches!(key, "screenshot" | "record") {
                // The panel gets out of the picture before the screen is
                // shown for choosing what to capture.
                if let Some(flyout) = weak.upgrade() {
                    let _ = flyout.window().hide();
                }
                let settings = runtime.borrow().settings().clone();
                let dark = is_dark(settings.appearance);
                if key == "record" && crate::recorder::active() {
                    crate::recorder::toggle(&settings, dark);
                    return;
                }
                slint::Timer::single_shot(Duration::from_millis(300), move || {
                    if key == "record" {
                        crate::recorder::toggle(&settings, dark);
                    } else {
                        crate::snap::start(&settings, dark, false);
                    }
                });
                return;
            }
            {
                let mut runtime = runtime.borrow_mut();
                match key {
                    "island" => runtime.update(|s| s.island.enabled = on),
                    "awake" => {
                        runtime.set_enabled(Feature::KeepAwake, on);
                    }
                    "mic" => {
                        runtime.set_mic_muting(on);
                    }
                    "links" => runtime.update(|s| s.url_cleaner.auto_clean = on),
                    "scroll" => runtime.update(|s| s.scroll.enabled = on),
                    _ => {}
                }
                runtime.sync_tray(&mut tray.borrow_mut());
            }
            if let Some(flyout) = weak.upgrade() {
                fill_flyout(&flyout, &runtime.borrow());
            }
        });

        flyout.on_volume(|level| {
            if let Ok(output) = zeta_win::volume::Output::open()
                && output.set_volume(level).is_ok()
            {
                crate::activity::level("\u{E767}", level);
            }
        });
        flyout.on_mute(|muted| {
            if let Ok(output) = zeta_win::volume::Output::open() {
                let _ = output.set_muted(muted);
            }
        });
        let (weak, tray) = (Rc::downgrade(&flyout), self.tray.clone());
        flyout.on_usage(move || {
            if let Some(flyout) = weak.upgrade() {
                let _ = flyout.window().hide();
            }
            tray.borrow_mut()
                .queue(TrayEvent::ShowSettings(Some("screen-time".into())));
        });

        let (weak, runtime) = (Rc::downgrade(&flyout), self.runtime.clone());
        flyout.on_copy(move |index, at| {
            copy_entry(&runtime.borrow(), index, at);
            if let Some(flyout) = weak.upgrade() {
                let _ = flyout.window().hide();
            }
        });

        let (weak, tray) = (Rc::downgrade(&flyout), self.tray.clone());
        flyout.on_settings(move || {
            if let Some(flyout) = weak.upgrade() {
                let _ = flyout.window().hide();
            }
            tray.borrow_mut()
                .queue(TrayEvent::ShowSettings(Some(Page::Home.key())));
        });

        flyout.on_brightness(|index, value| {
            crate::displays::submit(
                zeta_ui::window::DisplaysAction::Set {
                    index,
                    control: zeta_ui::window::DisplayControl::Brightness,
                    value,
                },
                |_| {},
            );
        });

        let (weak, tray) = (Rc::downgrade(&flyout), self.tray.clone());
        flyout.on_resized(move || {
            if let Some(flyout) = weak.upgrade()
                && flyout.window().is_visible()
            {
                place_flyout(&flyout, &tray.borrow());
            }
        });

        let weak = Rc::downgrade(&flyout);
        flyout.on_dismiss(move || {
            if let Some(flyout) = weak.upgrade() {
                let _ = flyout.window().hide();
            }
        });

        self.flyout = Some(flyout.clone());
        Some(flyout)
    }

    /// Called on the 2 s tray tick: follow theme and feature changes.
    pub fn tick(&mut self) {
        if let Some(flyout) = &self.flyout
            && flyout.window().is_visible()
        {
            fill_flyout(flyout, &self.runtime.borrow());
        }
        let Some(ui) = &self.ui else { return };
        if !ui.window().is_visible() {
            return;
        }
        ui.refresh_unchanged(|| refresh(ui, &self.runtime.borrow()));
        sync_preview(ui, &self.runtime.borrow(), &self.preview);
        let appearance = self.runtime.borrow().settings().appearance;
        apply_look(ui, &self.look, appearance, false);
    }

    fn create(&mut self) -> Option<Rc<SettingsUi>> {
        let ui = match SettingsUi::new() {
            Ok(ui) => Rc::new(ui),
            Err(err) => {
                elog!("settings window failed: {err}");
                return None;
            }
        };
        ui.set_preview(zeta_settings::Store::is_preview());
        restore_placement(&ui, &self.runtime.borrow());

        let (weak, runtime) = (Rc::downgrade(&ui), self.runtime.clone());
        ui.window().on_close_requested(move || {
            if let Some(ui) = weak.upgrade() {
                save_placement(&ui, &runtime);
            }
            slint::CloseRequestResponse::HideWindow
        });
        let (weak, runtime, tray) = (Rc::downgrade(&ui), self.runtime.clone(), self.tray.clone());
        ui.on_toggle(move |page, on| {
            if page == PageId::KeepAwake {
                let mut runtime = runtime.borrow_mut();
                runtime.set_enabled(Feature::KeepAwake, on);
                runtime.sync_tray(&mut tray.borrow_mut());
            }
            if let Some(ui) = weak.upgrade() {
                refresh(&ui, &runtime.borrow());
            }
        });

        let (weak, runtime, tray) = (Rc::downgrade(&ui), self.runtime.clone(), self.tray.clone());
        ui.on_set_installed(move |feature, install| {
            if feature == Feature::ScreenRecorder && !install {
                crate::recorder::stop();
            }
            let status = {
                let mut runtime = runtime.borrow_mut();
                let status = runtime.set_feature_installed(feature, install);
                runtime.sync_tray(&mut tray.borrow_mut());
                status
            };
            if let FeatureStatus::Failed(reason) = &status {
                elog!("{} failed to start: {reason}", feature.id());
            }
            if let Some(ui) = weak.upgrade() {
                refresh(&ui, &runtime.borrow());
            }
        });

        ui.set_data_folder(&self.runtime.borrow().data_root().display().to_string());
        let (weak, runtime, look) = (Rc::downgrade(&ui), self.runtime.clone(), self.look.clone());
        ui.on_appearance(move |choice| {
            let appearance = match choice {
                1 => Appearance::Light,
                2 => Appearance::Dark,
                _ => Appearance::System,
            };
            runtime
                .borrow_mut()
                .update(|settings| settings.appearance = appearance);
            if let Some(ui) = weak.upgrade() {
                apply_look(&ui, &look, appearance, false);
            }
        });
        let runtime = self.runtime.clone();
        ui.on_start_at_login(move |on| {
            runtime
                .borrow_mut()
                .update(|settings| settings.start_at_login = on);
            crate::setup::sync_login(on);
        });
        let (weak, runtime) = (Rc::downgrade(&ui), self.runtime.clone());
        ui.on_panel_toggled(move |key, show| {
            runtime
                .borrow_mut()
                .update(|settings| flyout::set_hidden(&mut settings.tray_panel.hidden, key, !show));
            if let Some(ui) = weak.upgrade() {
                show_panel_choices(&ui, &runtime.borrow());
            }
        });
        let runtime = self.runtime.clone();
        ui.on_check_updates(move |on| {
            runtime
                .borrow_mut()
                .update(|settings| settings.check_for_updates = on);
        });
        let (weak, runtime) = (Rc::downgrade(&ui), self.runtime.clone());
        ui.on_check_now(move || {
            let runtime = runtime.borrow();
            crate::self_update::check_now(runtime.data_root());
            if let Some(ui) = weak.upgrade() {
                show_update(&ui, &runtime);
            }
        });
        let runtime = self.runtime.clone();
        ui.on_get_update(move || {
            if let Some(link) = crate::self_update::link(runtime.borrow().data_root())
                && let Err(err) = fluent::open_link(&link)
            {
                elog!("cannot open {link}: {err}");
            }
        });
        let runtime = self.runtime.clone();
        ui.on_open_folder(move || {
            let root = runtime.borrow().data_root().to_path_buf();
            if let Err(err) = fluent::open_folder(&root) {
                elog!("cannot open {}: {err}", root.display());
            }
        });

        let (weak, runtime) = (Rc::downgrade(&ui), self.runtime.clone());
        ui.on_side_buttons(move |change| {
            use zeta_ui::window::SideChange;
            let ui = weak.upgrade()?;
            let mut list = parse_excluded(&runtime.borrow().settings().mouse.back_forward_apps);
            let refused = match change {
                SideChange::Browse => {
                    let owner = hwnd_of(ui.window()).map_or(0, |hwnd| hwnd.0 as isize);
                    let send = ui.side_sender();
                    std::thread::spawn(move || {
                        if let Some(path) =
                            fluent::pick_program(owner, "Choose an app for the side buttons")
                        {
                            send(path.display().to_string());
                        }
                    });
                    None
                }
                SideChange::Remove(app) => {
                    list.retain(|seen| !seen.eq_ignore_ascii_case(&app));
                    runtime
                        .borrow_mut()
                        .update(|s| s.mouse.back_forward_apps = join_excluded(&list));
                    None
                }
                SideChange::Add(entry) => {
                    if add_excluded(&mut list, &entry) {
                        runtime
                            .borrow_mut()
                            .update(|s| s.mouse.back_forward_apps = join_excluded(&list));
                        None
                    } else if add_excluded(&mut Vec::new(), &entry) {
                        Some("That app is already in the list".to_string())
                    } else {
                        Some("Type a program name ending in .exe, like discord.exe".to_string())
                    }
                }
            };
            refresh(&ui, &runtime.borrow());
            refused
        });
        let (weak, runtime) = (Rc::downgrade(&ui), self.runtime.clone());
        ui.on_pins(move |change| {
            use zeta_ui::window::PinChange;
            let ui = weak.upgrade()?;
            let refused = match change {
                PinChange::Browse => {
                    let owner = hwnd_of(ui.window()).map_or(0, |hwnd| hwnd.0 as isize);
                    let send = ui.pin_sender();
                    let filter = "Apps and files\0*.*\0\0";
                    // The dialog runs its own modal loop; keep it off the UI thread.
                    std::thread::spawn(move || {
                        if let Some(path) =
                            fluent::pick_file(owner, "Choose an app or file to pin", filter)
                        {
                            send(path.display().to_string());
                        }
                    });
                    None
                }
                PinChange::BrowseFolder => {
                    let owner = hwnd_of(ui.window()).map_or(0, |hwnd| hwnd.0 as isize);
                    let send = ui.pin_sender();
                    std::thread::spawn(move || {
                        if let Some(path) =
                            zeta_win::folders::pick_folder(owner, "Choose a folder to pin")
                        {
                            send(path.display().to_string());
                        }
                    });
                    None
                }
                PinChange::Add { name, address } => {
                    match zeta_ui::launcher::parse_entry(&address) {
                        Err(problem) => Some(problem.to_string()),
                        Ok(target) => {
                            let local = !zeta_ui::launcher::is_link(&target);
                            let pins = runtime.borrow().settings().launcher.pins.clone();
                            if local && !std::path::Path::new(&target).exists() {
                                Some("Nothing is at that path".to_string())
                            } else if pins.iter().any(|p| p.target.eq_ignore_ascii_case(&target)) {
                                Some("That is pinned already".to_string())
                            } else if pins.len() >= 60 {
                                Some("Up to 60 pins; remove one first".to_string())
                            } else {
                                let name = if name.is_empty() {
                                    zeta_ui::launcher::name_for(&target)
                                } else {
                                    name
                                };
                                runtime.borrow_mut().update(|s| {
                                    s.launcher.pins.push(zeta_settings::Pin { name, target })
                                });
                                None
                            }
                        }
                    }
                }
                PinChange::Remove(i) => {
                    runtime.borrow_mut().update(|s| {
                        if i < s.launcher.pins.len() {
                            s.launcher.pins.remove(i);
                        }
                    });
                    None
                }
                PinChange::Up(i) => {
                    runtime.borrow_mut().update(|s| {
                        if i > 0 && i < s.launcher.pins.len() {
                            s.launcher.pins.swap(i - 1, i);
                        }
                    });
                    None
                }
            };
            refresh(&ui, &runtime.borrow());
            refused
        });
        let (weak, runtime) = (Rc::downgrade(&ui), self.runtime.clone());
        ui.on_snippets(move |change| {
            use zeta_ui::window::SnippetChange;
            let refused = {
                let mut runtime = runtime.borrow_mut();
                let items = runtime.settings().snippets.items.clone();
                match change {
                    SnippetChange::Remove(index) => {
                        if index < items.len() {
                            runtime.update(|s| {
                                s.snippets.items.remove(index);
                            });
                        }
                        None
                    }
                    SnippetChange::Save {
                        index,
                        trigger,
                        text,
                    } => {
                        let others: Vec<&str> = items
                            .iter()
                            .enumerate()
                            .filter(|(i, _)| Some(*i) != index)
                            .map(|(_, s)| s.trigger.as_str())
                            .collect();
                        match zeta_snippets::trigger_problem(&trigger, &others) {
                            Some(problem) => Some(problem.to_string()),
                            None if text.chars().count() > 10_000 => {
                                Some("Keep the text under 10,000 characters".to_string())
                            }
                            None => {
                                let snippet = zeta_settings::Snippet { trigger, text };
                                runtime.update(|s| match index {
                                    Some(i) if i < s.snippets.items.len() => {
                                        s.snippets.items[i] = snippet
                                    }
                                    _ => s.snippets.items.push(snippet),
                                });
                                None
                            }
                        }
                    }
                }
            };
            if let Some(ui) = weak.upgrade() {
                refresh(&ui, &runtime.borrow());
            }
            refused
        });
        let (weak, runtime) = (Rc::downgrade(&ui), self.runtime.clone());
        ui.on_color_picker(move |change| {
            use zeta_ui::color::{Format, Rgb};
            use zeta_ui::window::ColorPickerChange;
            {
                let mut runtime = runtime.borrow_mut();
                match change {
                    ColorPickerChange::Format(format) => {
                        runtime.update(|s| s.color_picker.format = format)
                    }
                    ColorPickerChange::Clear => runtime.update(|s| s.color_picker.history.clear()),
                    ColorPickerChange::Copy(hex) => {
                        let format = Format::from_index(runtime.settings().color_picker.format);
                        if let Some(color) = Rgb::parse_hex(&hex) {
                            let text = color.text(format);
                            match zeta_win::clipboard::write_text(&text) {
                                Ok(()) => out!("color picker: copied {text}"),
                                Err(err) => elog!("color picker: cannot copy: {err}"),
                            }
                        }
                    }
                }
            }
            if let Some(ui) = weak.upgrade() {
                refresh(&ui, &runtime.borrow());
            }
        });
        let (weak, runtime, tray) = (Rc::downgrade(&ui), self.runtime.clone(), self.tray.clone());
        ui.on_keep_awake(move |change| {
            {
                let mut runtime = runtime.borrow_mut();
                match change {
                    KeepAwakeChange::On(on) => {
                        runtime.set_enabled(Feature::KeepAwake, on);
                    }
                    KeepAwakeChange::IncludeDisplay(on) => {
                        runtime.update(|s| s.keep_awake.include_display = on)
                    }
                    KeepAwakeChange::Duration(minutes) => {
                        runtime.update(|s| s.keep_awake.duration_minutes = minutes)
                    }
                    KeepAwakeChange::BatteryFloor(floor) => {
                        runtime.update(|s| s.keep_awake.battery_floor = floor)
                    }
                }
                runtime.sync_tray(&mut tray.borrow_mut());
            }
            if let Some(ui) = weak.upgrade() {
                refresh(&ui, &runtime.borrow());
            }
        });

        let (weak, runtime) = (Rc::downgrade(&ui), self.runtime.clone());
        ui.on_batteries(move |change| {
            runtime
                .borrow_mut()
                .update(|s| crate::batteries::update(&mut s.batteries, change));
            if let Some(ui) = weak.upgrade() {
                refresh(&ui, &runtime.borrow());
            }
        });
        let (weak, runtime) = (Rc::downgrade(&ui), self.runtime.clone());
        ui.on_monitor_focus(move |change| {
            runtime.borrow_mut().update(|settings| {
                crate::monitor_focus::update(&mut settings.window_layout.focus, change)
            });
            if let Some(ui) = weak.upgrade() {
                refresh(&ui, &runtime.borrow());
            }
        });

        let (weak, runtime) = (Rc::downgrade(&ui), self.runtime.clone());
        ui.on_window_layout(move |change| {
            runtime.borrow_mut().update(|s| {
                let layout = &mut s.window_layout;
                match change {
                    WindowLayoutChange::WindowGap(gap) => layout.window_gap = gap,
                    WindowLayoutChange::ScreenGap(gap) => layout.screen_gap = gap,
                    WindowLayoutChange::MarginPercent(margin) => layout.margin_percent = margin,
                    WindowLayoutChange::CyclesThirds(on) => layout.side_repeat_cycles_thirds = on,
                }
            });
            if let Some(ui) = weak.upgrade() {
                refresh(&ui, &runtime.borrow());
            }
        });

        let (weak, runtime) = (Rc::downgrade(&ui), self.runtime.clone());
        ui.on_clipboard(move |action| {
            match action {
                // The listener records the copy, which refreshes the page.
                ClipboardAction::Copy(index, at) => copy_entry(&runtime.borrow(), index, at),
                action => runtime.borrow_mut().clipboard_action(action),
            }
            if let Some(ui) = weak.upgrade() {
                refresh(&ui, &runtime.borrow());
            }
        });
        let (weak, runtime) = (Rc::downgrade(&ui), self.runtime.clone());
        ui.on_clipboard_search(move || {
            if let Some(ui) = weak.upgrade() {
                refresh(&ui, &runtime.borrow());
            }
        });

        let (weak, runtime, tray) = (Rc::downgrade(&ui), self.runtime.clone(), self.tray.clone());
        ui.on_scratchpad(move |change| match change {
            // Same as the note shortcut: the note opens in the island.
            ScratchpadChange::Open => tray
                .borrow_mut()
                .queue(TrayEvent::Hotkey(crate::SCRATCHPAD_HOTKEY)),
            ScratchpadChange::Retention(days) => {
                runtime
                    .borrow_mut()
                    .update(|s| s.workspace.clear_after_days = days);
                if let Some(ui) = weak.upgrade() {
                    refresh(&ui, &runtime.borrow());
                }
            }
            ScratchpadChange::AddFeed { name, url } => {
                let Some(ui) = weak.upgrade() else { return };
                let Some(url) = zeta_workspace::calendar::feed_url(&url) else {
                    ui.set_feed_error("Use the calendar's https:// or webcal:// address.");
                    return;
                };
                if runtime
                    .borrow()
                    .settings()
                    .workspace
                    .calendars
                    .iter()
                    .any(|f| f.url == url)
                {
                    ui.set_feed_error("That calendar is already added.");
                    return;
                }
                let name = match name.trim() {
                    "" => feed_name(&url),
                    name => name.chars().take(40).collect(),
                };
                ui.set_feed_error("");
                runtime.borrow_mut().update(|s| {
                    s.workspace.calendars.push(zeta_settings::CalendarFeed {
                        name,
                        url,
                        color: 0,
                    })
                });
                refresh(&ui, &runtime.borrow());
            }
            ScratchpadChange::RemoveFeed(index) => {
                runtime.borrow_mut().update(|s| {
                    if index < s.workspace.calendars.len() {
                        s.workspace.calendars.remove(index);
                    }
                });
                if let Some(ui) = weak.upgrade() {
                    refresh(&ui, &runtime.borrow());
                }
            }
            ScratchpadChange::RefreshFeeds => {
                crate::calendar::with(|c| c.refresh());
            }
            ScratchpadChange::Board(on) => {
                runtime.borrow_mut().update(|s| s.workspace.board = on);
            }
            ScratchpadChange::Switch(switch, on) => {
                runtime.borrow_mut().update(|s| {
                    let ws = &mut s.workspace;
                    *match switch {
                        WorkspaceSwitch::Drops => &mut ws.drops,
                        WorkspaceSwitch::Capture => &mut ws.capture,
                        WorkspaceSwitch::Carry => &mut ws.carry_over,
                        WorkspaceSwitch::Evening => &mut ws.evening_prompt,
                        WorkspaceSwitch::Glance => &mut ws.morning_glance,
                        WorkspaceSwitch::Chime => &mut ws.chime,
                    } = on;
                });
            }
            ScratchpadChange::CaptureKey(key) => {
                let Some(ui) = weak.upgrade() else { return };
                let key = key.trim().to_string();
                if zeta_win::hotkeys::parse_chord(&key).is_none() {
                    ui.set_capture_error("Use modifiers and one key, like Ctrl+Alt+Space.");
                    return;
                }
                runtime
                    .borrow_mut()
                    .update(|s| s.workspace.capture_key = key);
                let taken = runtime
                    .borrow()
                    .unavailable_hotkeys()
                    .contains(&crate::CAPTURE_HOTKEY);
                ui.set_capture_error(if taken {
                    "Another app already uses that shortcut."
                } else {
                    ""
                });
                refresh(&ui, &runtime.borrow());
            }
            ScratchpadChange::CycleColor(index) => {
                runtime.borrow_mut().update(|s| {
                    if let Some(feed) = s.workspace.calendars.get_mut(index) {
                        feed.color = (feed.color + 1) % CALENDAR_COLORS;
                    }
                });
                if let Some(ui) = weak.upgrade() {
                    refresh(&ui, &runtime.borrow());
                }
            }
        });

        let weak = Rc::downgrade(&ui);
        ui.on_ports(move |action| match action {
            PortsAction::Refresh => {
                if let Some(ui) = weak.upgrade() {
                    ui.set_ports(read_ports());
                }
            }
            PortsAction::Copy(text) => {
                if let Err(err) = zeta_win::clipboard::write_text(&text) {
                    elog!("copy port: {err}");
                }
            }
            PortsAction::Stop { pid, name } => {
                out!("port manager: {}", end_processes(&[pid], true, &name));
                if let Some(ui) = weak.upgrade() {
                    ui.set_ports(read_ports());
                }
            }
        });

        let (weak, runtime) = (Rc::downgrade(&ui), self.runtime.clone());
        let cancel = Rc::new(RefCell::new(Arc::new(AtomicBool::new(false))));
        ui.on_cleaner(move |action| {
            let Some(ui) = weak.upgrade() else { return };
            let fresh = || {
                let flag = Arc::new(AtomicBool::new(false));
                *cancel.borrow_mut() = flag.clone();
                flag
            };
            match action {
                CleanerAction::Scan => {
                    let (roots, _) = crate::cleaner::roots(runtime.borrow().settings());
                    let (flag, send) = (fresh(), ui.cleaner_sink());
                    std::thread::spawn(move || crate::cleaner::scan(roots, flag, send));
                }
                CleanerAction::Stop => cancel.borrow().store(true, Ordering::Relaxed),
                CleanerAction::Delete(paths) => {
                    let (flag, send) = (fresh(), ui.cleaner_sink());
                    std::thread::spawn(move || crate::cleaner::delete(paths, flag, send));
                }
                CleanerAction::AddRoot => {
                    let owner = hwnd_of(ui.window()).map_or(0, |hwnd| hwnd.0 as isize);
                    let send = ui.cleaner_root_sender();
                    // The dialog runs its own modal loop; keep it off the UI thread.
                    std::thread::spawn(move || {
                        if let Some(path) =
                            zeta_win::folders::pick_folder(owner, "Choose a folder to look in")
                        {
                            send(path.display().to_string());
                        }
                    });
                }
                CleanerAction::RootPicked(path) => {
                    let (mut roots, defaults) = crate::cleaner::roots(runtime.borrow().settings());
                    if defaults {
                        roots.clear();
                    }
                    if !roots.iter().any(|r| r.eq_ignore_ascii_case(&path)) {
                        roots.push(path);
                    }
                    runtime.borrow_mut().update(|s| s.cleaner.roots = roots);
                    refresh(&ui, &runtime.borrow());
                }
                CleanerAction::RemoveRoot(index) => {
                    let mut roots = runtime.borrow().settings().cleaner.roots.clone();
                    if index < roots.len() {
                        roots.remove(index);
                        runtime.borrow_mut().update(|s| s.cleaner.roots = roots);
                        refresh(&ui, &runtime.borrow());
                    }
                }
                CleanerAction::Reveal(path) => {
                    if let Err(err) = zeta_win::fluent::reveal(&path) {
                        elog!("show {}: {err}", path.display());
                    }
                }
            }
        });

        let (weak, runtime) = (Rc::downgrade(&ui), self.runtime.clone());
        ui.on_command_bar_key(move |key| {
            let Some(ui) = weak.upgrade() else { return };
            let key = key.trim().to_string();
            if zeta_win::hotkeys::parse_chord(&key).is_none() {
                let shown = runtime.borrow().settings().command_bar.key.clone();
                ui.set_command_bar_key(&shown, "Use modifiers and one key, like Alt+Space.");
                return;
            }
            runtime
                .borrow_mut()
                .update(|s| s.command_bar.key = key.clone());
            let taken = runtime
                .borrow()
                .unavailable_hotkeys()
                .contains(&crate::COMMAND_BAR_HOTKEY);
            let error = if taken {
                "Another app already uses that shortcut."
            } else {
                ""
            };
            ui.set_command_bar_key(&key, error);
        });

        let (weak, runtime) = (Rc::downgrade(&ui), self.runtime.clone());
        ui.on_screenshot_key(move |key| {
            let Some(ui) = weak.upgrade() else { return };
            let key = key.trim().to_string();
            if zeta_win::hotkeys::parse_chord(&key).is_none() {
                let shown = runtime.borrow().settings().screenshot.key.clone();
                ui.set_screenshot_key(&shown, "Use modifiers and one key, like Ctrl+Alt+S.");
                return;
            }
            runtime
                .borrow_mut()
                .update(|s| s.screenshot.key = key.clone());
            let taken = runtime
                .borrow()
                .unavailable_hotkeys()
                .contains(&crate::SNAP_HOTKEY);
            let error = if taken {
                "Another app already uses that shortcut."
            } else {
                ""
            };
            ui.set_screenshot_key(&key, error);
        });

        // Zeta's shortcuts pause while a shortcut box listens; they come back
        // when it stops, or after half a minute if it never says so.
        let (runtime, turn) = (self.runtime.clone(), Rc::new(Cell::new(0u32)));
        ui.on_shortcut_recording(move |on| {
            runtime.borrow_mut().pause_hotkeys(on);
            turn.set(turn.get().wrapping_add(1));
            if on {
                let (runtime, turn, mine) = (runtime.clone(), turn.clone(), turn.get());
                slint::Timer::single_shot(Duration::from_secs(30), move || {
                    if turn.get() == mine {
                        runtime.borrow_mut().pause_hotkeys(false);
                    }
                });
            }
        });

        let runtime = self.runtime.clone();
        ui.on_screenshot_copy(move |on| {
            runtime.borrow_mut().update(|s| s.screenshot.copy = on);
        });

        let runtime = self.runtime.clone();
        ui.on_screen_time(move |change| {
            use zeta_ui::window::ScreenTimeChange;
            match change {
                ScreenTimeChange::IdleMinutes(minutes) => {
                    runtime
                        .borrow_mut()
                        .update(|s| s.screen_time.idle_minutes = minutes);
                }
                ScreenTimeChange::CountSound(on) => {
                    runtime
                        .borrow_mut()
                        .update(|s| s.screen_time.count_sound = on);
                }
                ScreenTimeChange::Reminder { key, minutes } => {
                    runtime.borrow_mut().update(|s| {
                        if minutes == 0 {
                            s.screen_time.reminders.remove(&key);
                        } else {
                            s.screen_time.reminders.insert(key, minutes);
                        }
                    });
                }
                ScreenTimeChange::Skip(key) => {
                    runtime.borrow_mut().update(|s| {
                        if !s.screen_time.skip.contains(&key) {
                            s.screen_time.skip.push(key);
                        }
                    });
                }
                ScreenTimeChange::CountAgain(index) => {
                    runtime.borrow_mut().update(|s| {
                        if index < s.screen_time.skip.len() {
                            s.screen_time.skip.remove(index);
                        }
                    });
                }
                ScreenTimeChange::Clear => crate::screen_time::clear(),
            }
            crate::screen_time::touch();
        });

        let (weak, runtime) = (Rc::downgrade(&ui), self.runtime.clone());
        ui.on_recorder(move |change| {
            use zeta_ui::window::RecorderChange;
            let Some(ui) = weak.upgrade() else { return };
            match change {
                RecorderChange::Key(key) => {
                    let key = key.trim().to_string();
                    if zeta_win::hotkeys::parse_chord(&key).is_none() {
                        let shown = runtime.borrow().settings().recorder.key.clone();
                        ui.set_recorder_key(
                            &shown,
                            "Use modifiers and one key, like Ctrl+Alt+Shift+R.",
                        );
                        return;
                    }
                    runtime
                        .borrow_mut()
                        .update(|s| s.recorder.key = key.clone());
                    let taken = runtime
                        .borrow()
                        .unavailable_hotkeys()
                        .contains(&crate::RECORD_HOTKEY);
                    let error = if taken {
                        "Another app already uses that shortcut."
                    } else {
                        ""
                    };
                    ui.set_recorder_key(&key, error);
                }
                RecorderChange::Pointer(on) => {
                    runtime.borrow_mut().update(|s| s.recorder.pointer = on);
                }
                RecorderChange::Copy(on) => {
                    runtime.borrow_mut().update(|s| s.recorder.copy = on);
                }
                RecorderChange::OpenFolder => {
                    let opened = zeta_win::captures_folder()
                        .filter(|folder| std::fs::create_dir_all(folder).is_ok())
                        .map(|folder| zeta_win::open_settings(&folder.display().to_string()));
                    if let Some(Err(err)) = opened {
                        elog!("open Videos\\Captures: {err}");
                    }
                }
            }
        });

        let (weak, runtime) = (Rc::downgrade(&ui), self.runtime.clone());
        ui.on_displays(move |action| {
            use zeta_ui::window::{DisplayControl, DisplaysAction};
            // Monitors rarely say which mode they are in: remember the pick.
            if let DisplaysAction::Set {
                index,
                control: DisplayControl::Mode,
                value,
            } = action
                && let Some(d) = crate::displays::last().get(index)
            {
                let mut runtime = runtime.borrow_mut();
                runtime.update(|s| {
                    s.displays.last_mode.insert(d.name.clone(), value);
                });
                crate::displays::know(&runtime.settings().displays);
            }
            if let Some(ui) = weak.upgrade() {
                crate::displays::submit(action, ui.displays_sink());
            }
        });

        let runtime = self.runtime.clone();
        ui.on_display_rename(move |monitor, values, value, name| {
            let mut runtime = runtime.borrow_mut();
            let key = crate::displays::mode_key(monitor, value);
            runtime.update(|s| {
                if name.is_empty() {
                    s.displays.mode_names.remove(&key);
                } else {
                    s.displays.mode_names.insert(key, name.to_string());
                }
            });
            crate::displays::know(&runtime.settings().displays);
            crate::displays::mode_labels(monitor, values)
        });

        let weak = Rc::downgrade(&ui);
        ui.on_updates(move |action| {
            use zeta_ui::window::UpdatesAction;
            let Some(ui) = weak.upgrade() else { return };
            let send = ui.updates_sink();
            match action {
                UpdatesAction::List => {
                    std::thread::spawn(move || crate::app_updates::list(send));
                }
                UpdatesAction::Update(item) => {
                    std::thread::spawn(move || crate::app_updates::update(item, send));
                }
            }
        });

        let weak = Rc::downgrade(&ui);
        ui.on_apps(move |action| {
            let Some(ui) = weak.upgrade() else { return };
            match action {
                AppsAction::List => {
                    let send = ui.apps_sink();
                    std::thread::spawn(move || crate::uninstaller::list(send));
                }
                AppsAction::Uninstall(item) => {
                    let send = ui.apps_sink();
                    std::thread::spawn(move || crate::uninstaller::uninstall(item, send));
                }
                AppsAction::Copy(text) => {
                    if let Err(err) = zeta_win::clipboard::write_text(&text) {
                        elog!("copy: {err}");
                    }
                }
                AppsAction::Open(path) => {
                    if let Err(err) = zeta_win::fluent::open_path(&path) {
                        elog!("open {}: {err}", path.display());
                    }
                }
            }
        });

        let weak = Rc::downgrade(&ui);
        ui.on_processes(move |action| {
            let Some(ui) = weak.upgrade() else { return };
            match action {
                ProcsAction::Refresh => ui.set_processes(read_processes()),
                ProcsAction::Copy(text) => {
                    if let Err(err) = zeta_win::clipboard::write_text(&text) {
                        elog!("copy: {err}");
                    }
                }
                ProcsAction::Reveal(path) => {
                    if let Err(err) = zeta_win::fluent::reveal(std::path::Path::new(&path)) {
                        elog!("show {path}: {err}");
                    }
                }
                ProcsAction::End { pids, force, name } => {
                    ui.set_procs_notice(&end_processes(&pids, force, &name));
                    ui.set_processes(read_processes());
                }
            }
        });

        let (weak, runtime, tray) = (Rc::downgrade(&ui), self.runtime.clone(), self.tray.clone());
        ui.on_clean_url(move |change| {
            let Some(ui) = weak.upgrade() else { return };
            match change {
                CleanUrlChange::AutoClean(on) => {
                    let mut runtime = runtime.borrow_mut();
                    runtime.update(|s| s.url_cleaner.auto_clean = on);
                    runtime.sync_tray(&mut tray.borrow_mut());
                }
                CleanUrlChange::CleanNow { link, strip } => {
                    let result = clean_now(&runtime.borrow(), &link, &strip);
                    ui.set_clean_result(&result);
                }
                CleanUrlChange::AlwaysStrip { host, name } => {
                    let site = zeta_urlcleaner::site_key(&host).unwrap_or(host);
                    runtime.borrow_mut().edit_url_rules(|rules| rules.add(&site, &name));
                }
                CleanUrlChange::SetRule { site, name, on } => {
                    runtime.borrow_mut().edit_url_rules(|rules| {
                        if on {
                            rules.enable(&site, &name)
                        } else {
                            rules.disable(&site, &name)
                        }
                    });
                }
                CleanUrlChange::DeleteRule { site, name } => {
                    runtime
                        .borrow_mut()
                        .edit_url_rules(|rules| rules.remove_added(&site, &name));
                }
                CleanUrlChange::AddRule(text) => {
                    let error = match zeta_urlcleaner::parse_rule_token(&text) {
                        None => "Type a parameter name like ref, or a site and name like example.com|ref",
                        Some((site, name)) => {
                            if runtime
                                .borrow_mut()
                                .edit_url_rules(|rules| rules.add(&site, &name))
                            {
                                ""
                            } else {
                                "That rule is already in the list"
                            }
                        }
                    };
                    ui.set_rule_error(error);
                }
            }
            refresh(&ui, &runtime.borrow());
        });

        let (weak, runtime, preview) = (
            Rc::downgrade(&ui),
            self.runtime.clone(),
            self.preview.clone(),
        );
        ui.on_island_section(move || {
            if let Some(ui) = weak.upgrade() {
                sync_preview(&ui, &runtime.borrow(), &preview);
            }
        });
        let (weak, runtime, preview) = (
            Rc::downgrade(&ui),
            self.runtime.clone(),
            self.preview.clone(),
        );
        ui.on_navigate(move |_| {
            if let Some(ui) = weak.upgrade() {
                sync_preview(&ui, &runtime.borrow(), &preview);
            }
        });
        let (weak, shared, preview) = (
            Rc::downgrade(&ui),
            self.runtime.clone(),
            self.preview.clone(),
        );
        ui.on_island(move |change| {
            let mut runtime = shared.borrow_mut();
            match change {
                IslandChange::On(on) => runtime.update(|s| s.island.enabled = on),
                IslandChange::HideFullscreen(on) => {
                    runtime.update(|s| s.island.hide_fullscreen = on)
                }
                IslandChange::Shake(on) => runtime.update(|s| s.island.shake = on),
                IslandChange::LyricsOnline(on) => runtime.update(|s| s.island.lyrics_online = on),
                IslandChange::Position(i) => runtime.update(|s| {
                    s.island.position = zeta_ui::pages::island::POSITIONS[i.min(7)].into()
                }),
                IslandChange::OpenOnClick(on) => runtime.update(|s| s.island.open_on_click = on),
                IslandChange::Gestures(on) => runtime.update(|s| s.island.gestures = on),
                IslandChange::ShowRecording(on) => runtime.update(|s| s.island.show_recording = on),
                IslandChange::ShowJobs(on) => runtime.update(|s| s.island.show_jobs = on),
                IslandChange::ShowControls(on) => runtime.update(|s| s.island.show_controls = on),
                IslandChange::FollowApp(on) => runtime.update(|s| s.island.follow_app = on),
                IslandChange::Border(i) => runtime
                    .update(|s| s.island.border = zeta_ui::pages::island::BORDERS[i.min(2)].into()),
                IslandChange::BorderColor(i) => runtime.update(|s| {
                    s.island.border_color = zeta_ui::pages::island::BORDER_COLORS[i.min(5)].0.into()
                }),
                IslandChange::BorderAnimated(on) => {
                    runtime.update(|s| s.island.border_animated = on)
                }
                IslandChange::Menu(i) => runtime
                    .update(|s| s.island.menu = zeta_ui::pages::island::MENUS[i.min(1)].into()),
                IslandChange::Quick(on) => runtime.update(|s| s.island.quick = on),
                IslandChange::QuickSlot(slot, choice) => runtime.update(|s| {
                    quick_edit(&mut s.island, |sides| {
                        zeta_ui::pages::island::quick_set(sides, slot, choice)
                    })
                }),
                IslandChange::QuickMove(slot, side, at) => runtime.update(|s| {
                    quick_edit(&mut s.island, |sides| {
                        zeta_ui::pages::island::quick_move(sides, slot, side, at)
                    })
                }),
                IslandChange::QuickName(slot, name) => runtime.update(|s| {
                    let key = quick_slots(&s.island)
                        .get(slot)
                        .and_then(|choice| choice.checked_sub(1))
                        .and_then(|i| zeta_ui::island::quick::ACTIONS.get(i))
                        .map(|a| a.0);
                    if let Some(key) = key {
                        if name.is_empty() {
                            s.island.quick_names.remove(key);
                        } else {
                            let name = name.chars().take(40).collect();
                            s.island.quick_names.insert(key.into(), name);
                        }
                    }
                }),
                IslandChange::Width(width) => runtime.update(|s| {
                    let (least, most) = zeta_ui::island::quick::WIDTHS;
                    s.island.width = width.clamp(least as u32, most as u32);
                }),
                IslandChange::QuickAdd(side) => runtime.update(|s| {
                    quick_edit(&mut s.island, |sides| {
                        zeta_ui::pages::island::quick_add(sides, side)
                    })
                }),
                IslandChange::SectionShown(at, on) => runtime.update(|s| {
                    use zeta_ui::island::quick;
                    if let Some(key) = quick::ordered(&s.island.sections).get(at) {
                        quick::set_hidden(&mut s.island.hidden_sections, key, !on);
                    }
                }),
                IslandChange::SectionDrop(from, to) => runtime.update(|s| {
                    zeta_ui::island::quick::move_section(&mut s.island.sections, from, to)
                }),
                IslandChange::Look(i) => runtime
                    .update(|s| s.island.look = zeta_ui::pages::island::LOOKS[i.min(2)].into()),
                IslandChange::ClearShelf => {
                    runtime.shelf_edit(|shelf| {
                        let had = !shelf.items.is_empty();
                        shelf.clear();
                        had
                    });
                }
            }
            drop(runtime);
            // The list and the picture follow the change at once.
            if let Some(ui) = weak.upgrade() {
                refresh(&ui, &shared.borrow());
                sync_preview(&ui, &shared.borrow(), &preview);
            }
        });

        let (weak, runtime, tray) = (Rc::downgrade(&ui), self.runtime.clone(), self.tray.clone());
        ui.on_scroll(move |change| {
            let Some(ui) = weak.upgrade() else { return };
            match change {
                ScrollChange::On(on) => {
                    let mut runtime = runtime.borrow_mut();
                    runtime.update(|s| s.scroll.enabled = on);
                    runtime.sync_tray(&mut tray.borrow_mut());
                }
                ScrollChange::InvertVertical(on) => runtime
                    .borrow_mut()
                    .update(|s| s.scroll.invert_vertical = on),
                ScrollChange::InvertHorizontal(on) => runtime
                    .borrow_mut()
                    .update(|s| s.scroll.invert_horizontal = on),
                ScrollChange::Modifier(key) => runtime
                    .borrow_mut()
                    .update(|s| s.scroll.horizontal_modifier = key),
                ScrollChange::Smooth(on) => runtime.borrow_mut().update(|s| s.scroll.smooth = on),
                ScrollChange::Frames(frames) => runtime
                    .borrow_mut()
                    .update(|s| s.scroll.frames_per_notch = frames),
                ScrollChange::Linear(on) => runtime.borrow_mut().update(|s| s.scroll.linear = on),
                ScrollChange::DragOn(on) => {
                    runtime.borrow_mut().update(|s| s.mouse.drag_scroll = on)
                }
                ScrollChange::DragReverse(on) => {
                    runtime.borrow_mut().update(|s| s.mouse.drag_reverse = on)
                }
                ScrollChange::DragTrigger(i) => runtime.borrow_mut().update(|s| {
                    s.mouse.drag_trigger = zeta_ui::pages::scrolling::DRAG_TRIGGERS[i.min(3)].into()
                }),
                ScrollChange::DragGesture(i) => runtime.borrow_mut().update(|s| {
                    s.mouse.drag_gesture = zeta_ui::pages::scrolling::DRAG_GESTURES[i.min(1)].into()
                }),
                ScrollChange::DragSpeed(i) => runtime
                    .borrow_mut()
                    .update(|s| s.mouse.drag_speed = i.min(2) as i8 - 1),
                ScrollChange::Exclude(entry) => {
                    let message = exclude_app(&mut runtime.borrow_mut(), &entry);
                    ui.set_app_error(message);
                }
                ScrollChange::Unexclude(app) => {
                    let mut list = parse_excluded(&runtime.borrow().settings().scroll.excluded);
                    list.retain(|seen| !seen.eq_ignore_ascii_case(&app));
                    runtime
                        .borrow_mut()
                        .update(|s| s.scroll.excluded = join_excluded(&list));
                }
                ScrollChange::BrowseForApp => {
                    let owner = hwnd_of(ui.window()).map_or(0, |hwnd| hwnd.0 as isize);
                    let send = ui.exclude_sender();
                    // The dialog runs its own modal loop; keep it off the UI thread.
                    std::thread::spawn(move || {
                        if let Some(path) =
                            fluent::pick_program(owner, "Choose an app to leave alone")
                        {
                            send(path.display().to_string());
                        }
                    });
                }
                ScrollChange::FlipTouchpad => {
                    if let Some(direction) = zeta_win::touchpad_scroll_direction()
                        && let Err(err) =
                            zeta_win::set_touchpad_scroll_direction(1 - direction.min(1))
                    {
                        elog!("touchpad direction: {err}");
                    }
                }
                ScrollChange::OpenTouchpadSettings => {
                    if let Err(err) = fluent::open_uri("ms-settings:devices-touchpad") {
                        elog!("cannot open touchpad settings: {err}");
                    }
                }
            }
            refresh(&ui, &runtime.borrow());
        });

        // Changes made elsewhere (tray menu, hotkeys) show up while the window is open.
        // Subscribers run inside a runtime borrow, so the refresh waits a turn.
        let (weak, runtime) = (Rc::downgrade(&ui), self.runtime.clone());
        self.runtime.borrow_mut().subscribe(Box::new(move || {
            let (weak, runtime) = (weak.clone(), runtime.clone());
            slint::Timer::single_shot(Duration::ZERO, move || {
                if let Some(ui) = weak.upgrade() {
                    refresh(&ui, &runtime.borrow());
                }
            });
        }));

        self.ui = Some(ui.clone());
        Some(ui)
    }
}

/// A name for a feed added without one, from where it comes from.
fn feed_name(url: &str) -> String {
    let host = crate::calendar::host(url);
    if host.contains("google.") {
        "Google Calendar".into()
    } else if host.contains("outlook.") || host.contains("office365.") || host.contains("live.com")
    {
        "Outlook".into()
    } else if host.contains("icloud.com") {
        "iCloud".into()
    } else {
        host
    }
}

/// Each listed feed with how it is doing.
fn calendar_rows(runtime: &Runtime) -> Vec<FeedRow> {
    let feeds = &runtime.settings().workspace.calendars;
    let statuses = crate::calendar::with(|c| c.statuses()).unwrap_or_default();
    let now = crate::workspace::now().unix;
    feeds
        .iter()
        .enumerate()
        .map(|(i, feed)| {
            let host = crate::calendar::host(&feed.url);
            let same = |s: &&crate::calendar::FeedStatus| s.name == feed.name && s.host == host;
            // Statuses come in feed order; two feeds can share a name and host.
            let status = statuses
                .get(i)
                .filter(same)
                .or_else(|| statuses.iter().find(same));
            let (detail, failed) = match status {
                Some(s) => match (&s.error, s.updated) {
                    (Some(err), Some(at)) => (
                        format!("{err}; showing the copy from {}", ago(now - at)),
                        true,
                    ),
                    (Some(err), None) => (err.clone(), true),
                    (None, Some(at)) => (format!("Updated {} · {host}", ago(now - at)), false),
                    (None, None) => (format!("Fetching… · {host}"), false),
                },
                None if !runtime.settings().is_installed(Feature::Scratchpad) => {
                    ("Install Scratchpad to show it on the island".into(), false)
                }
                None => (format!("Fetching… · {host}"), false),
            };
            FeedRow {
                name: feed.name.clone(),
                detail,
                failed,
                color: feed.color,
            }
        })
        .collect()
}

fn ago(seconds: i64) -> String {
    match seconds.max(0) {
        0..60 => "just now".into(),
        s @ 60..3600 => format!("{} min ago", s / 60),
        s @ 3600..86_400 => format!("{} h ago", s / 3600),
        s => format!("{} days ago", s / 86_400),
    }
}

fn show_update(ui: &SettingsUi, runtime: &Runtime) {
    let update = crate::self_update::view(runtime.data_root(), ago);
    ui.set_update(
        &update.title,
        &update.detail,
        update.available,
        update.checking,
    );
}

fn refresh(ui: &SettingsUi, runtime: &Runtime) {
    if !zeta_settings::Store::is_preview() {
        show_update(ui, runtime);
        ui.set_check_updates(runtime.settings().check_for_updates);
    }
    show_panel_choices(ui, runtime);
    ui.set_installed(&runtime.installed());
    ui.set_settings_kept(&runtime.settings_kept());
    ui.set_appearance(match runtime.settings().appearance {
        Appearance::System => 0,
        Appearance::Light => 1,
        Appearance::Dark => 2,
    });
    ui.set_start_at_login(
        runtime.settings().start_at_login,
        crate::setup::is_installed_copy(),
    );
    ui.set_home(&home_cards(runtime));
    ui.set_keep_awake(&keep_awake_view(runtime));
    ui.set_window_layout(&window_layout_view(runtime));
    ui.set_monitor_focus(crate::monitor_focus::view(runtime));
    ui.set_clean_url(&clean_url_view(runtime));
    ui.set_scroll(&scroll_view(runtime));
    ui.set_island(&island_view(runtime));
    ui.set_monitor(&monitor_view(runtime));
    ui.set_batteries(crate::batteries::view(runtime.settings()));
    let ws = &runtime.settings().workspace;
    ui.set_scratchpad(&WorkspaceView {
        retention_days: ws.clear_after_days,
        board: ws.board,
        drops: ws.drops,
        capture: ws.capture,
        capture_key: ws.capture_key.clone(),
        carry: ws.carry_over,
        evening: ws.evening_prompt,
        glance: ws.morning_glance,
        chime: ws.chime,
    });
    ui.set_calendars(&calendar_rows(runtime));
    let snippets: Vec<(String, String)> = runtime
        .settings()
        .snippets
        .items
        .iter()
        .map(|s| (s.trigger.clone(), s.text.clone()))
        .collect();
    ui.set_snippets(&snippets);
    let pins: Vec<(String, String, bool)> = runtime
        .settings()
        .launcher
        .pins
        .iter()
        .map(|p| {
            let missing =
                !zeta_ui::launcher::is_link(&p.target) && !std::path::Path::new(&p.target).exists();
            (p.name.clone(), p.target.clone(), missing)
        })
        .collect();
    ui.set_pins(&pins);
    ui.set_side_buttons(
        runtime.settings().is_installed(Feature::MouseNavigation),
        &parse_excluded(&runtime.settings().mouse.back_forward_apps),
    );
    let picker = &runtime.settings().color_picker;
    ui.set_color_picker(picker.format, &picker.history);
    ui.set_ports_can_stop(runtime.settings().is_installed(Feature::KillProcess));
    if ui.showing(PageId::Ports) && runtime.settings().is_installed(Feature::PortManager) {
        ui.set_ports(read_ports());
    }
    if ui.showing(PageId::Uninstaller)
        && runtime.settings().is_installed(Feature::Uninstaller)
        && ui.apps_wants_list()
    {
        let send = ui.apps_sink();
        std::thread::spawn(move || crate::uninstaller::list(send));
    }
    if runtime.settings().is_installed(Feature::ScreenTime) {
        thread_local! {
            static SHOWN: std::cell::Cell<Option<(u64, i64, bool)>> = const { std::cell::Cell::new(None) };
        }
        let island_on =
            runtime.settings().is_installed(Feature::Notch) && runtime.settings().island.enabled;
        let now = (
            crate::screen_time::version(),
            crate::screen_time::today(),
            island_on,
        );
        if SHOWN.replace(Some(now)) != Some(now) {
            let options = &runtime.settings().screen_time;
            let usage = crate::screen_time::shown(&options.skip);
            ui.set_screen_time(&usage, now.1);
            ui.set_screen_time_reminders(
                &usage,
                now.1,
                &options.reminders,
                &options.skip,
                island_on,
            );
            ui.set_screen_time_options(
                options.idle_minutes,
                options.count_sound,
                &crate::screen_time::names(&options.skip),
            );
        }
    }
    let displays_shown =
        ui.showing(PageId::Displays) && runtime.settings().is_installed(Feature::Brightness);
    let displays_back = ui.displays_visited(displays_shown, crate::displays::last);
    if displays_shown && (ui.displays_wants_read() || displays_back) {
        crate::displays::know(&runtime.settings().displays);
        crate::displays::submit(zeta_ui::window::DisplaysAction::Read, ui.displays_sink());
    }
    if ui.showing(PageId::AppUpdates)
        && runtime.settings().is_installed(Feature::AppUpdates)
        && ui.updates_wants_list()
    {
        let send = ui.updates_sink();
        std::thread::spawn(move || crate::app_updates::list(send));
    }
    if runtime.settings().is_installed(Feature::ScreenOCR) {
        ui.set_screen_text_languages(crate::text_grab::languages());
    }
    if crate::command_bar::available(runtime.settings()) {
        ui.set_command_tools(
            runtime.settings().is_installed(Feature::CommandBar),
            runtime.settings().is_installed(Feature::WindowPicker),
        );
        let taken = runtime
            .unavailable_hotkeys()
            .contains(&crate::COMMAND_BAR_HOTKEY);
        let error = if taken {
            "That shortcut is taken or not understood; set another."
        } else {
            ""
        };
        ui.set_command_bar_key(&runtime.settings().command_bar.key, error);
    }
    if runtime.settings().is_installed(Feature::Screenshot) {
        let taken = runtime.unavailable_hotkeys().contains(&crate::SNAP_HOTKEY);
        let error = if taken {
            "That shortcut is taken or not understood; set another."
        } else {
            ""
        };
        ui.set_screenshot_key(&runtime.settings().screenshot.key, error);
        ui.set_screenshot_copy(runtime.settings().screenshot.copy);
    }
    if runtime.settings().is_installed(Feature::ScreenRecorder) {
        let taken = runtime
            .unavailable_hotkeys()
            .contains(&crate::RECORD_HOTKEY);
        let error = if taken {
            "That shortcut is taken or not understood; set another."
        } else {
            ""
        };
        let recorder = &runtime.settings().recorder;
        ui.set_recorder_key(&recorder.key, error);
        ui.set_recorder(recorder.pointer, recorder.copy, &crate::recorder::folder());
    }
    if ui.showing(PageId::Cleaner) {
        let (roots, defaults) = crate::cleaner::roots(runtime.settings());
        ui.set_cleaner_roots(&roots, defaults);
    }
    if ui.showing(PageId::Processes) && runtime.settings().is_installed(Feature::KillProcess) {
        ui.set_processes(read_processes());
    }
    ui.set_clipboard_parts(
        runtime.settings().is_installed(Feature::ClipboardHistory),
        runtime.settings().is_installed(Feature::PastePlain),
    );
    let images = runtime.clipboard_images_dir();
    ui.set_clipboard(runtime.history(), unix_now(), &|meta| {
        thumbnail(&images, meta.hash, &meta.file)
    });
}

fn read_processes() -> Option<Vec<ProcInput>> {
    match zeta_win::processes::list() {
        Ok(list) => Some(
            list.into_iter()
                .map(|p| ProcInput {
                    pid: p.pid,
                    parent: p.parent,
                    name: p.name,
                    path: p.path,
                    cpu_time: p.cpu_time,
                    memory: p.memory,
                })
                .collect(),
        ),
        Err(err) => {
            elog!("processes: {err}");
            None
        }
    }
}

/// End what the person confirmed; what happened, in a sentence.
fn end_processes(pids: &[u32], force: bool, name: &str) -> String {
    let own = std::process::id();
    let mut refused = 0;
    let mut asked = 0;
    for &pid in pids {
        if zeta_ui::pages::processes::protected(pid, name, own) {
            refused += 1;
        } else if !force {
            asked += zeta_win::processes::close(pid);
        } else if let Err(err) = zeta_win::processes::terminate(pid) {
            out!("kill process: {name} ({pid}) refused: {err}");
            refused += 1;
        }
    }
    if !force {
        return if asked == 0 {
            format!(
                "{name} has no open window to close (it may be in the tray). Use Force end instead."
            )
        } else {
            format!("Asked {name} to close. If it only went to the tray, use Force end.")
        };
    }
    if refused == pids.len() {
        format!(
            "Windows would not let Zeta end {name}. It may need administrator rights, which Zeta never asks for."
        )
    } else if refused > 0 {
        format!(
            "Ended {name}, but Windows kept {refused} of its processes running. They may need administrator rights."
        )
    } else {
        format!("Ended {name}.")
    }
}

fn read_ports() -> Option<Vec<PortInput>> {
    match zeta_win::ports::listening() {
        Ok(listeners) => Some(
            listeners
                .into_iter()
                .map(|l| PortInput {
                    port: l.port,
                    address: l.address,
                    pid: l.pid,
                    process: l.process,
                })
                .collect(),
        ),
        Err(err) => {
            elog!("ports: {err}");
            None
        }
    }
}

fn monitor_view(runtime: &Runtime) -> MonitorView {
    let devices = if runtime.settings().is_installed(Feature::ConnectedDevices) {
        crate::batteries::devices()
    } else {
        Vec::new()
    };
    let wanted = runtime.measures();
    let Some(monitor) = runtime.monitor() else {
        return MonitorView {
            devices,
            ..MonitorView::default()
        };
    };
    let (reading, snapshot) = monitor.now();
    if reading == 0 {
        return MonitorView {
            reading: true,
            devices,
            ..MonitorView::default()
        };
    }
    let input = crate::monitor::input(&snapshot, wanted);
    MonitorView {
        reading: false,
        cards: system::cards(&input),
        drives: system::rows(system::Detail::Drives, &input).1,
        chips: system::rows(system::Detail::Graphics, &input).1,
        devices,
    }
}

fn island_view(runtime: &Runtime) -> IslandView {
    let settings = runtime.settings();
    IslandView {
        island_installed: settings.is_installed(Feature::Notch),
        on: settings.island.enabled,
        hide_fullscreen: settings.island.hide_fullscreen,
        shelf_installed: settings.is_installed(Feature::Shelf),
        shelf_count: runtime.shelf().map_or(0, |shelf| shelf.items.len()),
        shake: settings.island.shake,
        lyrics_online: settings.island.lyrics_online,
        position: zeta_ui::pages::island::index_of(
            &zeta_ui::pages::island::POSITIONS,
            &settings.island.position,
        ),
        look: zeta_ui::pages::island::index_of(
            &zeta_ui::pages::island::LOOKS,
            &settings.island.look,
        ),
        open_on_click: settings.island.open_on_click,
        gestures: settings.island.gestures,
        show_recording: settings.island.show_recording,
        show_jobs: settings.island.show_jobs,
        show_controls: settings.island.show_controls,
        follow_app: settings.island.follow_app,
        border: zeta_ui::pages::island::index_of(
            &zeta_ui::pages::island::BORDERS,
            &settings.island.border,
        ),
        border_color: zeta_ui::pages::island::BORDER_COLORS
            .iter()
            .position(|c| c.0 == settings.island.border_color)
            .unwrap_or(0),
        border_animated: settings.island.border_animated,
        menu: zeta_ui::pages::island::index_of(
            &zeta_ui::pages::island::MENUS,
            &settings.island.menu,
        ),
        quick: settings.island.quick,
        quick_slots: quick_slots(&settings.island),
        quick_labels: quick_slots(&settings.island).map(|choice| {
            choice
                .checked_sub(1)
                .and_then(|i| zeta_ui::island::quick::ACTIONS.get(i))
                .and_then(|a| settings.island.quick_names.get(a.0))
                .cloned()
                .unwrap_or_default()
        }),
        width: settings.island.width,
        sections: zeta_ui::pages::island::sections(
            &settings.island.sections,
            &settings.island.hidden_sections,
            |key| section_installed(runtime, key),
        ),
    }
}

fn scroll_view(runtime: &Runtime) -> ScrollView {
    let settings = runtime.settings();
    let scroll = &settings.scroll;
    let installed = StatusSource::installed(runtime);
    let sections = scroll_sections(&installed);
    let failure = sections.first().and_then(|_| {
        [
            Feature::ScrollInverter,
            Feature::ScrollHorizontal,
            Feature::SmoothScroll,
            Feature::LinearScroll,
        ]
        .into_iter()
        .find_map(|feature| match Runtime::status(runtime, feature) {
            FeatureStatus::Failed(reason) => Some(reason),
            _ => None,
        })
    });
    let (on, status, failed) = master_state(
        runtime.wheel_running(),
        failure.as_deref(),
        if runtime.wheel_running() {
            "Applies the wheel settings below"
        } else {
            "Off"
        },
    );
    ScrollView {
        on,
        status,
        failed,
        sections,
        invert_vertical: scroll.invert_vertical,
        invert_horizontal: scroll.invert_horizontal,
        modifier: scroll.horizontal_modifier.clone(),
        smooth: scroll.smooth,
        frames: scroll.frames_per_notch,
        linear: scroll.linear,
        excluded: parse_excluded(&scroll.excluded),
        touchpad_reversed: zeta_win::touchpad_scroll_direction().map(|direction| direction == 1),
        drag_on: runtime.drag_running(),
        drag_failed: settings.mouse.drag_scroll && !runtime.drag_running(),
        drag_trigger: zeta_ui::pages::scrolling::DRAG_TRIGGERS
            .iter()
            .position(|k| *k == settings.mouse.drag_trigger)
            .unwrap_or(0),
        drag_gesture: zeta_ui::pages::scrolling::DRAG_GESTURES
            .iter()
            .position(|k| *k == settings.mouse.drag_gesture)
            .unwrap_or(0),
        drag_speed: (settings.mouse.drag_speed.clamp(-1, 1) + 1) as usize,
        drag_reverse: settings.mouse.drag_reverse,
    }
}

/// Add a program to the scroll exclusions; returns the message for the add box.
fn exclude_app(runtime: &mut Runtime, entry: &str) -> &'static str {
    let mut list = parse_excluded(&runtime.settings().scroll.excluded);
    if add_excluded(&mut list, entry) {
        runtime.update(|s| s.scroll.excluded = join_excluded(&list));
        ""
    } else if add_excluded(&mut Vec::new(), entry) {
        "That app is already in the list"
    } else {
        "Type a program name ending in .exe, like game.exe"
    }
}

fn clean_url_view(runtime: &Runtime) -> CleanUrlView {
    let settings = runtime.settings();
    if !settings.is_installed(Feature::UrlCleaner) {
        return CleanUrlView::default();
    }
    let rules = url_rules(settings);
    CleanUrlView {
        auto_clean: settings.url_cleaner.auto_clean,
        groups: rule_groups(&rules),
        picker: clipboard_text().and_then(|text| link_picker(&text, &rules)),
    }
}

thread_local! {
    /// Clipboard text, re-read only when Windows' clipboard sequence number moves.
    static CLIPBOARD_TEXT: RefCell<Option<(u32, Option<String>)>> = const { RefCell::new(None) };
}

fn clipboard_text() -> Option<String> {
    let sequence = zeta_win::clipboard::sequence();
    CLIPBOARD_TEXT.with(|cache| {
        let mut cache = cache.borrow_mut();
        match &*cache {
            Some((seen, text)) if *seen == sequence => text.clone(),
            _ => {
                let text = zeta_win::clipboard::read_text();
                *cache = Some((sequence, text.clone()));
                text
            }
        }
    })
}

/// "Clean now": the picker's choices when it still shows this link, else the rules.
fn clean_now(runtime: &Runtime, link: &str, strip: &[bool]) -> String {
    let Some(text) = zeta_win::clipboard::read_text() else {
        return "The clipboard doesn't hold a link".into();
    };
    let rules = url_rules(runtime.settings());
    let same_link = !link.is_empty()
        && zeta_urlcleaner::LinkParts::parse(&text).is_some_and(|parts| parts.text() == link);
    let cleaned = if same_link {
        let names: Vec<String> = link_picker(&text, &rules)
            .map(|picker| {
                picker
                    .params
                    .into_iter()
                    .zip(strip)
                    .filter(|(_, strip)| **strip)
                    .map(|(param, _)| param.name)
                    .collect()
            })
            .unwrap_or_default();
        strip_chosen(&text, strip).map(|url| (url, names))
    } else {
        zeta_urlcleaner::clean_with(&text, &rules)
            .filter(|cleaned| !cleaned.removed.is_empty())
            .map(|cleaned| (cleaned.url, cleaned.removed))
    };
    match cleaned {
        Some((url, removed)) => match zeta_win::clipboard::write_text(&url) {
            Ok(()) => format!("Removed {}", removed.join(", ")),
            Err(err) => format!("Couldn't update the clipboard: {err}"),
        },
        None if zeta_urlcleaner::LinkParts::parse(&text).is_none() => {
            "The clipboard doesn't hold a link".into()
        }
        None => "Nothing to remove from this link".into(),
    }
}

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0)
}

thread_local! {
    /// Decoded once per picture; keyed by content hash.
    static THUMBNAILS: RefCell<HashMap<u64, Option<Rc<Thumbnail>>>> = RefCell::new(HashMap::new());
}

fn thumbnail(images: &std::path::Path, hash: u64, file: &str) -> Option<Rc<Thumbnail>> {
    THUMBNAILS.with(|cache| {
        cache
            .borrow_mut()
            .entry(hash)
            .or_insert_with(|| {
                let bytes = std::fs::read(images.join(file)).ok()?;
                dib_thumbnail(&bytes, 96, 72).map(Rc::new)
            })
            .clone()
    })
}

/// Put a history entry back on the clipboard (text, or the picture as DIB + PNG).
pub(crate) fn copy_entry(runtime: &Runtime, index: usize, at: u64) {
    let Some(entry) = runtime.clipboard_entry(index, at) else {
        return;
    };
    let result = match &entry.image {
        Some(image) => {
            let images = runtime.clipboard_images_dir();
            match std::fs::read(images.join(&image.file)) {
                Ok(dib) => {
                    let png = image
                        .png
                        .as_ref()
                        .and_then(|name| std::fs::read(images.join(name)).ok());
                    zeta_win::clipboard::write_image(&dib, png.as_deref())
                        .map_err(|err| err.to_string())
                }
                Err(err) => Err(err.to_string()),
            }
        }
        None => zeta_win::clipboard::write_text(&entry.text).map_err(|err| err.to_string()),
    };
    match result {
        Ok(()) => zeta_win::clipboard::mark_replayed(),
        Err(err) => elog!("cannot copy the clipboard entry: {err}"),
    }
}

fn window_layout_view(runtime: &Runtime) -> WindowLayoutView {
    let settings = &runtime.settings().window_layout;
    let bindings: Vec<_> = crate::bindings::BINDINGS
        .iter()
        .map(|b| (b.id, b.action.id(), b.name))
        .collect();
    WindowLayoutView {
        window_gap: settings.window_gap,
        screen_gap: settings.screen_gap,
        margin_percent: settings.margin_percent,
        cycles_thirds: settings.side_repeat_cycles_thirds,
        shortcuts: shortcut_rows(&bindings, runtime.unavailable_hotkeys()),
    }
}

fn keep_awake_view(runtime: &Runtime) -> KeepAwakeView {
    let settings = &runtime.settings().keep_awake;
    let status = Runtime::status(runtime, Feature::KeepAwake);
    KeepAwakeView {
        on: status == FeatureStatus::Running,
        status: match &status {
            FeatureStatus::Failed(reason) => format!("Couldn't keep the PC awake: {reason}"),
            _ => runtime.summary(PageId::KeepAwake),
        },
        failed: matches!(status, FeatureStatus::Failed(_)),
        include_display: settings.include_display,
        duration_minutes: settings.duration_minutes,
        battery_floor: settings.battery_floor,
    }
}

impl StatusSource for Runtime {
    fn installed(&self) -> Vec<Feature> {
        IMPLEMENTED
            .into_iter()
            .filter(|f| self.settings().is_installed(*f))
            .collect()
    }

    fn status(&self, f: Feature) -> FeatureStatus {
        Runtime::status(self, f)
    }

    fn summary(&self, page: PageId) -> String {
        let settings = self.settings();
        match page {
            PageId::KeepAwake => match Runtime::status(self, Feature::KeepAwake) {
                FeatureStatus::Running => {
                    let what = if settings.keep_awake.include_display {
                        "PC and screen stay awake"
                    } else {
                        "PC won't sleep"
                    };
                    match self.keep_awake_ends() {
                        Some(end) => format!(
                            "{what} for another {}",
                            remaining_text(end.saturating_duration_since(Instant::now()))
                        ),
                        None => format!("{what} until you turn this off"),
                    }
                }
                _ => "Your PC sleeps as usual".into(),
            },
            PageId::MonitorFocus => {
                let focus = &settings.window_layout.focus;
                if focus.enabled {
                    format!("{} to switch screens", focus.key)
                } else {
                    "Off".into()
                }
            }
            PageId::WindowLayout => {
                format!(
                    "{} shortcuts to place windows",
                    crate::bindings::BINDINGS.len()
                )
            }
            PageId::Clipboard => match self.history().map(|h| h.len()) {
                Some(1) => "1 item saved".into(),
                Some(n) => format!("{n} items saved"),
                None if settings.is_installed(Feature::PastePlain)
                    && !settings.is_installed(Feature::ClipboardHistory) =>
                {
                    "Paste as plain text".into()
                }
                None => "Not recording".into(),
            },
            PageId::CleanUrl if settings.url_cleaner.auto_clean => {
                "Cleans links as you copy them".into()
            }
            PageId::CleanUrl => "Cleans the copied link when you press the shortcut".into(),
            PageId::Ports => "See which apps listen on which ports".into(),
            PageId::Processes => "Search running processes and end them".into(),
            PageId::Cleaner => "Find and delete what your tools can make again".into(),
            PageId::Uninstaller => "Everything installed, and a way to remove each".into(),
            PageId::CommandBar if !settings.is_installed(Feature::CommandBar) => {
                "Find a window by title, app or display".into()
            }
            PageId::CommandBar if settings.is_installed(Feature::WindowPicker) => {
                "Open apps and paths or press Ctrl+Tab to switch windows".into()
            }
            PageId::CommandBar => "Open apps and paths, calculate or find emoji".into(),
            PageId::ScreenText => "Copy text or a QR code from anything on screen".into(),
            PageId::Screenshot => "Capture part of the screen, mark it up, copy or save it".into(),
            PageId::Recorder => "Record part of the screen to a video".into(),
            PageId::AppUpdates => "Every app winget can update, one click each".into(),
            PageId::Displays => "Brightness, picture mode and input for each screen".into(),
            PageId::ScreenTime => "How long you use each app, per day".into(),
            PageId::Scratchpad => "Notes one shortcut away".into(),
            PageId::ColorPicker => "Copy any color on screen".into(),
            PageId::Snippets => "Short triggers that type longer text".into(),
            PageId::Island => {
                let shelf = match self.shelf().map(|shelf| shelf.items.len()) {
                    Some(1) => "1 item on the shelf".to_string(),
                    Some(n) => format!("{n} items on the shelf"),
                    None => String::new(),
                };
                let island = if !settings.is_installed(Feature::Notch) {
                    ""
                } else if settings.island.enabled {
                    "Island on"
                } else {
                    "Island off"
                };
                match (island.is_empty(), shelf.is_empty()) {
                    (false, false) => format!("{island} · {shelf}"),
                    (true, true) => "Island tools".into(),
                    (true, false) => shelf,
                    (_, true) => island.to_string(),
                }
            }
            PageId::Scrolling => self.scrolling_summary(),
        }
    }
}

fn show_panel_choices(ui: &SettingsUi, runtime: &Runtime) {
    let installed = StatusSource::installed(runtime);
    let (buttons, sections) = flyout::choices(&installed, &runtime.settings().tray_panel.hidden);
    ui.set_panel_choices(&buttons, &sections);
}

/// The panel's buttons say what each feature really does: auto-clean and
/// the wheel hook are settings switches, so they read as on only when set.
fn fill_flyout(flyout: &FlyoutUi, runtime: &Runtime) {
    let settings = runtime.settings();
    let installed = StatusSource::installed(runtime);
    let hidden = &settings.tray_panel.hidden;
    let tiles = flyout::tiles(&installed, hidden, |key| match key {
        "island" => settings.island.enabled,
        "awake" => Runtime::status(runtime, Feature::KeepAwake) == FeatureStatus::Running,
        "mic" => runtime.mic_muting(),
        "record" => crate::recorder::active(),
        "links" => settings.url_cleaner.auto_clean,
        "scroll" => runtime.wheel_running(),
        _ => false,
    });
    let clipboard = flyout::shows("clipboard", &installed, hidden);
    let recent = runtime
        .history()
        .filter(|_| clipboard)
        .map(|history| flyout::recent(history, 3))
        .unwrap_or_default();
    flyout.set_content(tiles, recent, clipboard);
    let volume = flyout::shows("volume", &installed, hidden)
        .then(|| {
            zeta_win::volume::Output::open()
                .and_then(|o| o.level())
                .ok()
        })
        .flatten();
    flyout.set_volume(volume.map(|level| (level.volume, level.muted)));
    flyout.set_usage(flyout::shows("screentime", &installed, hidden).then(|| {
        let today = crate::screen_time::today();
        let log = crate::screen_time::shown(&settings.screen_time.skip);
        let apps: Vec<(String, u32)> = log
            .rows(today)
            .into_iter()
            .map(|row| (row.name, row.secs))
            .collect();
        flyout::usage_line(log.total(today), &apps)
    }));
}

fn place_flyout(flyout: &FlyoutUi, tray: &Tray) {
    let window = flyout.window();
    let scale = window.scale_factor();
    let size = (
        (360.0 * scale).round() as i32,
        (flyout.wanted_height() * scale).round() as i32,
    );
    let rect = |r: zeta_win::RECT| Rect {
        left: r.left,
        top: r.top,
        right: r.right,
        bottom: r.bottom,
    };
    let icon = fluent::tray_icon_rect(tray).map(rect);
    let margin = (12.0 * scale).round() as i32;
    let (x, y) = flyout::flyout_origin(icon, rect(fluent::work_area()), size, margin);
    window.set_position(slint::PhysicalPosition::new(x, y));
}

pub(crate) fn is_dark(appearance: Appearance) -> bool {
    match appearance {
        Appearance::System => fluent::system_dark(),
        Appearance::Light => false,
        Appearance::Dark => true,
    }
}

fn hwnd_of(window: &slint::Window) -> Option<zeta_win::HWND> {
    use zeta_ui::slint::winit_030::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    window
        .with_winit_window(|window| match window.window_handle().ok()?.as_raw() {
            RawWindowHandle::Win32(handle) => Some(zeta_win::HWND(handle.hwnd.get() as *mut _)),
            _ => None,
        })
        .flatten()
}

fn apply_look(ui: &SettingsUi, last: &RefCell<Option<Look>>, appearance: Appearance, force: bool) {
    let Some(hwnd) = hwnd_of(ui.window()) else {
        return;
    };
    let look = Look {
        backdrop: fluent::backdrop_for(
            Material::Window,
            zeta_win::windows_build_number(),
            fluent::transparency_enabled(),
            fluent::high_contrast(),
        ),
        dark: is_dark(appearance),
    };
    if !force && *last.borrow() == Some(look) {
        return;
    }
    zeta_win::app_icon::apply(hwnd);
    let applied = fluent::apply_backdrop(hwnd, look.backdrop, look.dark);
    if let Err(err) = &applied {
        elog!("window backdrop failed: {err}");
    }
    ui.set_backdrop(applied.is_ok() && look.backdrop != Backdrop::Opaque);
    ui.set_dark(look.dark);
    *last.borrow_mut() = Some(look);
}

fn restore_placement(ui: &SettingsUi, runtime: &Runtime) {
    let placement = &runtime.settings().window;
    if let (Some(width), Some(height)) = (placement.width, placement.height)
        && width > 0
        && height > 0
    {
        ui.window()
            .set_size(slint::PhysicalSize::new(width as u32, height as u32));
    }
    // Checked against a point inside the title bar, so the window can be grabbed.
    if let (Some(x), Some(y)) = (placement.x, placement.y)
        && fluent::on_screen(x + 60, y + 16)
    {
        ui.window().set_position(slint::PhysicalPosition::new(x, y));
    }
}

fn save_placement(ui: &SettingsUi, runtime: &RefCell<Runtime>) {
    let (position, size) = (ui.window().position(), ui.window().size());
    let wanted = zeta_settings::WindowSettings {
        x: Some(position.x),
        y: Some(position.y),
        width: Some(size.width as i32),
        height: Some(size.height as i32),
    };
    if runtime.borrow().settings().window != wanted {
        runtime
            .borrow_mut()
            .update(|settings| settings.window = wanted);
    }
}
