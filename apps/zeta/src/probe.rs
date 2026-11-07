// SPDX-License-Identifier: GPL-3.0-or-later
//! `--ui-probe`: proves the tray window still receives hotkeys and UI requests
//! while Slint (winit) owns the thread's message loop.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use zeta_ui::slint;
use zeta_win::{Tray, TrayEvent};

pub fn ui_probe() -> i32 {
    if zeta_win::tray_running() {
        eprintln!("quit the running Zeta first; the probe would talk to it instead");
        return 2;
    }
    let tray = match Tray::window_only() {
        Ok(tray) => Rc::new(RefCell::new(tray)),
        Err(err) => {
            eprintln!("tray window failed: {err}");
            return 1;
        }
    };
    let window = match zeta_ui::SettingsWindow::new() {
        Ok(window) => window,
        Err(err) => {
            eprintln!("slint failed: {err}");
            return 1;
        }
    };

    let seen = Rc::new(RefCell::new(Vec::<TrayEvent>::new()));
    let drain: Rc<dyn Fn()> = {
        let (tray, seen) = (tray.clone(), seen.clone());
        Rc::new(move || seen.borrow_mut().extend(tray.borrow_mut().take_events()))
    };
    // The waker runs inside the tray's window proc, while the tray is
    // mid-dispatch; draining is deferred to the next loop turn.
    tray.borrow_mut().set_waker(Box::new(move || {
        let drain = drain.clone();
        slint::Timer::single_shot(Duration::ZERO, move || drain());
    }));

    let poke = tray.clone();
    slint::Timer::single_shot(Duration::from_millis(300), move || {
        poke.borrow().simulate_hotkey(9);
        if !zeta_win::request_ui(Some("home")) {
            eprintln!("request_ui found no tray window");
        }
    });
    slint::Timer::single_shot(Duration::from_millis(1500), move || {
        let _ = slint::quit_event_loop();
    });

    let _keep = window;
    if let Err(err) = slint::run_event_loop_until_quit() {
        eprintln!("event loop failed: {err}");
        return 1;
    }

    let events = seen.borrow();
    println!("events: {events:?}");
    let hotkey = events.contains(&TrayEvent::Hotkey(9));
    let ui = events.contains(&TrayEvent::ShowSettings(Some("home".into())));
    println!("hotkey delivered: {hotkey}; ui request delivered: {ui}");
    if hotkey && ui { 0 } else { 1 }
}
