// SPDX-License-Identifier: GPL-3.0-or-later
//! The color picker: Ctrl+Alt+P freezes the screen, a magnifier follows the
//! pointer, and a click (or Enter) copies the color.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use zeta_ui::Picker;
use zeta_ui::color::{Format, Frame, LOUPE_RADIUS, Rgb};
use zeta_ui::slint::{self, ComponentHandle, Image, Rgb8Pixel, SharedPixelBuffer};

/// How the picker ended: the color picked, if any, and the format chosen.
pub type Done = Box<dyn Fn(Option<Rgb>, Format)>;

struct State {
    frame: Frame,
    x: i64,
    y: i64,
    format: Format,
}

thread_local! {
    static OPEN: RefCell<Option<Picker>> = const { RefCell::new(None) };
}

pub fn is_open() -> bool {
    OPEN.with(|open| open.borrow().is_some())
}

/// Copy the screen and show the picker over it, with the pointer's pixel
/// picked. Does nothing while one is already open.
pub fn start(format: Format, done: Done) {
    if is_open() {
        return;
    }
    let shot = match zeta_win::screen::capture() {
        Ok(shot) => shot,
        Err(err) => {
            elog!("color picker: cannot copy the screen: {err}");
            return;
        }
    };
    let (cx, cy) = zeta_win::island::cursor();
    let at = (i64::from(cx - shot.left), i64::from(cy - shot.top));
    let frame = Frame {
        width: shot.width,
        height: shot.height,
        bgra: shot.bgra,
    };
    match build(frame, at, format, done) {
        Ok(window) => {
            window
                .window()
                .set_position(slint::PhysicalPosition::new(shot.left, shot.top));
            if let Err(err) = window.show() {
                elog!("color picker: cannot show: {err}");
                return;
            }
            OPEN.with(|open| *open.borrow_mut() = Some(window));
        }
        Err(err) => elog!("color picker: {err}"),
    }
}

/// Hide and drop the picker, after the callback that asked for it returns.
fn close() {
    slint::Timer::single_shot(Duration::ZERO, || {
        if let Some(window) = OPEN.with(|open| open.borrow_mut().take()) {
            let _ = window.hide();
        }
    });
}

fn build(
    frame: Frame,
    at: (i64, i64),
    format: Format,
    done: Done,
) -> Result<Picker, slint::PlatformError> {
    let window = Picker::new()?;
    let (width, height) = (frame.width as u32, frame.height as u32);
    window
        .window()
        .set_size(slint::PhysicalSize::new(width, height));
    window.set_shot(screen_image(&frame));
    let state = Rc::new(RefCell::new(State {
        frame,
        x: at.0,
        y: at.1,
        format,
    }));
    let done = Rc::new(done);
    let finished = Rc::new(Cell::new(false));
    show(&window, &state.borrow());

    let weak = window.as_weak();
    let s = state.clone();
    window.on_hover(move |x, y| {
        let Some(window) = weak.upgrade() else {
            return;
        };
        let scale = window.window().scale_factor();
        let mut st = s.borrow_mut();
        st.x = (x * scale).floor() as i64;
        st.y = (y * scale).floor() as i64;
        show(&window, &st);
    });
    let weak = window.as_weak();
    let s = state.clone();
    window.on_nudge(move |dx, dy| {
        let Some(window) = weak.upgrade() else {
            return;
        };
        let mut st = s.borrow_mut();
        st.x = (st.x + i64::from(dx)).clamp(0, st.frame.width as i64 - 1);
        st.y = (st.y + i64::from(dy)).clamp(0, st.frame.height as i64 - 1);
        show(&window, &st);
    });
    let weak = window.as_weak();
    let s = state.clone();
    window.on_cycle(move || {
        let Some(window) = weak.upgrade() else {
            return;
        };
        let mut st = s.borrow_mut();
        st.format = st.format.next();
        show(&window, &st);
    });
    let (s, d, f) = (state.clone(), done.clone(), finished.clone());
    window.on_pick(move || {
        if f.replace(true) {
            return;
        }
        let st = s.borrow();
        d(Some(st.frame.at(st.x, st.y)), st.format);
        close();
    });
    let (s, d, f) = (state, done, finished);
    window.on_cancel(move || {
        if f.replace(true) {
            return;
        }
        d(None, s.borrow().format);
        close();
    });
    Ok(window)
}

fn show(window: &Picker, st: &State) {
    let color = st.frame.at(st.x, st.y);
    let scale = window.window().scale_factor();
    window.set_px(st.x as f32 / scale);
    window.set_py(st.y as f32 / scale);
    window.set_label(color.text(st.format).into());
    window.set_format(
        match st.format {
            Format::Hex => "HEX",
            Format::Rgb => "RGB",
            Format::Hsl => "HSL",
        }
        .into(),
    );
    window.set_swatch(slint::Color::from_rgb_u8(color.r, color.g, color.b));
    window.set_loupe(loupe_image(&st.frame.loupe(st.x, st.y)));
}

fn screen_image(frame: &Frame) -> Image {
    let mut buffer = SharedPixelBuffer::<Rgb8Pixel>::new(frame.width as u32, frame.height as u32);
    for (out, px) in buffer
        .make_mut_slice()
        .iter_mut()
        .zip(frame.bgra.as_chunks::<4>().0)
    {
        let [b, g, r, _] = *px;
        *out = Rgb8Pixel { r, g, b };
    }
    Image::from_rgb8(buffer)
}

fn loupe_image(pixels: &[Rgb]) -> Image {
    let side = (2 * LOUPE_RADIUS + 1) as u32;
    let mut buffer = SharedPixelBuffer::<Rgb8Pixel>::new(side, side);
    for (out, c) in buffer.make_mut_slice().iter_mut().zip(pixels) {
        *out = Rgb8Pixel {
            r: c.r,
            g: c.g,
            b: c.b,
        };
    }
    Image::from_rgb8(buffer)
}

/// `zeta --picker-smoke`: the picker over a made-up screen, off-screen and
/// without focus; saves a PNG and checks hover, Tab, arrows, Enter and Esc
/// reach it. Never copies the real screen or writes the clipboard.
pub fn smoke(data_root: &std::path::Path) -> i32 {
    use slint::platform::{Key, WindowEvent};
    let selected = slint::BackendSelector::new()
        .backend_name("winit".into())
        .with_winit_window_attributes_hook(|attributes| attributes.with_active(false))
        .select();
    if let Err(err) = selected {
        elog!("picker-smoke: no winit backend: {err}");
        return 1;
    }
    // Bands of color, so the magnifier has something to show.
    let (width, height) = (900usize, 600usize);
    let mut bgra = Vec::with_capacity(width * height * 4);
    for y in 0..height {
        for x in 0..width {
            let (r, g, b) = match (x / 150, y / 200) {
                (band, 0) => ((band * 40) as u8, 120, 200),
                (band, 1) => (230, (band * 40) as u8, 60),
                (band, _) => ((band * 42) as u8, (band * 42) as u8, (band * 42) as u8),
            };
            bgra.extend_from_slice(&[b, g, r, 255]);
        }
    }
    let frame = Frame {
        width,
        height,
        bgra,
    };
    let log = Rc::new(RefCell::new(Vec::<String>::new()));
    let l = log.clone();
    let done: Done = Box::new(move |color, format| {
        l.borrow_mut().push(format!(
            "{} {format:?}",
            color.map_or("cancel".into(), |c| c.hex())
        ));
    });
    let window = match build(frame.clone(), (448, 298), Format::Hex, done) {
        Ok(window) => window,
        Err(err) => {
            elog!("picker-smoke: {err}");
            return 1;
        }
    };
    window
        .window()
        .set_position(slint::PhysicalPosition::new(-4000, -4000));
    if let Err(err) = window.show() {
        elog!("picker-smoke: cannot show: {err}");
        return 1;
    }
    let dir = data_root.join("ui-smoke");
    let failed = Rc::new(Cell::new(false));
    let f = failed.clone();
    let weak = window.as_weak();
    slint::Timer::single_shot(Duration::from_millis(400), move || {
        let Some(window) = weak.upgrade() else {
            return;
        };
        let w = window.window();
        let scale = w.scale_factor();
        let key = |k: Key| {
            w.dispatch_event(WindowEvent::KeyPressed { text: k.into() });
            w.dispatch_event(WindowEvent::KeyReleased { text: k.into() });
        };
        // Hover by a corner of four bands, then step a pixel right.
        w.dispatch_event(WindowEvent::PointerMoved {
            position: slint::LogicalPosition::new(147.0 / scale, 198.0 / scale),
        });
        key(Key::RightArrow);
        key(Key::Tab);
        let want_label = frame.at(148, 198).rgb();
        let label = window.get_label().to_string();
        let path = dir.join("picker.png");
        let saved = w
            .take_snapshot()
            .map_err(|err| err.to_string())
            .and_then(|shot| crate::save_png(&path, &shot));
        match saved {
            Ok(()) => out!("picker-smoke: {}", path.display()),
            Err(err) => {
                elog!("picker-smoke: {err}");
                f.set(true);
            }
        }
        if label == want_label {
            out!("picker-check hover-nudge-format: ok");
        } else {
            elog!("picker-check hover-nudge-format: wanted {want_label:?}, saw {label:?}");
            f.set(true);
        }
        key(Key::Return);
        key(Key::Escape);
        let f = f.clone();
        let log = log.clone();
        let want = format!("{} Rgb", frame.at(148, 198).hex());
        slint::Timer::single_shot(Duration::from_millis(100), move || {
            let seen = log.borrow().clone();
            if seen == [want.clone()] {
                out!("picker-check pick-once: ok");
            } else {
                elog!("picker-check pick-once: wanted [{want:?}], saw {seen:?}");
                f.set(true);
            }
            let _ = slint::quit_event_loop();
        });
    });
    if let Err(err) = slint::run_event_loop() {
        elog!("picker-smoke: {err}");
        return 1;
    }
    i32::from(failed.get())
}
