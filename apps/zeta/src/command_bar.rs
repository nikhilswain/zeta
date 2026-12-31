// SPDX-License-Identifier: GPL-3.0-or-later
//! The command bar: one box for the apps in Start, pins, Zeta's tools and
//! pages, sums, unit conversions, emoji and a web search.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};

use zeta_core::Feature;
use zeta_settings::Settings;
use zeta_ui::slint::winit_030::{EventResult, WinitWindowAccessor, winit::event::WindowEvent};
use zeta_ui::slint::{self, ComponentHandle, Image, Rgba8Pixel, SharedPixelBuffer, VecModel};
use zeta_ui::{BarItemData, CommandBar};
use zeta_win::open_windows::OpenWindow;
use zeta_win::start_apps::StartApp;

use crate::launcher::{self, Target, Tool};

mod picker;
use picker::window_choice;

const MAX_ROWS: usize = 40;
const MAX_EMOJI: usize = 60;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Act {
    /// A pin or one of Zeta's tools.
    Launch(Target),
    /// An app from Start, by its shell id.
    App(String),
    /// Bring an open window forward, by its handle.
    Window(isize),
    Copy(String),
    /// Paste into the window the bar was opened over; Ctrl+Enter copies.
    Paste(String),
    Web(String),
    Path(String),
}

#[derive(Clone)]
enum Look {
    Glyph,
    Image(Image),
    /// An icon in the cache, by app id or program path.
    Cached(String),
}

#[derive(Clone)]
struct Choice {
    title: String,
    detail: String,
    glyph: &'static str,
    emoji: bool,
    look: Look,
    act: Act,
}

/// What a result row shows; the bar fills in icons and labels.
fn choice(
    title: impl Into<String>,
    detail: impl Into<String>,
    glyph: &'static str,
    act: Act,
) -> Choice {
    Choice {
        title: title.into(),
        detail: detail.into(),
        glyph,
        emoji: false,
        look: Look::Glyph,
        act,
    }
}

/// Pins and tools first (shown before anything is typed), then pages.
struct Base {
    pinned: Vec<Choice>,
    pages: Vec<Choice>,
}

fn base(settings: &Settings) -> Base {
    let entries = launcher::entries(settings);
    let pinned: Vec<Choice> = entries
        .iter()
        .map(|entry| {
            let detail = if entry.detail.is_empty() {
                "Pinned"
            } else {
                entry.detail.as_str()
            };
            let mut c = choice(
                &entry.name,
                detail,
                launcher::glyph(entry),
                Act::Launch(entry.target.clone()),
            );
            if let Some(icon) = launcher::icon_of(entry) {
                c.look = Look::Image(icon);
            }
            c
        })
        .collect();
    let mut pages: Vec<Choice> = Vec::new();
    for feature in Feature::ALL {
        let Some(page) = zeta_ui::nav::page_id(feature).filter(|_| settings.is_installed(feature))
        else {
            continue;
        };
        let target = Target::Tool(Tool::Settings(page.key()));
        let known = pinned
            .iter()
            .chain(&pages)
            .any(|c| c.act == Act::Launch(target.clone()));
        if !known {
            pages.push(choice(
                page.title(),
                "Zeta settings",
                "\u{E713}",
                Act::Launch(target),
            ));
        }
    }
    for (title, key) in [("Features", "features"), ("General settings", "general")] {
        pages.push(choice(
            title,
            "Zeta settings",
            "\u{E713}",
            Act::Launch(Target::Tool(Tool::Settings(key))),
        ));
    }
    Base { pinned, pages }
}

fn title_case(name: &str) -> String {
    let mut chars = name.chars();
    chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// Shown under the pins before anything is typed.
const IDLE_WINDOWS: usize = 8;

/// Recognise a drive path without probing the disk while the user types.
/// Explorer's Copy as path adds quotes. Also accept e/folder/file.
fn drive_path(query: &str) -> Option<String> {
    let path = query.trim().trim_matches('"').replace('/', "\\");
    let bytes = path.as_bytes();
    if !bytes.first()?.is_ascii_alphabetic() {
        return None;
    }
    let tail = path[1..].strip_prefix(':').unwrap_or(&path[1..]);
    if !tail.starts_with('\\') || tail.contains(['"', ':', '\0', '\n', '\r']) {
        return None;
    }
    Some(format!("{}:{tail}", &path[..1]))
}

fn results(query: &str, base: &Base, apps: &[StartApp], windows: &[OpenWindow]) -> Vec<Choice> {
    let query = query.trim();
    if let Some(path) = drive_path(query) {
        return vec![choice(
            &path,
            "Open file or folder",
            "\u{E8B7}",
            Act::Path(path.clone()),
        )];
    }
    if let Some(rest) = query.strip_prefix(':') {
        return zeta_command::emoji::search(rest, MAX_EMOJI)
            .into_iter()
            .map(|found| Choice {
                emoji: true,
                ..choice(
                    title_case(found.name),
                    "",
                    found.emoji,
                    Act::Paste(found.emoji.into()),
                )
            })
            .collect();
    }
    let mut out = Vec::new();
    if let Some(answer) = zeta_command::answer(query) {
        out.push(choice(
            answer.shown,
            answer.kind,
            "\u{E8EF}",
            Act::Copy(answer.value),
        ));
    }
    if query.is_empty() {
        let (pins, tools): (Vec<&Choice>, Vec<&Choice>) = base
            .pinned
            .iter()
            .partition(|c| matches!(c.act, Act::Launch(Target::Open(_))));
        out.extend(pins.into_iter().cloned());
        out.extend(windows.iter().take(IDLE_WINDOWS).map(window_choice));
        out.extend(tools.into_iter().cloned());
        return out;
    }
    // Pins, open windows, apps, then Zeta's own tools and pages: among
    // equally good matches, what the person is using comes first.
    let (pins, tools): (Vec<&Choice>, Vec<&Choice>) = base
        .pinned
        .iter()
        .partition(|c| matches!(c.act, Act::Launch(Target::Open(_))));
    let mut pool: Vec<Choice> = pins.into_iter().cloned().collect();
    pool.extend(windows.iter().map(window_choice));
    pool.extend(apps.iter().map(|app| Choice {
        look: Look::Cached(app.id.clone()),
        ..choice(&app.name, "App", "\u{E737}", Act::App(app.id.clone()))
    }));
    pool.extend(tools.into_iter().chain(&base.pages).cloned());
    // Two letters match too much spread out; ask for them together.
    let lower = query.to_lowercase();
    let short = lower.chars().count() < 3;
    let names: Vec<&str> = pool.iter().map(|c| c.title.as_str()).collect();
    for i in zeta_ui::launcher::rank(query, &names)
        .into_iter()
        .filter(|&i| !short || names[i].to_lowercase().contains(&lower))
        .take(MAX_ROWS)
    {
        out.push(pool[i].clone());
    }
    out.push(choice(
        format!("Search the web for \u{201c}{query}\u{201d}"),
        "Google",
        "\u{E774}",
        Act::Web(zeta_command::web_search(query)),
    ));
    out
}

fn action_label(act: &Act) -> &'static str {
    match act {
        Act::Launch(_) | Act::App(_) | Act::Path(_) => "Open",
        Act::Window(_) => "Switch",
        Act::Copy(_) => "Copy",
        Act::Paste(_) => "Paste",
        Act::Web(_) => "Search",
    }
}

thread_local! {
    /// The apps in Start, from the last time the bar opened.
    static APPS: RefCell<Vec<StartApp>> = const { RefCell::new(Vec::new()) };
    static ICONS: RefCell<HashMap<String, Image>> = RefCell::new(HashMap::new());
    static BAR: RefCell<Option<Bar>> = const { RefCell::new(None) };
}

struct Bar {
    window: CommandBar,
    model: Rc<VecModel<BarItemData>>,
    base: Base,
    windows: Vec<OpenWindow>,
    shown: Vec<Choice>,
    came_from: Option<zeta_win::HWND>,
    act: Rc<dyn Fn(Act)>,
}

fn row(c: &Choice) -> BarItemData {
    let icon = match &c.look {
        Look::Glyph => None,
        Look::Image(image) => Some(image.clone()),
        Look::Cached(key) => ICONS.with(|icons| icons.borrow().get(key).cloned()),
    };
    BarItemData {
        title: c.title.as_str().into(),
        detail: c.detail.as_str().into(),
        glyph: c.glyph.into(),
        has_icon: icon.is_some(),
        icon: icon.unwrap_or_default(),
        emoji: c.emoji,
        action: action_label(&c.act).into(),
    }
}

/// Search again for what is typed; `keep` holds the selection (new icons or
/// a fresh app list), otherwise the best match is selected.
fn refresh(keep: bool) {
    BAR.with(|bar| {
        let mut bar = bar.borrow_mut();
        let Some(bar) = bar.as_mut() else { return };
        if !keep {
            bar.window.set_problem("".into());
        }
        let query = bar.window.get_query();
        bar.shown = if bar.window.get_windows_only() {
            picker::matches(
                &query,
                &bar.windows,
                bar.came_from.map(|hwnd| hwnd.0 as isize),
            )
        } else {
            APPS.with(|apps| results(&query, &bar.base, &apps.borrow(), &bar.windows))
        };
        bar.model
            .set_vec(bar.shown.iter().map(row).collect::<Vec<_>>());
        let last = bar.shown.len().saturating_sub(1) as i32;
        let selected = if keep {
            bar.window.get_selected().min(last)
        } else {
            0
        };
        bar.window.set_selected(selected);
    });
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Then {
    /// Something else opens and takes the keyboard.
    Nothing,
    /// Hand the keyboard back to the window the bar opened over.
    GoBack,
    /// Hand it back and press Ctrl+V there.
    Paste,
}

fn close(then: Then) {
    slint::Timer::single_shot(Duration::ZERO, move || {
        let Some(bar) = BAR.with(|b| b.borrow_mut().take()) else {
            return;
        };
        let _ = bar.window.hide();
        let Some(hwnd) = bar.came_from.filter(|_| then != Then::Nothing) else {
            return;
        };
        zeta_win::fluent::bring_forward(hwnd);
        if then == Then::Paste {
            let work = || {
                std::thread::sleep(Duration::from_millis(120));
                if !zeta_win::paste::paste_now() {
                    elog!("command bar: keys still held, not pasted");
                }
            };
            if let Err(err) = std::thread::Builder::new()
                .name("zeta-bar-paste".into())
                .spawn(work)
            {
                elog!("command bar: cannot paste: {err}");
            }
        }
    });
}

fn activate(index: i32, ctrl: bool) {
    let picked = BAR.with(|bar| {
        let bar = bar.borrow();
        let bar = bar.as_ref()?;
        let c = usize::try_from(index).ok().and_then(|i| bar.shown.get(i))?;
        Some((c.act.clone(), bar.act.clone()))
    });
    let Some((act, run)) = picked else { return };
    let act = match act {
        Act::Paste(text) if ctrl => Act::Copy(text),
        other => other,
    };
    if let Act::Path(path) = &act {
        let file = Path::new(path);
        let problem = if !file.is_file() && !file.is_dir() {
            Some("Can't find this file or folder. Check the path.")
        } else if zeta_win::fluent::open_path(file).is_err() {
            Some("Windows couldn't open this path. Check its permissions or default app.")
        } else {
            None
        };
        if let Some(reason) = problem {
            BAR.with(|b| {
                if let Some(bar) = b.borrow().as_ref() {
                    bar.window.set_problem(reason.into());
                }
            });
        } else {
            close(Then::Nothing);
        }
        return;
    }
    close(match act {
        Act::Copy(_) => Then::GoBack,
        Act::Paste(_) => Then::Paste,
        _ => Then::Nothing,
    });
    run(act);
}

/// What the real bar does with a pick.
fn perform(act: Act, launch: &Rc<dyn Fn(Target)>) {
    let done = match &act {
        Act::Launch(target) => {
            launch(target.clone());
            Ok(())
        }
        Act::App(id) => zeta_win::start_apps::launch(id),
        Act::Window(handle) => zeta_win::open_windows::activate(*handle),
        Act::Copy(text) | Act::Paste(text) => zeta_win::clipboard::write_text(text),
        Act::Path(_) => unreachable!("paths report errors in the bar"),
        Act::Web(url) => zeta_win::fluent::open_link(url),
    };
    if let Err(err) = done {
        elog!("command bar: {act:?}: {err}");
    }
}

/// Icons for the windows' programs not seen yet; quick enough to do here.
fn window_icons(windows: &[OpenWindow]) {
    ICONS.with(|icons| {
        let mut icons = icons.borrow_mut();
        for path in windows.iter().filter_map(|w| w.path.as_ref()) {
            if icons.contains_key(path) {
                continue;
            }
            if let Some(icon) = zeta_win::icons::file_icon(Path::new(path)) {
                let pixels = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
                    &icon.rgba,
                    icon.width,
                    icon.height,
                );
                icons.insert(path.clone(), Image::from_rgba8(pixels));
            }
        }
    });
}

pub fn available(settings: &Settings) -> bool {
    settings.is_installed(Feature::CommandBar) || settings.is_installed(Feature::WindowPicker)
}

fn build(
    settings: &Settings,
    windows: Vec<OpenWindow>,
    dark: bool,
    act: Rc<dyn Fn(Act)>,
) -> Result<(), slint::PlatformError> {
    let window = CommandBar::new()?;
    let apps = settings.is_installed(Feature::CommandBar);
    window.set_can_switch(apps && settings.is_installed(Feature::WindowPicker));
    window.set_windows_only(!apps);
    let base = if apps {
        base(settings)
    } else {
        Base {
            pinned: vec![],
            pages: vec![],
        }
    };
    window.set_dark(dark);
    let model = Rc::new(VecModel::<BarItemData>::default());
    window.set_items(model.clone().into());
    window.on_searched(|_| refresh(false));
    window.on_activate(activate);
    window.on_dismiss(|| close(Then::GoBack));
    BAR.with(|b| {
        *b.borrow_mut() = Some(Bar {
            window,
            model,
            base,
            windows,
            shown: Vec::new(),
            came_from: None,
            act,
        })
    });
    refresh(false);
    Ok(())
}

/// Read Start's apps, then the icons not seen yet, off the UI thread.
fn load_apps() {
    let known: Vec<String> = ICONS.with(|icons| icons.borrow().keys().cloned().collect());
    let work = move || {
        let apps = match zeta_win::start_apps::list() {
            Ok(apps) => apps,
            Err(err) => {
                elog!("command bar: cannot list apps: {err}");
                return;
            }
        };
        let ids: Vec<String> = apps
            .iter()
            .map(|a| a.id.clone())
            .filter(|id| !known.contains(id))
            .collect();
        let _ = slint::invoke_from_event_loop(move || {
            APPS.with(|a| *a.borrow_mut() = apps);
            refresh(true);
        });
        let mut batch = Vec::new();
        let mut last = Instant::now();
        let count = ids.len();
        for (i, id) in ids.into_iter().enumerate() {
            if let Some(icon) = zeta_win::start_apps::icon(&id, 32) {
                batch.push((id, icon));
            }
            if last.elapsed() >= Duration::from_millis(150) || i + 1 == count {
                last = Instant::now();
                let ready = std::mem::take(&mut batch);
                let _ = slint::invoke_from_event_loop(move || {
                    ICONS.with(|icons| {
                        let mut icons = icons.borrow_mut();
                        for (id, icon) in ready {
                            let pixels = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
                                &icon.rgba,
                                icon.width,
                                icon.height,
                            );
                            icons.insert(id, Image::from_rgba8(pixels));
                        }
                    });
                    refresh(true);
                });
            }
        }
    };
    if let Err(err) = std::thread::Builder::new()
        .name("zeta-bar-apps".into())
        .spawn(work)
    {
        elog!("command bar: cannot read apps: {err}");
    }
}

/// Show the bar, or close it when it is already open.
pub fn toggle(settings: &Settings, dark: bool, launch: Rc<dyn Fn(Target)>) {
    if BAR.with(|b| b.borrow().is_some()) {
        close(Then::GoBack);
        return;
    }
    let came_from = zeta_win::fluent::foreground_window();
    let act: Rc<dyn Fn(Act)> = Rc::new(move |act| perform(act, &launch));
    let windows = if settings.is_installed(Feature::WindowPicker) {
        zeta_win::open_windows::list()
    } else {
        Vec::new()
    };
    window_icons(&windows);
    if let Err(err) = build(settings, windows, dark, act) {
        elog!("command bar: {err}");
        return;
    }
    if settings.is_installed(Feature::CommandBar) {
        load_apps();
    }
    BAR.with(|bar| {
        let mut bar = bar.borrow_mut();
        let Some(bar) = bar.as_mut() else { return };
        bar.came_from = came_from;
        let window = &bar.window;
        let (cx, cy) = zeta_win::island::cursor();
        if let Some(monitor) = zeta_win::island::monitor_at(cx, cy) {
            let work = monitor.work;
            let scale = window.window().scale_factor();
            let (w, h) = ((640.0 * scale) as i32, (344.0 * scale) as i32);
            let x = work.left + (work.right - work.left - w) / 2;
            let y = work.top + (work.bottom - work.top - h) / 4;
            window
                .window()
                .set_position(slint::PhysicalPosition::new(x, y));
        }
        let armed = Rc::new(Cell::new(false));
        let focus = armed.clone();
        window.window().on_winit_window_event(move |w, event| {
            match event {
                WindowEvent::Focused(true) => focus.set(true),
                WindowEvent::Focused(false) if focus.get() && w.is_visible() => {
                    close(Then::Nothing)
                }
                _ => {}
            }
            EventResult::Propagate
        });
        if let Err(err) = window.show() {
            elog!("command bar: cannot show: {err}");
            close(Then::Nothing);
            return;
        }
        // The HWND can be unavailable until winit processes show().
        let weak = window.as_weak();
        slint::Timer::single_shot(Duration::ZERO, move || {
            let Some(window) = weak.upgrade() else { return };
            let Some(hwnd) = launcher::hwnd_of(window.window()) else {
                return;
            };
            use zeta_win::fluent;
            fluent::transient(hwnd, true);
            fluent::make_popup(hwnd);
            let material = fluent::backdrop_for(
                fluent::Material::Flyout,
                zeta_win::windows_build_number(),
                fluent::transparency_enabled(),
                fluent::high_contrast(),
            );
            let applied = fluent::apply_backdrop(hwnd, material, dark).is_ok();
            window.set_backdrop(applied && material != fluent::Backdrop::Opaque);
            fluent::bring_forward(hwnd);
            armed.set(true);
            window.window().request_redraw();
        });
    });
}

/// `zeta --command-bar-smoke`: the bar with sample apps, off-screen and
/// without focus; saves PNGs of a sum, emoji and an app search, checks
/// typing, arrows and Enter, then photographs its settings page with sample
/// pins. Opens and copies nothing.
pub fn smoke(data_root: &Path) -> i32 {
    use slint::platform::{Key, WindowEvent};
    let selected = slint::BackendSelector::new()
        .backend_name("winit".into())
        .with_winit_window_attributes_hook(|attributes| attributes.with_active(false))
        .select();
    if let Err(err) = selected {
        elog!("command-bar-smoke: no winit backend: {err}");
        return 1;
    }
    let app = |name: &str| StartApp {
        name: name.into(),
        id: format!("Sample.{name}"),
    };
    APPS.with(|a| {
        *a.borrow_mut() = ["Terminal", "Visual Studio Code", "Task Manager", "Telegram"]
            .map(app)
            .to_vec()
    });
    let mut settings = Settings::default();
    settings.launcher.pins = vec![zeta_settings::Pin {
        name: "Data folder".into(),
        target: data_root.display().to_string(),
    }];
    let log = Rc::new(RefCell::new(Vec::<String>::new()));
    let l = log.clone();
    let act: Rc<dyn Fn(Act)> = Rc::new(move |act| l.borrow_mut().push(format!("{act:?}")));
    let window = |handle: isize, title: &str| OpenWindow {
        handle,
        title: title.into(),
        pid: 1,
        display: Some(handle as usize),
        path: None,
    };
    let windows = vec![
        window(
            1,
            "zeta \u{2013} command_bar.rs \u{2013} Visual Studio Code",
        ),
        window(2, "Pull requests \u{b7} GitHub \u{2014} Mozilla Firefox"),
    ];
    if let Err(err) = build(&settings, windows, false, act) {
        elog!("command-bar-smoke: {err}");
        return 1;
    }
    let Some(window) = BAR.with(|b| b.borrow().as_ref().map(|bar| bar.window.clone_strong()))
    else {
        return 1;
    };
    window.set_backdrop(false);
    window
        .window()
        .set_position(slint::PhysicalPosition::new(-4000, -4000));
    if let Err(err) = window.show() {
        elog!("command-bar-smoke: cannot show: {err}");
        return 1;
    }
    let dir = data_root.join("ui-smoke");
    if let Err(err) = std::fs::create_dir_all(&dir) {
        elog!("command-bar-smoke: cannot create output directory: {err}");
        return 1;
    }
    let root = data_root.to_path_buf();
    let failed = Rc::new(Cell::new(false));
    let weak = window.as_weak();
    let steps: Vec<(&str, &str)> = vec![
        ("bar-empty", ""),
        ("bar-sum", "12 * (3 + 4)"),
        ("bar-emoji", ":heart"),
        ("bar-apps", "te"),
        ("bar-windows", "rs"),
        ("bar-picker", "display 1"),
    ];
    let step = Rc::new(Cell::new(0usize));
    let timer = Rc::new(slint::Timer::default());
    let (f, t) = (failed.clone(), timer.clone());
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(400),
        move || {
            let Some(window) = weak.upgrade() else { return };
            let w = window.window();
            let key = |text: slint::SharedString| {
                w.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
                w.dispatch_event(WindowEvent::KeyReleased { text });
            };
            let type_text = |text: &str| {
                window.set_query("".into());
                text.chars().for_each(|c| key(c.to_string().into()));
            };
            let i = step.get();
            step.set(i + 1);
            if i > 0 {
                let path = dir.join(format!("{}.png", steps[i - 1].0));
                let saved = w
                    .take_snapshot()
                    .map_err(|err| err.to_string())
                    .and_then(|shot| crate::save_png(&path, &shot));
                match saved {
                    Ok(()) => out!("command-bar-smoke: {}", path.display()),
                    Err(err) => {
                        elog!("command-bar-smoke: {err}");
                        f.set(true);
                    }
                }
            }
            let switch_scope = || {
                w.dispatch_event(WindowEvent::KeyPressed {
                    text: Key::Control.into(),
                });
                key(Key::Tab.into());
                w.dispatch_event(WindowEvent::KeyReleased {
                    text: Key::Control.into(),
                });
            };
            if let Some(&(name, text)) = steps.get(i) {
                if name == "bar-picker" {
                    switch_scope();
                }
                type_text(text);
                return;
            }
            t.stop();
            let filtered = BAR.with(|slot| {
                slot.borrow()
                    .as_ref()
                    .is_some_and(|bar| bar.shown.len() == 1 && bar.shown[0].act == Act::Window(1))
            });
            if !window.get_windows_only() || !filtered {
                elog!("command-bar-check display filter: wrong result");
                f.set(true);
            } else {
                out!("command-bar-check display filter: ok");
            }
            switch_scope();
            // A missing path stays in the bar with a local error.
            let missing = root.join("missing-example-file.txt");
            if !missing.exists() {
                type_text(&missing.to_string_lossy());
                key(Key::Return.into());
                if window.get_problem().is_empty() {
                    elog!("command-bar-check missing path: no message");
                    f.set(true);
                } else {
                    out!("command-bar-check missing path: ok");
                }
            }
            // Enter copies a sum's answer and pastes an emoji. Closing waits for
            // the event loop, so both land before the bar goes.
            type_text("12*3");
            key(Key::Return.into());
            type_text(":fire");
            key(Key::Return.into());
            // A window by part of its title.
            type_text("github");
            key(Key::Return.into());
            switch_scope();
            type_text("display 1");
            key(Key::Return.into());
            let want = vec![
                format!("{:?}", Act::Copy("36".into())),
                format!("{:?}", Act::Paste("\u{1f525}".into())),
                format!("{:?}", Act::Window(2)),
                format!("{:?}", Act::Window(1)),
            ];
            let (f, log) = (f.clone(), log.clone());
            let (dir, root) = (dir.clone(), root.clone());
            slint::Timer::single_shot(Duration::from_millis(100), move || {
                let seen = log.borrow().clone();
                if seen == want {
                    out!("command-bar-check type-enter: ok");
                } else {
                    elog!("command-bar-check type-enter: wanted {want:?}, saw {seen:?}");
                    f.set(true);
                }
                smoke_page(&dir, &root, f);
            });
        },
    );
    // Hiding the bar must not end the run before the checks.
    if let Err(err) = slint::run_event_loop_until_quit() {
        elog!("command-bar-smoke: {err}");
        return 1;
    }
    drop(timer);
    i32::from(failed.get())
}

/// The Command bar's settings page with sample pins (one missing), as a PNG;
/// then Website opens the form and Esc closes it.
fn smoke_page(dir: &Path, data_root: &Path, failed: Rc<Cell<bool>>) {
    use zeta_ui::nav::{Page, PageId};
    let ui = match zeta_ui::window::SettingsUi::new() {
        Ok(ui) => ui,
        Err(err) => {
            elog!("command-bar-smoke: settings: {err}");
            failed.set(true);
            let _ = slint::quit_event_loop();
            return;
        }
    };
    ui.set_dark(false);
    ui.set_backdrop(false);
    ui.set_command_bar_key("Alt+Space", "");
    ui.set_pins(&[
        ("Data folder".into(), data_root.display().to_string(), false),
        ("Example".into(), "https://example.com".into(), false),
        ("Old report".into(), r"C:\nowhere\report.pdf".into(), true),
    ]);
    ui.window()
        .set_position(slint::PhysicalPosition::new(-4000, -4000));
    ui.show(Page::Feature(PageId::CommandBar));
    let dir = dir.to_path_buf();
    let snap = move |ui: &zeta_ui::window::SettingsUi, name: &str, failed: &Cell<bool>| {
        let path = dir.join(name);
        let saved = ui
            .window()
            .take_snapshot()
            .map_err(|err| err.to_string())
            .and_then(|shot| crate::save_png(&path, &shot));
        match saved {
            Ok(()) => out!("command-bar-smoke: {}", path.display()),
            Err(err) => {
                elog!("command-bar-smoke: {err}");
                failed.set(true);
            }
        }
    };
    slint::Timer::single_shot(Duration::from_millis(500), move || {
        use slint::platform::{Key, PointerEventButton, WindowEvent};
        snap(&ui, "bar-settings.png", &failed);
        // The Website button, at the pins card's right end.
        let w = ui.window();
        let at = slint::LogicalPosition::new(911.0, 210.0);
        let button = PointerEventButton::Left;
        w.dispatch_event(WindowEvent::PointerPressed {
            position: at,
            button,
        });
        w.dispatch_event(WindowEvent::PointerReleased {
            position: at,
            button,
        });
        slint::Timer::single_shot(Duration::from_millis(300), move || {
            let opened = ui.pin_form_open();
            snap(&ui, "bar-settings-site.png", &failed);
            let w = ui.window();
            for text in ["e", "x"] {
                w.dispatch_event(WindowEvent::KeyPressed { text: text.into() });
                w.dispatch_event(WindowEvent::KeyReleased { text: text.into() });
            }
            let esc: slint::SharedString = Key::Escape.into();
            w.dispatch_event(WindowEvent::KeyPressed { text: esc.clone() });
            w.dispatch_event(WindowEvent::KeyReleased { text: esc });
            let closed = !ui.pin_form_open();
            if opened && closed {
                out!("command-bar-check site-form-esc: ok");
            } else {
                elog!("command-bar-check site-form-esc: opened {opened}, closed {closed}");
                failed.set(true);
            }
            ui.hide();
            let _ = slint::quit_event_loop();
        });
    });
}

#[cfg(test)]
mod path_tests {
    use super::*;
    #[test]
    fn explorer_paths_are_never_web_queries() {
        for (query, expected) in [
            (r#""C:\Work files\report.pdf""#, r"C:\Work files\report.pdf"),
            ("D:/", "D:\\"),
            ("e/pdf.com", r"e:\pdf.com"),
            ("E:/資料/a.txt", r"E:\資料\a.txt"),
        ] {
            let choices = results(
                query,
                &Base {
                    pinned: vec![],
                    pages: vec![],
                },
                &[],
                &[],
            );
            assert_eq!(choices.len(), 1);
            assert_eq!(choices[0].act, Act::Path(expected.into()));
        }
        for query in [
            "https://site",
            "1/2",
            "C:foo",
            "cmd /c echo",
            ":smile",
            "東京",
            r"\\.\device",
        ] {
            assert!(drive_path(query).is_none());
        }
    }
}
