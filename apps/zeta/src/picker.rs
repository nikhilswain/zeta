// SPDX-License-Identifier: GPL-3.0-or-later
//! The color picker: Ctrl+Alt+P shows a pill by the pointer with the color
//! under it, live. A click picks (and copies, in the chosen format) and
//! opens a small card to copy it as HEX, RGB or HSL; Esc or a right click
//! cancels. Nothing on screen is frozen or covered.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use zeta_ui::color::{Format, Rgb};
use zeta_ui::slint::winit_030::WinitWindowAccessor;
use zeta_ui::slint::{self, ComponentHandle, Model};
use zeta_ui::{FormatRow, PickCard, PickTip};
use zeta_win::pick::{PickHook, PickInput};

/// What the picker asks of the app.
pub struct Hooks {
    /// A color was picked: copy it in the chosen format and remember it.
    pub picked: Box<dyn Fn(Rgb)>,
    /// Copy this text.
    pub copy: Box<dyn Fn(&str)>,
    /// Recent colors, newest first ("#RRGGBB").
    pub history: Box<dyn Fn() -> Vec<String>>,
    pub format: Box<dyn Fn() -> Format>,
    pub dark: bool,
}

struct Picking {
    tip: PickTip,
    _hook: PickHook,
    _timer: slint::Timer,
}

struct Card {
    card: PickCard,
    _watch: slint::Timer,
}

thread_local! {
    static PICKING: RefCell<Option<Picking>> = const { RefCell::new(None) };
    static CARD: RefCell<Option<Card>> = const { RefCell::new(None) };
}

/// The pill sits this far below-right of the pointer, in physical pixels.
const OFFSET: i32 = 22;
const FORMATS: [Format; 3] = [Format::Hex, Format::Rgb, Format::Hsl];

pub fn start(hooks: Rc<Hooks>) {
    if PICKING.with(|p| p.borrow().is_some()) {
        return;
    }
    close_card();
    let (hook, inputs) = match PickHook::start() {
        Ok(started) => started,
        Err(err) => {
            elog!("color picker: cannot watch the mouse: {err}");
            return;
        }
    };
    let tip = match PickTip::new() {
        Ok(tip) => tip,
        Err(err) => {
            elog!("color picker: {err}");
            return;
        }
    };
    let current = Rc::new(Cell::new(None::<Rgb>));
    follow(&tip, &current);
    if let Err(err) = tip.show() {
        elog!("color picker: cannot show: {err}");
        return;
    }
    if let Some(hwnd) = hwnd_of(tip.window()) {
        zeta_win::fluent::make_overlay(hwnd);
        zeta_win::island::set_click_through(hwnd, true);
    }
    let timer = slint::Timer::default();
    let weak = tip.as_weak();
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(16),
        move || {
            let Some(tip) = weak.upgrade() else { return };
            follow(&tip, &current);
            while let Ok(input) = inputs.try_recv() {
                match input {
                    PickInput::Nudge(..) => follow(&tip, &current),
                    PickInput::Cancel => stop_picking(),
                    PickInput::Pick => {
                        stop_picking();
                        if let Some(color) = current.get() {
                            (hooks.picked)(color);
                            open_card(color, hooks.clone());
                        }
                    }
                }
            }
        },
    );
    PICKING.with(|p| {
        *p.borrow_mut() = Some(Picking {
            tip,
            _hook: hook,
            _timer: timer,
        })
    });
}

/// Move the pill by the pointer and show the color under it.
fn follow(tip: &PickTip, current: &Cell<Option<Rgb>>) {
    let (cx, cy) = zeta_win::island::cursor();
    if let Some((r, g, b)) = zeta_win::screen::pixel(cx, cy) {
        let color = Rgb { r, g, b };
        if current.get() != Some(color) {
            current.set(Some(color));
            tip.set_swatch(slint::Color::from_rgb_u8(r, g, b));
            tip.set_label(color.hex().into());
        }
    }
    let scale = tip.window().scale_factor();
    let (w, h) = ((148.0 * scale) as i32, (44.0 * scale) as i32);
    let (x, y) = place((cx, cy), (w, h), OFFSET);
    tip.window()
        .set_position(slint::PhysicalPosition::new(x, y));
}

/// Below-right of `at`, flipped to stay on its monitor's work area.
fn place(at: (i32, i32), size: (i32, i32), offset: i32) -> (i32, i32) {
    let (mut x, mut y) = (at.0 + offset, at.1 + offset);
    if let Some(monitor) = zeta_win::island::monitor_at(at.0, at.1) {
        let work = monitor.work;
        if x + size.0 > work.right {
            x = at.0 - offset - size.0;
        }
        if y + size.1 > work.bottom {
            y = at.1 - offset - size.1;
        }
        x = x.clamp(work.left, (work.right - size.0).max(work.left));
        y = y.clamp(work.top, (work.bottom - size.1).max(work.top));
    }
    (x, y)
}

/// Unhook and hide the pill, after the timer tick that asked returns.
fn stop_picking() {
    slint::Timer::single_shot(Duration::ZERO, || {
        if let Some(picking) = PICKING.with(|p| p.borrow_mut().take()) {
            let _ = picking.tip.hide();
        }
    });
}

fn close_card() {
    if let Some(card) = CARD.with(|c| c.borrow_mut().take()) {
        let _ = card.card.hide();
    }
}

fn close_card_later() {
    slint::Timer::single_shot(Duration::ZERO, close_card);
}

fn rows(color: Rgb) -> Vec<FormatRow> {
    FORMATS
        .iter()
        .map(|f| FormatRow {
            name: match f {
                Format::Hex => "HEX",
                Format::Rgb => "RGB",
                Format::Hsl => "HSL",
            }
            .into(),
            value: color.text(*f).into(),
        })
        .collect()
}

fn recent(history: &[String]) -> Vec<Rgb> {
    history
        .iter()
        .filter_map(|h| Rgb::parse_hex(h))
        .take(8)
        .collect()
}

fn show_color(card: &PickCard, color: Rgb) {
    card.set_swatch(slint::Color::from_rgb_u8(color.r, color.g, color.b));
    card.set_rows(slint::ModelRc::new(slint::VecModel::from(rows(color))));
}

/// The card, without showing it.
fn build_card(
    color: Rgb,
    format: Format,
    history: &[String],
    dark: bool,
) -> Result<PickCard, slint::PlatformError> {
    let card = PickCard::new()?;
    card.set_dark(dark);
    show_color(&card, color);
    let colors: Vec<slint::Color> = recent(history)
        .iter()
        .map(|c| slint::Color::from_rgb_u8(c.r, c.g, c.b))
        .collect();
    card.set_recent(slint::ModelRc::new(slint::VecModel::from(colors)));
    card.set_copied(
        FORMATS
            .iter()
            .position(|f| *f == format)
            .map_or(-1, |i| i as i32),
    );
    Ok(card)
}

fn open_card(color: Rgb, hooks: Rc<Hooks>) {
    let history = (hooks.history)();
    let card = match build_card(color, (hooks.format)(), &history, hooks.dark) {
        Ok(card) => card,
        Err(err) => {
            elog!("color picker: {err}");
            return;
        }
    };
    let weak = card.as_weak();
    let h = hooks.clone();
    card.on_copy(move |i| {
        let Some(card) = weak.upgrade() else { return };
        if let Some(row) = card.get_rows().row_data(i as usize) {
            (h.copy)(&row.value);
            card.set_copied(i);
        }
    });
    let weak = card.as_weak();
    let colors = recent(&history);
    card.on_recall(move |i| {
        let Some(card) = weak.upgrade() else { return };
        if let Some(color) = colors.get(i as usize) {
            show_color(&card, *color);
            card.set_copied(-1);
        }
    });
    let h = hooks.clone();
    card.on_again(move || {
        close_card_later();
        let h = h.clone();
        // After the click that asked has been released.
        slint::Timer::single_shot(Duration::from_millis(150), move || start(h));
    });
    card.on_dismiss(close_card_later);

    let (cx, cy) = zeta_win::island::cursor();
    let scale = card.window().scale_factor();
    let height = if history.is_empty() { 206.0 } else { 246.0 };
    let (x, y) = place(
        (cx, cy),
        ((300.0 * scale) as i32, (height * scale) as i32),
        12,
    );
    card.window()
        .set_position(slint::PhysicalPosition::new(x, y));
    if let Err(err) = card.show() {
        elog!("color picker: cannot show the card: {err}");
        return;
    }
    let hwnd = hwnd_of(card.window());
    if let Some(hwnd) = hwnd {
        zeta_win::fluent::make_popup(hwnd);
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
            if zeta_win::fluent::foreground_window() == Some(hwnd) {
                seen.set(true);
            } else if seen.get() {
                close_card_later();
            }
        },
    );
    CARD.with(|c| {
        *c.borrow_mut() = Some(Card {
            card,
            _watch: watch,
        })
    });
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

/// `zeta --picker-smoke`: the pill and the card off-screen and without
/// focus; saves PNGs and checks that clicking a row copies its text. Never
/// watches the mouse, reads the screen or writes the clipboard.
pub fn smoke(data_root: &std::path::Path) -> i32 {
    use slint::platform::{PointerEventButton, WindowEvent};
    let selected = slint::BackendSelector::new()
        .backend_name("winit".into())
        .with_winit_window_attributes_hook(|attributes| attributes.with_active(false))
        .select();
    if let Err(err) = selected {
        elog!("picker-smoke: no winit backend: {err}");
        return 1;
    }
    let color = Rgb {
        r: 58,
        g: 123,
        b: 213,
    };
    let dir = data_root.join("ui-smoke");
    let failed = Rc::new(Cell::new(false));
    let tip = match PickTip::new() {
        Ok(tip) => tip,
        Err(err) => {
            elog!("picker-smoke: {err}");
            return 1;
        }
    };
    tip.set_swatch(slint::Color::from_rgb_u8(color.r, color.g, color.b));
    tip.set_label(color.hex().into());
    let history = vec![
        "#3A7BD5".to_string(),
        "#E94B3C".into(),
        "#2ECC71".into(),
        "#1A1A2E".into(),
    ];
    let card = match build_card(color, Format::Hex, &history, true) {
        Ok(card) => card,
        Err(err) => {
            elog!("picker-smoke: {err}");
            return 1;
        }
    };
    let copied = Rc::new(RefCell::new(Vec::<String>::new()));
    let (weak, c) = (card.as_weak(), copied.clone());
    card.on_copy(move |i| {
        if let Some(card) = weak.upgrade()
            && let Some(row) = card.get_rows().row_data(i as usize)
        {
            c.borrow_mut().push(row.value.to_string());
            card.set_copied(i);
        }
    });
    for window in [tip.window(), card.window()] {
        window.set_position(slint::PhysicalPosition::new(-4000, -4000));
    }
    if tip.show().is_err() || card.show().is_err() {
        elog!("picker-smoke: cannot show");
        return 1;
    }
    let f = failed.clone();
    let (tip_weak, card_weak) = (tip.as_weak(), card.as_weak());
    slint::Timer::single_shot(Duration::from_millis(400), move || {
        let (Some(tip), Some(card)) = (tip_weak.upgrade(), card_weak.upgrade()) else {
            return;
        };
        // Click the RGB row: 14 padding + 40 header + 10 gap + 36 row + 10 gap.
        let w = card.window();
        let at = slint::LogicalPosition::new(150.0, 14.0 + 40.0 + 10.0 + 36.0 + 10.0 + 18.0);
        w.dispatch_event(WindowEvent::PointerMoved { position: at });
        w.dispatch_event(WindowEvent::PointerPressed {
            position: at,
            button: PointerEventButton::Left,
        });
        w.dispatch_event(WindowEvent::PointerReleased {
            position: at,
            button: PointerEventButton::Left,
        });
        for (window, name) in [
            (tip.window(), "picker-tip.png"),
            (card.window(), "picker-card.png"),
        ] {
            let path = dir.join(name);
            match window
                .take_snapshot()
                .map_err(|err| err.to_string())
                .and_then(|shot| crate::save_png(&path, &shot))
            {
                Ok(()) => out!("picker-smoke: {}", path.display()),
                Err(err) => {
                    elog!("picker-smoke: {err}");
                    f.set(true);
                }
            }
        }
        let seen = copied.borrow().clone();
        if seen == ["rgb(58, 123, 213)"] {
            out!("picker-check copy-row: ok");
        } else {
            elog!("picker-check copy-row: saw {seen:?}");
            f.set(true);
        }
        let _ = slint::quit_event_loop();
    });
    if let Err(err) = slint::run_event_loop() {
        elog!("picker-smoke: {err}");
        return 1;
    }
    i32::from(failed.get())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_cover_every_format() {
        let r = rows(Rgb { r: 6, g: 6, b: 6 });
        let values: Vec<String> = r.iter().map(|r| r.value.to_string()).collect();
        assert_eq!(values, ["#060606", "rgb(6, 6, 6)", "hsl(0, 0%, 2%)"]);
        assert_eq!(
            recent(&["#ZZ".into(), "#010203".into()]),
            [Rgb { r: 1, g: 2, b: 3 }]
        );
    }
}
