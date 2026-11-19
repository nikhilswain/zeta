// SPDX-License-Identifier: GPL-3.0-or-later
//! Screen recorder: the shortcut freezes the monitor under the pointer to
//! pick an area (or a click, for all of it), then records it to an MP4 in
//! Videos\Captures until Stop or the shortcut again. A small pill, left out
//! of the video, shows the time; the finished file can go to the clipboard.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use zeta_settings::Settings;
use zeta_ui::slint::{self, ComponentHandle};
use zeta_ui::{RecordPill, TextGrab};
use zeta_win::recorder::Recording;
use zeta_win::screen::Shot;

use crate::text_grab::{self, Area};

const HINT: &str = "Drag around the area to record, or click for the whole screen  ·  Esc cancels";
const FPS: u32 = 30;
/// Time for the frozen picture to leave the screen before frames are taken.
const SETTLE_MS: u64 = 150;

#[derive(Debug, Clone, Copy)]
struct Options {
    dark: bool,
    copy: bool,
    pointer: bool,
}

struct Picking {
    window: TextGrab,
    shot: Shot,
    came_from: Option<isize>,
    options: Options,
}

struct Active {
    recording: Recording,
    pill: RecordPill,
    _ticker: slint::Timer,
    /// Left, top and width of the monitor, for the pills.
    spot: (i32, i32, i32),
    options: Options,
}

thread_local! {
    static PICK: RefCell<Option<Picking>> = const { RefCell::new(None) };
    static ACTIVE: RefCell<Option<Active>> = const { RefCell::new(None) };
    static SAVING: RefCell<Option<RecordPill>> = const { RefCell::new(None) };
    static STARTED: Cell<Option<Instant>> = const { Cell::new(None) };
}

/// "0:07", "12:30", "1:02:03".
fn clock(seconds: u64) -> String {
    let (h, m, s) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

fn go_back(came_from: Option<isize>) {
    if let Some(hwnd) = came_from {
        zeta_win::fluent::bring_forward(zeta_win::HWND(hwnd as *mut _));
    }
}

/// Where the next recording goes: Videos\Captures (made when missing),
/// named by the time.
fn next_path() -> Option<PathBuf> {
    let folder = zeta_win::captures_folder()?;
    std::fs::create_dir_all(&folder).ok()?;
    let now = crate::workspace::now();
    let stamp = zeta_markup::stamp(now.unix + i64::from(now.offset));
    Some(folder.join(format!("Recording {stamp}.mp4")))
}

/// The folder recordings go to, for the settings page.
pub fn folder() -> String {
    zeta_win::captures_folder().map_or_else(String::new, |f| f.display().to_string())
}

/// A recording is under way.
pub fn active() -> bool {
    ACTIVE.with(|a| a.borrow().is_some())
}

/// The shortcut: stop a recording under way, cancel a pick, or start one.
pub fn toggle(settings: &Settings, dark: bool) {
    if ACTIVE.with(|a| a.borrow().is_some()) {
        stop();
        return;
    }
    if PICK.with(|p| p.borrow().is_some()) {
        close_pick(true);
        return;
    }
    if SAVING.with(|s| s.borrow().is_some()) {
        return;
    }
    let options = Options {
        dark,
        copy: settings.recorder.copy,
        pointer: settings.recorder.pointer,
    };
    let came_from = zeta_win::fluent::foreground_window().map(|hwnd| hwnd.0 as isize);
    let Some(shot) = text_grab::capture("recorder") else {
        return;
    };
    let window = match text_grab::build(&shot, Some(HINT), picked, || close_pick(true)) {
        Ok(window) => window,
        Err(err) => {
            elog!("recorder: {err}");
            return;
        }
    };
    if !text_grab::show_picker(&window, &shot, "recorder") {
        return;
    }
    PICK.with(|p| {
        *p.borrow_mut() = Some(Picking {
            window,
            shot,
            came_from,
            options,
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
    let job = PICK.with(|p| {
        let p = p.borrow();
        let p = p.as_ref()?;
        let shot = &p.shot;
        let scale = p.window.window().scale_factor();
        // A click without a drag records the whole screen.
        let area = text_grab::area(x, y, w, h, scale, shot.width, shot.height).unwrap_or(Area {
            x: 0,
            y: 0,
            w: shot.width,
            h: shot.height,
        });
        let rect = (
            shot.left + area.x as i32,
            shot.top + area.y as i32,
            area.w as i32,
            area.h as i32,
        );
        Some((
            rect,
            (shot.left, shot.top, shot.width as i32),
            p.came_from,
            p.options,
        ))
    });
    let Some((rect, spot, came_from, options)) = job else {
        return;
    };
    close_pick(true);
    slint::Timer::single_shot(Duration::from_millis(SETTLE_MS), move || {
        begin(rect, spot, came_from, options);
    });
}

fn make_pill(dark: bool) -> Result<RecordPill, slint::PlatformError> {
    let pill = RecordPill::new()?;
    pill.set_dark(dark);
    pill.on_stop(stop);
    Ok(pill)
}

fn begin(
    rect: (i32, i32, i32, i32),
    spot: (i32, i32, i32),
    came_from: Option<isize>,
    options: Options,
) {
    let (left, top, width) = spot;
    let Some(path) = next_path() else {
        text_grab::toast(
            "Could not record",
            "Videos\\Captures is not available",
            false,
            spot,
            options.dark,
        );
        return;
    };
    let recording = match zeta_win::recorder::start(rect, FPS, options.pointer, path) {
        Ok(recording) => recording,
        Err(err) => {
            elog!("recorder: cannot start: {err}");
            text_grab::toast(
                "Could not record",
                &err.to_string(),
                false,
                spot,
                options.dark,
            );
            return;
        }
    };
    out!(
        "recorder: recording {}x{} at {},{}",
        rect.2,
        rect.3,
        rect.0,
        rect.1
    );
    let pill = match make_pill(options.dark) {
        Ok(pill) => pill,
        Err(err) => {
            elog!("recorder: {err}");
            let _ = recording.stop();
            return;
        }
    };
    let scale = pill.window().scale_factor();
    pill.window().set_position(slint::PhysicalPosition::new(
        left + (width - (220.0 * scale) as i32) / 2,
        top + (12.0 * scale) as i32,
    ));
    if let Err(err) = pill.show() {
        elog!("recorder: cannot show: {err}");
    }
    if let Some(hwnd) = crate::launcher::hwnd_of(pill.window()) {
        zeta_win::fluent::make_overlay(hwnd);
        zeta_win::fluent::exclude_from_capture(hwnd);
    }
    // Showing the pill took the keyboard; hand it back.
    go_back(came_from);
    STARTED.with(|s| s.set(Some(Instant::now())));
    let ticker = slint::Timer::default();
    ticker.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(250),
        || {
            let Some(started) = STARTED.with(Cell::get) else {
                return;
            };
            let shown = clock(started.elapsed().as_secs());
            ACTIVE.with(|a| {
                if let Some(active) = a.borrow().as_ref() {
                    active.pill.set_elapsed(shown.into());
                }
            });
        },
    );
    ACTIVE.with(|a| {
        *a.borrow_mut() = Some(Active {
            recording,
            pill,
            _ticker: ticker,
            spot,
            options,
        })
    });
}

/// Stop recording; the file is finished on a worker thread.
pub fn stop() {
    let Some(active) = ACTIVE.with(|a| a.borrow_mut().take()) else {
        return;
    };
    STARTED.with(|s| s.set(None));
    active.pill.set_saving(true);
    let Active {
        recording,
        pill,
        spot,
        options,
        ..
    } = active;
    SAVING.with(|s| *s.borrow_mut() = Some(pill));
    let work = move || {
        let result = recording.stop().map_err(|err| err.to_string());
        let _ = slint::invoke_from_event_loop(move || finished(result, spot, options));
    };
    if let Err(err) = std::thread::Builder::new()
        .name("zeta-recorder-stop".into())
        .spawn(work)
    {
        elog!("recorder: cannot stop: {err}");
    }
}

fn finished(
    result: Result<zeta_win::recorder::Summary, String>,
    spot: (i32, i32, i32),
    options: Options,
) {
    if let Some(pill) = SAVING.with(|s| s.borrow_mut().take()) {
        let _ = pill.hide();
    }
    let summary = match result {
        Ok(summary) => summary,
        Err(err) => {
            elog!("recorder: {err}");
            text_grab::toast(
                "Could not save the recording",
                &err,
                false,
                spot,
                options.dark,
            );
            return;
        }
    };
    out!(
        "recorder: saved {} ({} frames, {:.1} s)",
        summary.path.display(),
        summary.frames,
        summary.seconds
    );
    let length = clock(summary.seconds.round() as u64);
    let detail = if options.copy {
        match zeta_win::clipboard::write_files(std::slice::from_ref(&summary.path)) {
            Ok(()) => format!("{length}  ·  copied, paste it into a chat or a folder"),
            Err(err) => {
                elog!("recorder: cannot copy: {err}");
                format!("{length}  ·  in Videos\\Captures")
            }
        }
    } else {
        format!("{length}  ·  in Videos\\Captures")
    };
    text_grab::toast("Recording saved", &detail, true, spot, options.dark);
}

/// `zeta --recorder-smoke`: records about a second of a small area at the
/// top left of the main screen into the data folder, saves its first frame
/// as a PNG and a picture of the pill. Copies nothing.
pub fn smoke(data_root: &Path) -> i32 {
    let selected = slint::BackendSelector::new()
        .backend_name("winit".into())
        .with_winit_window_attributes_hook(|attributes| attributes.with_active(false))
        .select();
    if let Err(err) = selected {
        elog!("recorder-smoke: no winit backend: {err}");
        return 1;
    }
    let dir = data_root.join("ui-smoke");
    let _ = std::fs::create_dir_all(&dir);
    let video = dir.join("recorder.mp4");
    let mut failed = false;
    match zeta_win::recorder::start((0, 0, 480, 270), FPS, true, video.clone()) {
        Ok(recording) => {
            std::thread::sleep(Duration::from_millis(1200));
            match recording.stop() {
                Ok(summary) if summary.frames >= 15 => {
                    out!(
                        "recorder-check record: ok ({} frames, {:.1} s)",
                        summary.frames,
                        summary.seconds
                    )
                }
                Ok(summary) => {
                    elog!("recorder-check record: only {} frames", summary.frames);
                    failed = true;
                }
                Err(err) => {
                    elog!("recorder-check record: {err}");
                    failed = true;
                }
            }
        }
        Err(err) => {
            elog!("recorder-check record: {err}");
            failed = true;
        }
    }
    let frame = zeta_win::recorder::MediaSession::start()
        .and_then(|_session| zeta_win::recorder::first_frame(&video));
    match frame {
        Ok((width, height, rgba)) => {
            let shot = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
                &rgba, width, height,
            );
            let path = dir.join("recorder-frame.png");
            match crate::save_png(&path, &shot) {
                Ok(()) => out!("recorder-smoke: {}", path.display()),
                Err(err) => {
                    elog!("recorder-smoke: {err}");
                    failed = true;
                }
            }
        }
        Err(err) => {
            elog!("recorder-check frame: {err}");
            failed = true;
        }
    }
    let pill = match make_pill(false) {
        Ok(pill) => pill,
        Err(err) => {
            elog!("recorder-smoke: {err}");
            return 1;
        }
    };
    pill.set_elapsed("1:07".into());
    pill.window()
        .set_position(slint::PhysicalPosition::new(-4000, -4000));
    if let Err(err) = pill.show() {
        elog!("recorder-smoke: cannot show: {err}");
        return 1;
    }
    let failed = std::rc::Rc::new(Cell::new(failed));
    let f = failed.clone();
    let weak = pill.as_weak();
    slint::Timer::single_shot(Duration::from_millis(400), move || {
        if let Some(pill) = weak.upgrade() {
            let path = dir.join("recorder-pill.png");
            let saved = pill
                .window()
                .take_snapshot()
                .map_err(|err| err.to_string())
                .and_then(|shot| crate::save_png(&path, &shot));
            match saved {
                Ok(()) => out!("recorder-smoke: {}", path.display()),
                Err(err) => {
                    elog!("recorder-smoke: {err}");
                    f.set(true);
                }
            }
        }
        let _ = slint::quit_event_loop();
    });
    if let Err(err) = slint::run_event_loop_until_quit() {
        elog!("recorder-smoke: {err}");
        return 1;
    }
    i32::from(failed.get())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clocks_read_like_a_stopwatch() {
        assert_eq!(clock(0), "0:00");
        assert_eq!(clock(7), "0:07");
        assert_eq!(clock(750), "12:30");
        assert_eq!(clock(3723), "1:02:03");
    }
}
