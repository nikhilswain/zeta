// SPDX-License-Identifier: GPL-3.0-or-later
//! What the command bar shows before anything is typed: the user's pins
//! (apps, files, folders and sites) and a few of Zeta's tools.

use std::path::Path;

use zeta_core::Feature;
use zeta_settings::Settings;
use zeta_ui::slint::winit_030::WinitWindowAccessor;
use zeta_ui::slint::{self, Image, Rgba8Pixel, SharedPixelBuffer};

/// One of Zeta's own tools, done by the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    ColorPicker,
    NewNote,
    Capture,
    /// A settings page by key ("home" for the start page).
    Settings(&'static str),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// A path or an http(s) address.
    Open(String),
    Tool(Tool),
}

#[derive(Debug, Clone)]
pub struct Entry {
    pub name: String,
    pub detail: String,
    pub target: Target,
}

/// The pins, then the tools the installed features offer.
pub fn entries(settings: &Settings) -> Vec<Entry> {
    let mut list: Vec<Entry> = settings
        .launcher
        .pins
        .iter()
        .map(|pin| {
            let missing =
                !zeta_ui::launcher::is_link(&pin.target) && !Path::new(&pin.target).exists();
            Entry {
                name: pin.name.clone(),
                detail: if missing {
                    "Not found".into()
                } else {
                    String::new()
                },
                target: Target::Open(pin.target.clone()),
            }
        })
        .collect();
    let tool = |name: &str, tool: Tool| Entry {
        name: name.into(),
        detail: "Zeta".into(),
        target: Target::Tool(tool),
    };
    if settings.is_installed(Feature::ColorPicker) {
        list.push(tool("Color picker", Tool::ColorPicker));
    }
    if settings.is_installed(Feature::Scratchpad) && settings.is_installed(Feature::Notch) {
        list.push(tool("New note", Tool::NewNote));
        list.push(tool("Add a task", Tool::Capture));
    }
    if settings.is_installed(Feature::ClipboardHistory) {
        list.push(tool("Clipboard history", Tool::Settings("clipboard")));
    }
    list.push(tool("Zeta settings", Tool::Settings("home")));
    list
}

pub(crate) fn glyph(entry: &Entry) -> &'static str {
    match &entry.target {
        Target::Open(t) if zeta_ui::launcher::is_link(t) => "\u{E774}",
        Target::Open(t) if Path::new(t).is_dir() => "\u{E8B7}",
        Target::Open(_) => "\u{E8A5}",
        Target::Tool(Tool::ColorPicker) => "\u{E790}",
        Target::Tool(Tool::NewNote) => "\u{E70B}",
        Target::Tool(Tool::Capture) => "\u{E710}",
        Target::Tool(Tool::Settings("clipboard")) => "\u{E77F}",
        Target::Tool(Tool::Settings(_)) => "\u{E713}",
    }
}

pub(crate) fn icon_of(entry: &Entry) -> Option<Image> {
    let Target::Open(target) = &entry.target else {
        return None;
    };
    if zeta_ui::launcher::is_link(target) || !Path::new(target).exists() {
        return None;
    }
    let icon = zeta_win::icons::file_icon(Path::new(&target.replace('/', "\\")))?;
    let buffer =
        SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(&icon.rgba, icon.width, icon.height);
    Some(Image::from_rgba8(buffer))
}

/// Open a pin with its app, or report why not.
pub fn open(target: &str) {
    let opened = if zeta_ui::launcher::is_link(target) {
        zeta_win::fluent::open_link(target)
    } else {
        zeta_win::fluent::open_path(Path::new(target))
    };
    if let Err(err) = opened {
        elog!("launcher: cannot open a pin: {err}");
    }
}

pub(crate) fn hwnd_of(window: &slint::Window) -> Option<zeta_win::HWND> {
    use zeta_ui::slint::winit_030::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    window
        .with_winit_window(|window| match window.window_handle().ok()?.as_raw() {
            RawWindowHandle::Win32(handle) => Some(zeta_win::HWND(handle.hwnd.get() as *mut _)),
            _ => None,
        })
        .flatten()
}
