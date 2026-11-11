// SPDX-License-Identifier: GPL-3.0-or-later
//! The quick launcher: Ctrl+Alt+O shows pinned apps, files, folders and
//! sites with a few of Zeta's tools; type to narrow, Enter to open.

use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

use zeta_core::Feature;
use zeta_settings::Settings;
use zeta_ui::slint::winit_030::WinitWindowAccessor;
use zeta_ui::slint::{self, ComponentHandle, Image, Rgba8Pixel, SharedPixelBuffer, VecModel};
use zeta_ui::{LaunchItemData, Launcher};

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

struct Open {
    window: Launcher,
    _watch: slint::Timer,
}

thread_local! {
    static OPEN: RefCell<Option<Open>> = const { RefCell::new(None) };
}

fn close() {
    slint::Timer::single_shot(Duration::ZERO, || {
        if let Some(open) = OPEN.with(|o| o.borrow_mut().take()) {
            let _ = open.window.hide();
        }
    });
}

/// Show the launcher, or close it when it is already open.
pub fn toggle(settings: &Settings, dark: bool, act: Rc<dyn Fn(Target)>) {
    if OPEN.with(|o| o.borrow().is_some()) {
        close();
        return;
    }
    let window = match build(entries(settings), dark, act) {
        Ok(window) => window,
        Err(err) => {
            elog!("launcher: {err}");
            return;
        }
    };
    let (cx, cy) = zeta_win::island::cursor();
    if let Some(monitor) = zeta_win::island::monitor_at(cx, cy) {
        let work = monitor.work;
        let scale = window.window().scale_factor();
        let (w, h) = ((600.0 * scale) as i32, (432.0 * scale) as i32);
        let x = work.left + (work.right - work.left - w) / 2;
        let y = work.top + (work.bottom - work.top - h) / 4;
        window
            .window()
            .set_position(slint::PhysicalPosition::new(x, y));
    }
    if let Err(err) = window.show() {
        elog!("launcher: cannot show: {err}");
        return;
    }
    let hwnd = hwnd_of(window.window());
    if let Some(hwnd) = hwnd {
        zeta_win::fluent::make_popup(hwnd);
        let backdrop = zeta_win::fluent::backdrop_for(
            zeta_win::fluent::Material::Flyout,
            zeta_win::windows_build_number(),
            zeta_win::fluent::transparency_enabled(),
            zeta_win::fluent::high_contrast(),
        );
        let applied = zeta_win::fluent::apply_backdrop(hwnd, backdrop, dark).is_ok();
        window.set_backdrop(applied && backdrop != zeta_win::fluent::Backdrop::Opaque);
        zeta_win::fluent::bring_forward(hwnd);
    }
    // Close once another window takes the keyboard.
    let watch = slint::Timer::default();
    let seen = Cell::new(false);
    watch.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(150),
        move || {
            let Some(hwnd) = hwnd else { return };
            let front = zeta_win::fluent::foreground_window() == Some(hwnd);
            if front {
                seen.set(true);
            } else if seen.get() {
                close();
            }
        },
    );
    OPEN.with(|o| {
        *o.borrow_mut() = Some(Open {
            window,
            _watch: watch,
        })
    });
}

fn build(
    entries: Vec<Entry>,
    dark: bool,
    act: Rc<dyn Fn(Target)>,
) -> Result<Launcher, slint::PlatformError> {
    let window = Launcher::new()?;
    window.set_dark(dark);
    let rows: Vec<LaunchItemData> = entries
        .iter()
        .map(|entry| {
            let icon = icon_of(entry);
            LaunchItemData {
                name: entry.name.as_str().into(),
                detail: entry.detail.as_str().into(),
                has_icon: icon.is_some(),
                icon: icon.unwrap_or_default(),
                glyph: glyph(entry).into(),
            }
        })
        .collect();
    let model = Rc::new(VecModel::from(rows.clone()));
    window.set_items(model.clone().into());
    let shown = Rc::new(RefCell::new((0..entries.len()).collect::<Vec<usize>>()));

    let weak = window.as_weak();
    let names: Vec<String> = entries.iter().map(|e| e.name.clone()).collect();
    let s = shown.clone();
    window.on_searched(move |query| {
        let order = zeta_ui::launcher::rank(&query, &names);
        model.set_vec(order.iter().map(|&i| rows[i].clone()).collect::<Vec<_>>());
        *s.borrow_mut() = order;
        if let Some(window) = weak.upgrade() {
            window.set_selected(0);
        }
    });
    let s = shown;
    window.on_launch(move |index| {
        let picked = usize::try_from(index)
            .ok()
            .and_then(|i| s.borrow().get(i).copied())
            .map(|i| entries[i].target.clone());
        if let Some(target) = picked {
            close();
            act(target);
        }
    });
    window.on_dismiss(close);
    window.on_manage(|| {
        close();
        zeta_win::request_ui(Some("launcher"));
    });
    Ok(window)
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

/// `zeta --launcher-smoke`: the launcher with sample pins, off-screen and
/// without focus; saves a PNG and checks search, arrows and Enter. Opens
/// nothing.
pub fn smoke(data_root: &Path) -> i32 {
    use slint::platform::{Key, WindowEvent};
    let selected = slint::BackendSelector::new()
        .backend_name("winit".into())
        .with_winit_window_attributes_hook(|attributes| attributes.with_active(false))
        .select();
    if let Err(err) = selected {
        elog!("launcher-smoke: no winit backend: {err}");
        return 1;
    }
    let mut settings = Settings::default();
    let pin = |name: &str, target: String| zeta_settings::Pin {
        name: name.into(),
        target,
    };
    let exe = std::env::current_exe()
        .map(|p| p.display().to_string())
        .unwrap_or_default();
    settings.launcher.pins = vec![
        pin("Zeta", exe),
        pin("Data folder", data_root.display().to_string()),
        pin("Slint docs", "https://slint.dev/docs".into()),
        pin(
            "Old report",
            data_root.join("gone.docx").display().to_string(),
        ),
    ];
    let log = Rc::new(RefCell::new(Vec::<String>::new()));
    let l = log.clone();
    let act: Rc<dyn Fn(Target)> = Rc::new(move |target| l.borrow_mut().push(format!("{target:?}")));
    let window = match build(entries(&settings), false, act) {
        Ok(window) => window,
        Err(err) => {
            elog!("launcher-smoke: {err}");
            return 1;
        }
    };
    window.set_backdrop(false);
    window
        .window()
        .set_position(slint::PhysicalPosition::new(-4000, -4000));
    if let Err(err) = window.show() {
        elog!("launcher-smoke: cannot show: {err}");
        return 1;
    }
    let dir = data_root.join("ui-smoke");
    let failed = Rc::new(Cell::new(false));
    let f = failed.clone();
    let weak = window.as_weak();
    slint::Timer::single_shot(Duration::from_millis(400), move || {
        let Some(window) = weak.upgrade() else { return };
        let w = window.window();
        let key = |text: slint::SharedString| {
            w.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
            w.dispatch_event(WindowEvent::KeyReleased { text });
        };
        let path = dir.join("launcher.png");
        let saved = w
            .take_snapshot()
            .map_err(|err| err.to_string())
            .and_then(|shot| crate::save_png(&path, &shot));
        match saved {
            Ok(()) => out!("launcher-smoke: {}", path.display()),
            Err(err) => {
                elog!("launcher-smoke: {err}");
                f.set(true);
            }
        }
        // Arrows move the selection; Enter opens it.
        key(Key::RightArrow.into());
        key(Key::Return.into());
        // Typing searches; Enter opens the best match.
        "pick".chars().for_each(|c| key(c.to_string().into()));
        key(Key::Return.into());
        let want = [
            format!("{:?}", Target::Open(data_root_text(&dir))),
            format!("{:?}", Target::Tool(Tool::ColorPicker)),
        ];
        let f = f.clone();
        let log = log.clone();
        slint::Timer::single_shot(Duration::from_millis(100), move || {
            let seen = log.borrow().clone();
            if seen == want {
                out!("launcher-check arrows-search-enter: ok");
            } else {
                elog!("launcher-check arrows-search-enter: wanted {want:?}, saw {seen:?}");
                f.set(true);
            }
            let _ = slint::quit_event_loop();
        });
    });
    if let Err(err) = slint::run_event_loop() {
        elog!("launcher-smoke: {err}");
        return 1;
    }
    i32::from(failed.get())
}

fn data_root_text(ui_smoke: &Path) -> String {
    ui_smoke
        .parent()
        .map(|p| p.display().to_string())
        .unwrap_or_default()
}
