// SPDX-License-Identifier: GPL-3.0-or-later
//! Screen text capture: Ctrl+Alt+T freezes the monitor under the pointer; a
//! box dragged around text or a QR code copies what is in it. Nothing is
//! saved or sent: the copy of the screen lives only until the box is drawn.

use std::cell::RefCell;
use std::path::Path;
use std::sync::OnceLock;
use std::time::Duration;

use zeta_ui::slint::{self, ComponentHandle, Image, Rgba8Pixel, SharedPixelBuffer};
use zeta_ui::{GrabToast, TextGrab};
use zeta_win::screen::Shot;

/// A box narrower or shorter than this, in pixels, is a stray click.
const MIN_SIDE: usize = 6;
const TOAST_MS: u64 = 1800;
const PREVIEW_CHARS: usize = 60;

/// Part of the shot, in its pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Area {
    pub x: usize,
    pub y: usize,
    pub w: usize,
    pub h: usize,
}

/// A box in logical pixels as the shot's pixels, kept inside it; `None` for
/// a stray click.
pub(crate) fn area(
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    scale: f32,
    width: usize,
    height: usize,
) -> Option<Area> {
    let px = |v: f32| (v * scale).round().max(0.0) as usize;
    let (x0, y0) = (px(x).min(width), px(y).min(height));
    let (x1, y1) = (px(x + w).min(width), px(y + h).min(height));
    let area = Area {
        x: x0,
        y: y0,
        w: x1.saturating_sub(x0),
        h: y1.saturating_sub(y0),
    };
    (area.w >= MIN_SIDE && area.h >= MIN_SIDE).then_some(area)
}

/// That part of top-down BGRA rows `width` pixels wide.
pub(crate) fn crop(bgra: &[u8], width: usize, area: Area) -> Vec<u8> {
    let mut out = Vec::with_capacity(area.w * area.h * 4);
    for row in area.y..area.y + area.h {
        let start = (row * width + area.x) * 4;
        out.extend_from_slice(&bgra[start..start + area.w * 4]);
    }
    out
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Found {
    Qr(String),
    Text(String),
    Nothing,
    Failed(String),
}

/// A QR code first (its text is exact), then Windows' text recognition.
fn read(bgra: &[u8], width: usize, height: usize) -> Found {
    if let Some(code) = zeta_win::ocr::qr_code(bgra, width, height) {
        return Found::Qr(code);
    }
    match zeta_win::ocr::text(bgra, width as u32, height as u32) {
        Ok(text) if !text.trim().is_empty() => Found::Text(text),
        Ok(_) => Found::Nothing,
        Err(err) => Found::Failed(err.to_string()),
    }
}

fn preview(text: &str) -> String {
    let line = text
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("");
    if line.chars().count() > PREVIEW_CHARS {
        line.chars().take(PREVIEW_CHARS).collect::<String>() + "\u{2026}"
    } else {
        line.to_string()
    }
}

/// The pill's heading and detail, and the text to copy.
fn message(found: &Found) -> (String, String, Option<&str>) {
    match found {
        Found::Qr(code) => ("Copied the QR code".into(), preview(code), Some(code)),
        Found::Text(text) => {
            let lines = text.lines().filter(|l| !l.trim().is_empty()).count();
            let heading = if lines > 1 {
                format!("Copied {lines} lines")
            } else {
                "Copied the text".into()
            };
            (heading, preview(text), Some(text))
        }
        Found::Nothing => (
            "No text found there".into(),
            "Try a box that holds the whole line".into(),
            None,
        ),
        Found::Failed(reason) => ("Could not read text".into(), reason.clone(), None),
    }
}

struct Grab {
    window: TextGrab,
    shot: Shot,
    came_from: Option<zeta_win::HWND>,
    dark: bool,
}

thread_local! {
    static GRAB: RefCell<Option<Grab>> = const { RefCell::new(None) };
    static TOAST: RefCell<Option<(GrabToast, slint::Timer)>> = const { RefCell::new(None) };
}

/// The languages Windows can read, for the settings page; asked once, on a
/// thread of its own like the reading itself, away from the UI thread's COM.
pub fn languages() -> &'static str {
    static NAMES: OnceLock<String> = OnceLock::new();
    NAMES.get_or_init(|| {
        std::thread::spawn(|| zeta_win::ocr::languages().join(", "))
            .join()
            .unwrap_or_default()
    })
}

fn close(go_back: bool) {
    slint::Timer::single_shot(Duration::ZERO, move || {
        let Some(grab) = GRAB.with(|g| g.borrow_mut().take()) else {
            return;
        };
        let _ = grab.window.hide();
        if let Some(hwnd) = grab.came_from.filter(|_| go_back) {
            zeta_win::fluent::bring_forward(hwnd);
        }
    });
}

pub(crate) fn build(
    shot: &Shot,
    hint: Option<&str>,
    picked: impl Fn(f32, f32, f32, f32) + 'static,
    cancel: impl Fn() + 'static,
) -> Result<TextGrab, slint::PlatformError> {
    let window = TextGrab::new()?;
    if let Some(hint) = hint {
        window.set_hint(hint.into());
    }
    let mut rgba = shot.bgra.clone();
    for pixel in rgba.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
        pixel[3] = 255;
    }
    let pixels = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
        &rgba,
        shot.width as u32,
        shot.height as u32,
    );
    window.set_shot(Image::from_rgba8(pixels));
    window.on_picked(picked);
    window.on_cancel(cancel);
    Ok(window)
}

fn place(window: &slint::Window, shot: &Shot) {
    window.set_position(slint::PhysicalPosition::new(shot.left, shot.top));
    window.set_size(slint::PhysicalSize::new(
        shot.width as u32,
        shot.height as u32,
    ));
}

/// The monitor under the pointer, copied once into memory.
pub(crate) fn capture(what: &str) -> Option<Shot> {
    let (cx, cy) = zeta_win::island::cursor();
    let Some(monitor) = zeta_win::island::monitor_at(cx, cy) else {
        elog!("{what}: no monitor under the pointer");
        return None;
    };
    let r = monitor.full;
    match zeta_win::screen::capture_rect(r.left, r.top, r.right - r.left, r.bottom - r.top, true) {
        Ok(shot) => Some(shot),
        Err(err) => {
            elog!("{what}: cannot copy the screen: {err}");
            None
        }
    }
}

#[derive(Clone, Copy)]
pub enum Surface {
    Picker,
    Editor,
    Pill,
    Toast,
}

/// Slint pre-renders before showing the native window. Disable the DWM
/// transition there, then re-assert the styles after winit maps it.
pub fn prepare_window<C: ComponentHandle + 'static>(component: &C, kind: Surface) {
    use slint::winit_030::{EventResult, WinitWindowAccessor};
    use zeta_win::fluent;
    let window = component.window();
    let rounded = !matches!(kind, Surface::Picker);
    let weak = component.as_weak();
    let mut prepared = false;
    let _ = window.set_rendering_notifier(move |state, _| {
        if !prepared
            && matches!(state, slint::RenderingState::BeforeRendering)
            && let Some(hwnd) = weak
                .upgrade()
                .and_then(|ui| crate::launcher::hwnd_of(ui.window()))
        {
            fluent::transient(hwnd, rounded);
            prepared = true;
        }
    });
    let mut ready = false;
    window.on_winit_window_event(move |window, _| {
        if !ready && let Some(hwnd) = crate::launcher::hwnd_of(window) {
            ready = true;
            fluent::transient(hwnd, rounded);
            match kind {
                Surface::Pill | Surface::Toast => {
                    fluent::make_overlay(hwnd);
                    if matches!(kind, Surface::Pill) {
                        fluent::exclude_from_capture(hwnd);
                    } else {
                        zeta_win::island::set_click_through(hwnd, true);
                    }
                }
                Surface::Picker => {
                    fluent::make_popup(hwnd);
                    fluent::bring_forward(hwnd);
                }
                Surface::Editor => zeta_win::app_icon::apply(hwnd),
            }
        }
        EventResult::Propagate
    });
}

/// Cover the shot's monitor with the picker and give it the keyboard.
pub(crate) fn show_picker(window: &TextGrab, shot: &Shot, what: &str) -> bool {
    prepare_window(window, Surface::Picker);
    place(window.window(), shot);
    if let Err(err) = window.show() {
        elog!("{what}: cannot show: {err}");
        return false;
    }
    if let Some(hwnd) = crate::launcher::hwnd_of(window.window()) {
        zeta_win::fluent::make_popup(hwnd);
        zeta_win::fluent::bring_forward(hwnd);
    }
    // Again once shown: the monitor's own scale is known now.
    place(window.window(), shot);
    true
}

/// Freeze the monitor under the pointer and wait for a box; pressing the
/// shortcut again cancels.
pub fn start(dark: bool) {
    if GRAB.with(|g| g.borrow().is_some()) {
        close(true);
        return;
    }
    let came_from = zeta_win::fluent::foreground_window();
    let Some(shot) = capture("text capture") else {
        return;
    };
    let window = match build(&shot, None, picked, || close(true)) {
        Ok(window) => window,
        Err(err) => {
            elog!("text capture: {err}");
            return;
        }
    };
    if !show_picker(&window, &shot, "text capture") {
        return;
    }
    GRAB.with(|g| {
        *g.borrow_mut() = Some(Grab {
            window,
            shot,
            came_from,
            dark,
        })
    });
}

fn picked(x: f32, y: f32, w: f32, h: f32) {
    let job = GRAB.with(|g| {
        let g = g.borrow();
        let g = g.as_ref()?;
        let scale = g.window.window().scale_factor();
        let area = area(x, y, w, h, scale, g.shot.width, g.shot.height)?;
        let pixels = crop(&g.shot.bgra, g.shot.width, area);
        let spot = (g.shot.left, g.shot.top, g.shot.width as i32);
        let back = g.came_from.map(|hwnd| hwnd.0 as isize);
        Some((pixels, area, spot, back, g.dark))
    });
    // A stray click: keep waiting for a box.
    let Some((pixels, area, spot, back, dark)) = job else {
        return;
    };
    close(true);
    let work = move || {
        let found = read(&pixels, area.w, area.h);
        let _ = slint::invoke_from_event_loop(move || done(&found, spot, back, dark));
    };
    if let Err(err) = std::thread::Builder::new()
        .name("zeta-text-capture".into())
        .spawn(work)
    {
        elog!("text capture: cannot read: {err}");
    }
}

fn done(found: &Found, spot: (i32, i32, i32), back: Option<isize>, dark: bool) {
    let (mut heading, mut detail, copy) = message(found);
    let mut ok = copy.is_some();
    if let Some(text) = copy {
        match zeta_win::clipboard::write_text(text) {
            Ok(()) => out!("text capture: copied {} characters", text.chars().count()),
            Err(err) => {
                elog!("text capture: cannot copy: {err}");
                (heading, detail, ok) = ("Could not copy".into(), err.to_string(), false);
            }
        }
    }
    toast(&heading, &detail, ok, spot, dark);
    // Showing the pill took the keyboard; hand it back.
    if let Some(hwnd) = back {
        zeta_win::fluent::bring_forward(zeta_win::HWND(hwnd as *mut _));
    }
}

fn close_toast() {
    if let Some((window, _)) = TOAST.with(|t| t.borrow_mut().take()) {
        let _ = window.hide();
    }
}

fn make_toast(
    heading: &str,
    detail: &str,
    ok: bool,
    dark: bool,
) -> Result<GrabToast, slint::PlatformError> {
    let window = GrabToast::new()?;
    window.set_dark(dark);
    window.set_heading(heading.into());
    window.set_detail(detail.into());
    window.set_ok(ok);
    Ok(window)
}

/// The pill at the top of the monitor the text came from, for a moment.
pub(crate) fn toast(
    heading: &str,
    detail: &str,
    ok: bool,
    (left, top, width): (i32, i32, i32),
    dark: bool,
) {
    close_toast();
    let window = match make_toast(heading, detail, ok, dark) {
        Ok(window) => window,
        Err(err) => {
            elog!("text capture: {err}");
            return;
        }
    };
    let scale = window.window().scale_factor();
    prepare_window(&window, Surface::Toast);
    let w = (380.0 * scale) as i32;
    window.window().set_position(slint::PhysicalPosition::new(
        left + (width - w) / 2,
        top + (28.0 * scale) as i32,
    ));
    if let Err(err) = window.show() {
        elog!("text capture: cannot show: {err}");
        return;
    }
    let timer = slint::Timer::default();
    timer.start(
        slint::TimerMode::SingleShot,
        Duration::from_millis(TOAST_MS),
        close_toast,
    );
    TOAST.with(|t| *t.borrow_mut() = Some((window, timer)));
}

/// `zeta --text-grab-smoke`: the capture window over a sample picture,
/// off-screen and without focus; drags a box, saves PNGs of it and of the
/// pill, and checks the box and Esc. Reads and copies nothing.
pub fn smoke(data_root: &Path) -> i32 {
    use slint::platform::{Key, PointerEventButton, WindowEvent};
    use std::cell::Cell;
    use std::rc::Rc;
    let selected = slint::BackendSelector::new()
        .backend_name("winit".into())
        .with_winit_window_attributes_hook(|attributes| attributes.with_active(false))
        .select();
    if let Err(err) = selected {
        elog!("text-grab-smoke: no winit backend: {err}");
        return 1;
    }
    let (width, height) = (900usize, 560usize);
    let mut bgra = vec![236u8; width * height * 4];
    for y in 140..220 {
        for x in 120..700 {
            let p = (y * width + x) * 4;
            bgra[p..p + 3].copy_from_slice(&[120, 80, 40]);
        }
    }
    let shot = Shot {
        left: -4000,
        top: -4000,
        width,
        height,
        bgra,
    };
    let log = Rc::new(RefCell::new(Vec::<String>::new()));
    let (l1, l2) = (log.clone(), log.clone());
    let window = match build(
        &shot,
        None,
        move |x, y, w, h| l1.borrow_mut().push(format!("box {x} {y} {w} {h}")),
        move || l2.borrow_mut().push("cancel".into()),
    ) {
        Ok(window) => window,
        Err(err) => {
            elog!("text-grab-smoke: {err}");
            return 1;
        }
    };
    window
        .window()
        .set_position(slint::PhysicalPosition::new(-4000, -4000));
    window
        .window()
        .set_size(slint::LogicalSize::new(width as f32, height as f32));
    if let Err(err) = window.show() {
        elog!("text-grab-smoke: cannot show: {err}");
        return 1;
    }
    let dir = data_root.join("ui-smoke");
    let failed = Rc::new(Cell::new(false));
    let snap = {
        let failed = failed.clone();
        move |w: &slint::Window, name: &str| {
            let path = dir.join(name);
            let saved = w
                .take_snapshot()
                .map_err(|err| err.to_string())
                .and_then(|shot| crate::save_png(&path, &shot));
            match saved {
                Ok(()) => out!("text-grab-smoke: {}", path.display()),
                Err(err) => {
                    elog!("text-grab-smoke: {err}");
                    failed.set(true);
                }
            }
        }
    };
    let weak = window.as_weak();
    let f = failed.clone();
    slint::Timer::single_shot(Duration::from_millis(400), move || {
        let Some(window) = weak.upgrade() else { return };
        let w = window.window();
        window.set_hint(crate::snap::HINT.into());
        window.set_screenshots(true);
        window.set_recordings(true);
        let key = |text: &str| {
            w.dispatch_event(WindowEvent::KeyPressed { text: text.into() });
            w.dispatch_event(WindowEvent::KeyReleased { text: text.into() });
        };
        key("2");
        if !window.get_video() || window.get_system_audio() || window.get_microphone() {
            f.set(true);
        }
        snap(w, "capture-video.png");
        key("m");
        key("s");
        if !window.get_system_audio() || !window.get_microphone() {
            f.set(true);
        }
        key("m");
        key("s");
        key("1");
        if window.get_video() {
            f.set(true);
        }
        window.set_hint("Drag around text or a QR code to copy it  ·  Esc cancels".into());
        window.set_screenshots(false);
        window.set_recordings(false);
        let at = |x: f32, y: f32| slint::LogicalPosition::new(x, y);
        w.dispatch_event(WindowEvent::PointerPressed {
            position: at(100.0, 120.0),
            button: PointerEventButton::Left,
        });
        w.dispatch_event(WindowEvent::PointerMoved {
            position: at(420.0, 260.0),
        });
        let snap = snap.clone();
        let (f, log) = (f.clone(), log.clone());
        slint::Timer::single_shot(Duration::from_millis(200), move || {
            let Some(window) = weak.upgrade() else { return };
            let w = window.window();
            snap(w, "text-grab.png");
            w.dispatch_event(WindowEvent::PointerReleased {
                position: at(420.0, 260.0),
                button: PointerEventButton::Left,
            });
            let esc: slint::SharedString = Key::Escape.into();
            w.dispatch_event(WindowEvent::KeyPressed { text: esc.clone() });
            w.dispatch_event(WindowEvent::KeyReleased { text: esc });
            let want = ["box 100 120 320 140".to_string(), "cancel".to_string()];
            if *log.borrow() == want {
                out!("text-grab-check drag-esc: ok");
            } else {
                elog!(
                    "text-grab-check drag-esc: wanted {want:?}, saw {:?}",
                    log.borrow()
                );
                f.set(true);
            }
            let pill = make_toast(
                "Copied 3 lines",
                "Drag around text or a QR code to copy it",
                true,
                false,
            );
            let Ok(pill) = pill else {
                f.set(true);
                let _ = slint::quit_event_loop();
                return;
            };
            pill.window()
                .set_position(slint::PhysicalPosition::new(-4000, -3000));
            let _ = pill.show();
            slint::Timer::single_shot(Duration::from_millis(300), move || {
                snap(pill.window(), "text-grab-toast.png");
                let _ = slint::quit_event_loop();
            });
        });
    });
    if let Err(err) = slint::run_event_loop_until_quit() {
        elog!("text-grab-smoke: {err}");
        return 1;
    }
    i32::from(failed.get())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boxes_become_pixels_inside_the_shot() {
        let a = area(10.0, 20.0, 100.0, 50.0, 1.5, 1920, 1080).unwrap();
        assert_eq!(
            a,
            Area {
                x: 15,
                y: 30,
                w: 150,
                h: 75
            }
        );
        let edge = area(1900.0, 1000.0, 300.0, 300.0, 1.0, 1920, 1080).unwrap();
        assert_eq!((edge.w, edge.h), (20, 80));
        assert_eq!(area(5.0, 5.0, 2.0, 40.0, 1.0, 100, 100), None);
    }

    #[test]
    fn crops_the_right_pixels() {
        let width = 4;
        let bgra: Vec<u8> = (0..4 * 3).flat_map(|i| [i as u8; 4]).collect();
        let part = crop(
            &bgra,
            width,
            Area {
                x: 1,
                y: 1,
                w: 2,
                h: 2,
            },
        );
        assert_eq!(
            part.as_chunks::<4>()
                .0
                .iter()
                .map(|p| p[0])
                .collect::<Vec<_>>(),
            [5, 6, 9, 10]
        );
    }

    #[test]
    fn messages_say_what_was_copied() {
        let text = Found::Text("Total\n\n  42.00 EUR\n".into());
        let (heading, detail, copy) = message(&text);
        assert_eq!(
            (heading.as_str(), detail.as_str()),
            ("Copied 2 lines", "Total")
        );
        assert_eq!(copy, Some("Total\n\n  42.00 EUR\n"));
        let qr = Found::Qr("https://example.com".into());
        let (heading, _, copy) = message(&qr);
        assert_eq!(
            (heading.as_str(), copy),
            ("Copied the QR code", Some("https://example.com"))
        );
        assert_eq!(message(&Found::Nothing).2, None);
        let long = "x".repeat(80);
        assert_eq!(preview(&long).chars().count(), PREVIEW_CHARS + 1);
    }
}
