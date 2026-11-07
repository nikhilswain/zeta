// SPDX-License-Identifier: GPL-3.0-or-later
//! Owns the settings window inside the tray process: created on first use,
//! hidden (not destroyed) on close, Mica re-applied when the theme changes.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use zeta_core::{Feature, IMPLEMENTED};
use zeta_ui::nav::Page;
use zeta_ui::slint;
use zeta_ui::slint::winit_030::WinitWindowAccessor;
use zeta_ui::window::SettingsUi;
use zeta_win::fluent::{self, Backdrop, Material};

use crate::runtime::Runtime;

/// What the backdrop was last applied for; a change means re-apply.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Look {
    backdrop: Backdrop,
    dark: bool,
}

pub struct UiHost {
    runtime: Rc<RefCell<Runtime>>,
    ui: Option<Rc<SettingsUi>>,
    look: Rc<RefCell<Option<Look>>>,
}

impl UiHost {
    pub fn new(runtime: Rc<RefCell<Runtime>>) -> Self {
        Self {
            runtime,
            ui: None,
            look: Rc::default(),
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
        ui.set_installed(&installed(&self.runtime.borrow()));
        ui.set_animations(fluent::animations_enabled());
        let page = page.and_then(Page::from_key).unwrap_or(Page::Home);
        ui.show(page);
        ui.window().with_winit_window(|window| {
            window.set_minimized(false);
            window.focus_window();
        });

        // The native window exists only once the event loop has run it.
        let (weak, look) = (Rc::downgrade(&ui), self.look.clone());
        slint::Timer::single_shot(Duration::ZERO, move || {
            if let Some(ui) = weak.upgrade() {
                apply_look(&ui, &look, true);
            }
        });
    }

    /// Called on the 2 s tray tick: follow theme and feature changes.
    pub fn tick(&mut self) {
        let Some(ui) = &self.ui else { return };
        if !ui.window().is_visible() {
            return;
        }
        ui.set_installed(&installed(&self.runtime.borrow()));
        apply_look(ui, &self.look, false);
    }

    fn create(&mut self) -> Option<Rc<SettingsUi>> {
        let ui = match SettingsUi::new() {
            Ok(ui) => Rc::new(ui),
            Err(err) => {
                elog!("settings window failed: {err}");
                return None;
            }
        };
        restore_placement(&ui, &self.runtime.borrow());

        let (weak, runtime) = (Rc::downgrade(&ui), self.runtime.clone());
        ui.window().on_close_requested(move || {
            if let Some(ui) = weak.upgrade() {
                save_placement(&ui, &runtime);
            }
            slint::CloseRequestResponse::HideWindow
        });
        self.ui = Some(ui.clone());
        Some(ui)
    }
}

fn installed(runtime: &Runtime) -> Vec<Feature> {
    IMPLEMENTED
        .into_iter()
        .filter(|f| runtime.settings().is_installed(*f))
        .collect()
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

fn apply_look(ui: &SettingsUi, last: &RefCell<Option<Look>>, force: bool) {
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
        dark: fluent::system_dark(),
    };
    if !force && *last.borrow() == Some(look) {
        return;
    }
    let applied = fluent::apply_backdrop(hwnd, look.backdrop, look.dark);
    if let Err(err) = &applied {
        elog!("window backdrop failed: {err}");
    }
    ui.set_backdrop(applied.is_ok() && look.backdrop != Backdrop::Opaque);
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
