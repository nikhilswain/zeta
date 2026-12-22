// SPDX-License-Identifier: GPL-3.0-or-later
//! Screenshots: the shortcut freezes the monitor under the pointer; a box
//! dragged around part of it (or a click, for all of it) opens an editor to
//! mark it up, then copy it or save it where the person chooses.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use zeta_core::Feature;
use zeta_markup::{COLORS, Canvas, Tool};
use zeta_settings::Settings;
use zeta_ui::slint::{
    self, ComponentHandle, Image, ModelRc, Rgba8Pixel, SharedPixelBuffer, VecModel,
};
use zeta_ui::{ShotEditor, TextGrab, ToolData};
use zeta_win::screen::Shot;

use crate::recorder;
use crate::text_grab::{self, Area};

pub(crate) const HINT: &str = "Drag to select an area  ·  Click or press Enter for the full screen";
/// The toolbar and status line around the picture, in logical pixels.
const CHROME_H: f32 = 76.0;
const MIN_W: f32 = 610.0;
const MIN_H: f32 = 320.0;
const GLYPHS: [&str; 5] = ["\u{E72A}", "\u{E739}", "\u{E70F}", "\u{E7E6}", "\u{E80A}"];

struct Picking {
    window: TextGrab,
    shot: Shot,
    came_from: Option<isize>,
    dark: bool,
    copy: bool,
    recording: recorder::Options,
}

struct Editing {
    window: ShotEditor,
    canvas: Canvas,
    came_from: Option<isize>,
    /// Left, top and width of the monitor, for the pill.
    spot: (i32, i32, i32),
    dark: bool,
    saving: bool,
    /// A redraw is waiting for the next frame.
    redraw: bool,
}

/// What the picked box hands the editor.
struct Job {
    rgba: Vec<u8>,
    width: u32,
    height: u32,
    scale: f32,
    monitor: (i32, i32, i32, i32),
    came_from: Option<isize>,
    dark: bool,
    /// Copy the picture as soon as the area is picked.
    copy: bool,
}

thread_local! {
    static PICK: RefCell<Option<Picking>> = const { RefCell::new(None) };
    static EDIT: RefCell<Option<Editing>> = const { RefCell::new(None) };
}

/// The editor's size for a picture, in logical pixels: the picture at 100%
/// when it fits in 90% of the monitor, never smaller than the toolbar needs.
fn editor_size(width: u32, height: u32, scale: f32, screen_w: i32, screen_h: i32) -> (f32, f32) {
    let max_w = (screen_w as f32 / scale * 0.9).max(MIN_W);
    let max_h = (screen_h as f32 / scale * 0.9).max(MIN_H);
    (
        (width as f32 / scale).clamp(MIN_W, max_w),
        (height as f32 / scale + CHROME_H).clamp(MIN_H, max_h),
    )
}

fn status(canvas: &Canvas) -> String {
    format!(
        "{} × {}  ·  Enter copies  ·  Ctrl+S saves  ·  Esc closes",
        canvas.width(),
        canvas.height()
    )
}

fn picture(canvas: &mut Canvas) -> Image {
    let (width, height) = (canvas.width(), canvas.height());
    Image::from_rgba8(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
        canvas.pixels(),
        width,
        height,
    ))
}

fn with_edit<R>(f: impl FnOnce(&mut Editing) -> R) -> Option<R> {
    EDIT.with(|e| e.borrow_mut().as_mut().map(f))
}

fn hwnd(window: &slint::Window) -> Option<isize> {
    crate::launcher::hwnd_of(window).map(|hwnd| hwnd.0 as isize)
}

fn go_back(came_from: Option<isize>) {
    if let Some(hwnd) = came_from {
        zeta_win::fluent::bring_forward(zeta_win::HWND(hwnd as *mut _));
    }
}

/// Freeze the monitor under the pointer and wait for a box. Pressing the
/// shortcut again cancels; with the editor open it comes forward instead.
pub fn start(settings: &Settings, dark: bool, video: bool) {
    if PICK.with(|p| p.borrow().is_some()) {
        close_pick(true);
        return;
    }
    if !video && let Some(Some(open)) = with_edit(|e| hwnd(e.window.window())) {
        zeta_win::fluent::bring_forward(zeta_win::HWND(open as *mut _));
        return;
    }
    let came_from = zeta_win::fluent::foreground_window().map(|hwnd| hwnd.0 as isize);
    let Some(shot) = text_grab::capture("screenshot") else {
        return;
    };
    let window = match text_grab::build(&shot, Some(HINT), picked, || close_pick(true)) {
        Ok(window) => window,
        Err(err) => {
            elog!("screenshot: {err}");
            return;
        }
    };
    window.set_screenshots(
        settings.is_installed(Feature::Screenshot) && EDIT.with(|e| e.borrow().is_none()),
    );
    window.set_recordings(settings.is_installed(Feature::ScreenRecorder) && recorder::available());
    if (video && !window.get_recordings()) || (!video && !window.get_screenshots()) {
        return;
    }
    window.set_video(video);
    if !text_grab::show_picker(&window, &shot, "screenshot") {
        return;
    }
    PICK.with(|p| {
        *p.borrow_mut() = Some(Picking {
            window,
            shot,
            came_from,
            dark,
            copy: settings.screenshot.copy,
            recording: recorder::Options::new(settings, dark),
        })
    });
}

fn close_pick(back: bool) {
    slint::Timer::single_shot(Duration::ZERO, move || {
        let Some(pick) = PICK.with(|p| p.borrow_mut().take()) else {
            return;
        };
        let _ = pick.window.hide();
        if back {
            go_back(pick.came_from);
        }
    });
}

fn picked(x: f32, y: f32, w: f32, h: f32) {
    slint::Timer::single_shot(Duration::ZERO, move || {
        let Some(p) = PICK.with(|p| p.borrow_mut().take()) else {
            return;
        };
        let shot = &p.shot;
        let scale = p.window.window().scale_factor();
        let _ = p.window.hide();
        let area = text_grab::area(x, y, w, h, scale, shot.width, shot.height).unwrap_or(Area {
            x: 0,
            y: 0,
            w: shot.width,
            h: shot.height,
        });
        if p.window.get_video() {
            go_back(p.came_from);
            let rect = (
                shot.left + area.x as i32,
                shot.top + area.y as i32,
                area.w as i32,
                area.h as i32,
            );
            let spot = (shot.left, shot.top, shot.width as i32);
            let mut options = p.recording;
            options.audio.system = p.window.get_system_audio();
            options.audio.mic = p.window.get_microphone();
            recorder::begin(rect, spot, options);
            return;
        }
        let mut rgba = text_grab::crop(&shot.bgra, shot.width, area);
        for pixel in rgba.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
            pixel[3] = 255;
        }
        open_editor(Job {
            rgba,
            width: area.w as u32,
            height: area.h as u32,
            scale,
            monitor: (shot.left, shot.top, shot.width as i32, shot.height as i32),
            came_from: p.came_from,
            dark: p.dark,
            copy: p.copy,
        });
    });
}

fn make_editor(job: &Job) -> Result<Editing, String> {
    let mut canvas = Canvas::new(&job.rgba, job.width, job.height).ok_or("the picture is empty")?;
    let window = ShotEditor::new().map_err(|err| err.to_string())?;
    window.set_dark(job.dark);
    let tools: Vec<ToolData> = Tool::ALL
        .iter()
        .zip(GLYPHS)
        .map(|(tool, glyph)| ToolData {
            glyph: glyph.into(),
            label: tool.label().into(),
        })
        .collect();
    window.set_tools(ModelRc::from(Rc::new(VecModel::from(tools))));
    let colors: Vec<slint::Color> = COLORS
        .iter()
        .map(|[r, g, b]| slint::Color::from_rgb_u8(*r, *g, *b))
        .collect();
    window.set_colors(ModelRc::from(Rc::new(VecModel::from(colors))));
    window.set_picture(picture(&mut canvas));
    window.set_status(status(&canvas).into());
    window.on_press(|x, y, w, h| {
        with_edit(|e| {
            let (px, py) = zeta_markup::to_picture(x, y, w, h, e.canvas.width(), e.canvas.height());
            let tool = Tool::ALL[e.window.get_tool().clamp(0, 4) as usize];
            let color = COLORS[e.window.get_pen_color().clamp(0, 4) as usize];
            e.canvas.begin(tool, color, px, py);
            e.window.set_picture(picture(&mut e.canvas));
        });
    });
    // Every move is kept, but the picture is drawn at most once a frame, so
    // a big screenshot does not slow the pointer down to a few points.
    window.on_drag(|x, y, w, h| {
        with_edit(|e| {
            let (px, py) = zeta_markup::to_picture(x, y, w, h, e.canvas.width(), e.canvas.height());
            e.canvas.extend(px, py);
            if !std::mem::replace(&mut e.redraw, true) {
                slint::Timer::single_shot(Duration::from_millis(16), || {
                    with_edit(|e| {
                        e.redraw = false;
                        e.window.set_picture(picture(&mut e.canvas));
                    });
                });
            }
        });
    });
    window.on_release(|| {
        with_edit(|e| {
            e.canvas.end();
            e.window.set_picture(picture(&mut e.canvas));
            e.window.set_can_undo(e.canvas.can_undo());
        });
    });
    window.on_undo(|| {
        with_edit(|e| {
            if e.canvas.undo() {
                e.window.set_picture(picture(&mut e.canvas));
                e.window.set_can_undo(e.canvas.can_undo());
            }
        });
    });
    window.on_copy(copy);
    window.on_save(save);
    window.on_dismiss(|| close_editor(true));
    window.window().on_close_requested(|| {
        close_editor(true);
        slint::CloseRequestResponse::HideWindow
    });
    Ok(Editing {
        window,
        canvas,
        came_from: job.came_from,
        spot: (job.monitor.0, job.monitor.1, job.monitor.2),
        dark: job.dark,
        saving: false,
        redraw: false,
    })
}

fn open_editor(job: Job) {
    let editing = match make_editor(&job) {
        Ok(editing) => editing,
        Err(err) => {
            elog!("screenshot: {err}");
            return;
        }
    };
    if job.copy {
        let canvas = &editing.canvas;
        match zeta_win::clipboard::write_image(&canvas.dib(), canvas.png().as_deref()) {
            Ok(()) => {
                out!(
                    "screenshot: copied {} × {}",
                    canvas.width(),
                    canvas.height()
                );
                let shown = format!("Copied  ·  {}", status(canvas));
                editing.window.set_status(shown.into());
            }
            Err(err) => elog!("screenshot: cannot copy: {err}"),
        }
    }
    let (left, top, screen_w, screen_h) = job.monitor;
    let (w, h) = editor_size(job.width, job.height, job.scale, screen_w, screen_h);
    let window = editing.window.window();
    window.set_size(slint::LogicalSize::new(w, h));
    window.set_position(slint::PhysicalPosition::new(
        left + (screen_w - (w * job.scale) as i32) / 2,
        top + (screen_h - (h * job.scale) as i32) / 2,
    ));
    text_grab::prepare_window(&editing.window, text_grab::Surface::Editor);
    if let Err(err) = editing.window.show() {
        elog!("screenshot: cannot show the editor: {err}");
        return;
    }
    if let Some(open) = hwnd(window) {
        zeta_win::app_icon::apply(zeta_win::HWND(open as *mut _));
        zeta_win::fluent::bring_forward(zeta_win::HWND(open as *mut _));
    }
    EDIT.with(|e| *e.borrow_mut() = Some(editing));
}

fn close_editor(back: bool) {
    slint::Timer::single_shot(Duration::ZERO, move || {
        let Some(editing) = EDIT.with(|e| e.borrow_mut().take()) else {
            return;
        };
        let _ = editing.window.hide();
        if back {
            go_back(editing.came_from);
        }
    });
}

fn copy() {
    let Some((dib, png)) = with_edit(|e| (e.canvas.dib(), e.canvas.png())) else {
        return;
    };
    if let Err(err) = zeta_win::clipboard::write_image(&dib, png.as_deref()) {
        elog!("screenshot: cannot copy: {err}");
        with_edit(|e| e.window.set_status(format!("Could not copy: {err}").into()));
        return;
    }
    let Some(editing) = EDIT.with(|e| e.borrow_mut().take()) else {
        return;
    };
    let size = format!("{} × {}", editing.canvas.width(), editing.canvas.height());
    out!("screenshot: copied {size}");
    let (came_from, spot, dark) = (editing.came_from, editing.spot, editing.dark);
    slint::Timer::single_shot(Duration::ZERO, move || {
        let _ = editing.window.hide();
        text_grab::toast("Screenshot copied", &size, true, spot, dark);
        // Showing the pill took the keyboard; hand it back.
        go_back(came_from);
    });
}

fn save() {
    let job = with_edit(|e| {
        if e.saving {
            return None;
        }
        let png = e.canvas.png()?;
        e.saving = true;
        e.window.set_status("Choose where to save it".into());
        Some((png, hwnd(e.window.window()).unwrap_or(0)))
    })
    .flatten();
    let Some((png, owner)) = job else { return };
    let now = crate::workspace::now();
    let name = zeta_markup::file_name(now.unix + i64::from(now.offset));
    let folder = zeta_win::screenshots_folder();
    let work = move || {
        let chosen = zeta_win::fluent::save_file(
            owner,
            "Save screenshot",
            "PNG picture (*.png)\0*.png\0\0",
            folder.as_deref(),
            &name,
            "png",
        );
        let result = chosen.map(|path| {
            std::fs::write(&path, &png)
                .map(|()| path)
                .map_err(|err| err.to_string())
        });
        let _ = slint::invoke_from_event_loop(move || saved(result));
    };
    if let Err(err) = std::thread::Builder::new()
        .name("zeta-screenshot-save".into())
        .spawn(work)
    {
        elog!("screenshot: cannot save: {err}");
        with_edit(|e| e.saving = false);
    }
}

fn saved(result: Option<Result<PathBuf, String>>) {
    with_edit(|e| {
        e.saving = false;
        let shown = match result {
            None => status(&e.canvas),
            Some(Ok(path)) => {
                out!("screenshot: saved {}", path.display());
                format!("Saved to {}", path.display())
            }
            Some(Err(err)) => {
                elog!("screenshot: cannot save: {err}");
                format!("Could not save: {err}")
            }
        };
        e.window.set_status(shown.into());
        e.window.invoke_focus_keys();
    });
}

/// `zeta --snap-smoke`: the editor over a sample picture, off-screen and
/// without focus; draws pen and marker waves and a box (tools picked by
/// their keys), undoes the box with Ctrl+Z and closes with Esc, saving a PNG of it marked up. Copies and
/// saves nothing.
pub fn smoke(data_root: &Path) -> i32 {
    use slint::platform::{Key, PointerEventButton, WindowEvent};
    use std::cell::Cell;
    let selected = slint::BackendSelector::new()
        .backend_name("winit".into())
        .with_winit_window_attributes_hook(|attributes| attributes.with_active(false))
        .select();
    if let Err(err) = selected {
        elog!("snap-smoke: no winit backend: {err}");
        return 1;
    }
    let (width, height) = (800u32, 450u32);
    let mut rgba = vec![240u8; (width * height * 4) as usize];
    for y in 90..200 {
        for x in 80..520 {
            let p = ((y * width + x) * 4) as usize;
            rgba[p..p + 3].copy_from_slice(&[60, 110, 200]);
        }
    }
    let job = Job {
        rgba,
        width,
        height,
        scale: 1.0,
        monitor: (-4000, -4000, 1920, 1080),
        came_from: None,
        dark: false,
        copy: false,
    };
    let editing = match make_editor(&job) {
        Ok(editing) => editing,
        Err(err) => {
            elog!("snap-smoke: {err}");
            return 1;
        }
    };
    let w = editing.window.window();
    w.set_position(slint::PhysicalPosition::new(-4000, -4000));
    w.set_size(slint::LogicalSize::new(900.0, 560.0));
    text_grab::prepare_window(&editing.window, text_grab::Surface::Editor);
    if let Err(err) = editing.window.show() {
        elog!("snap-smoke: cannot show: {err}");
        return 1;
    }
    let weak = editing.window.as_weak();
    EDIT.with(|e| *e.borrow_mut() = Some(editing));
    let path = data_root.join("ui-smoke").join("snap-editor.png");
    let failed = Rc::new(Cell::new(false));
    let f = failed.clone();
    let key = |w: &slint::Window, text: slint::SharedString| {
        w.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        w.dispatch_event(WindowEvent::KeyReleased { text });
    };
    slint::Timer::single_shot(Duration::from_millis(400), move || {
        let Some(window) = weak.upgrade() else { return };
        let w = window.window();
        let at = |x: f32, y: f32| slint::LogicalPosition::new(x, y);
        // Pen and marker waves from points 60 px apart, the sparse case.
        for (tool, y) in [("3", 110.0f32), ("4", 470.0)] {
            key(w, tool.into());
            let point = |i: i32| at(80.0 + 60.0 * i as f32, y + 30.0 * (i as f32 * 1.3).sin());
            w.dispatch_event(WindowEvent::PointerPressed {
                position: point(0),
                button: PointerEventButton::Left,
            });
            for i in 1..13 {
                w.dispatch_event(WindowEvent::PointerMoved { position: point(i) });
            }
            w.dispatch_event(WindowEvent::PointerReleased {
                position: point(12),
                button: PointerEventButton::Left,
            });
        }
        key(w, "2".into());
        w.dispatch_event(WindowEvent::PointerPressed {
            position: at(300.0, 150.0),
            button: PointerEventButton::Left,
        });
        w.dispatch_event(WindowEvent::PointerMoved {
            position: at(640.0, 380.0),
        });
        w.dispatch_event(WindowEvent::PointerReleased {
            position: at(640.0, 380.0),
            button: PointerEventButton::Left,
        });
        let drawn = with_edit(|e| (e.window.get_tool(), e.canvas.marks()));
        slint::Timer::single_shot(Duration::from_millis(250), move || {
            let Some(window) = weak.upgrade() else { return };
            let w = window.window();
            let saved = w
                .take_snapshot()
                .map_err(|err| err.to_string())
                .and_then(|shot| crate::save_png(&path, &shot));
            match saved {
                Ok(()) => out!("snap-smoke: {}", path.display()),
                Err(err) => {
                    elog!("snap-smoke: {err}");
                    f.set(true);
                }
            }
            let control: slint::SharedString = Key::Control.into();
            w.dispatch_event(WindowEvent::KeyPressed {
                text: control.clone(),
            });
            key(w, "z".into());
            w.dispatch_event(WindowEvent::KeyReleased { text: control });
            let undone = with_edit(|e| e.canvas.marks());
            key(w, Key::Escape.into());
            slint::Timer::single_shot(Duration::from_millis(100), move || {
                let closed = EDIT.with(|e| e.borrow().is_none());
                let seen = (drawn, undone, closed);
                if seen == (Some((1, 3)), Some(2), true) {
                    out!("snap-check box-undo-esc: ok");
                } else {
                    elog!(
                        "snap-check box-undo-esc: wanted (Some((1, 3)), Some(2), true), saw {seen:?}"
                    );
                    f.set(true);
                }
                let _ = slint::quit_event_loop();
            });
        });
    });
    if let Err(err) = slint::run_event_loop_until_quit() {
        elog!("snap-smoke: {err}");
        return 1;
    }
    i32::from(failed.get())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_editor_fits_the_picture_and_the_monitor() {
        // A small crop: the toolbar's width, the picture's height plus chrome.
        assert_eq!(editor_size(300, 200, 1.0, 1920, 1080), (610.0, 320.0));
        // A mid-size crop at 150%: shown at 100% of its logical size.
        assert_eq!(editor_size(1500, 900, 1.5, 3840, 2160), (1000.0, 676.0));
        // The whole screen: 90% of it.
        assert_eq!(editor_size(1920, 1080, 1.0, 1920, 1080), (1728.0, 972.0));
    }
}
