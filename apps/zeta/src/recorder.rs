// SPDX-License-Identifier: GPL-3.0-or-later
//! Screen recorder: the shortcut freezes the monitor under the pointer to
//! pick an area (or a click, for all of it), then records it to an MP4 in
//! Videos\Captures until Stop or the shortcut again. A small pill, left out
//! of the video, shows the time; the finished file can go to the clipboard.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::time::Duration;

use zeta_settings::Settings;
use zeta_ui::RecordPill;
use zeta_ui::slint::{self, ComponentHandle};
use zeta_win::recorder::AudioOptions;
use zeta_win::recorder::Recording;

use crate::text_grab;

const FPS: u32 = 30;

#[derive(Debug, Clone, Copy)]
pub(crate) struct Options {
    dark: bool,
    copy: bool,
    pointer: bool,
    pub audio: AudioOptions,
}

impl Options {
    pub fn new(settings: &Settings, dark: bool) -> Self {
        Self {
            dark,
            copy: settings.recorder.copy,
            pointer: settings.recorder.pointer,
            audio: AudioOptions::default(),
        }
    }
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
    static ACTIVE: RefCell<Option<Active>> = const { RefCell::new(None) };
    static SAVING: RefCell<Option<RecordPill>> = const { RefCell::new(None) };
    static STARTING: Cell<bool> = const { Cell::new(false) };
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

pub fn status() -> Option<(bool, String)> {
    ACTIVE.with(|slot| {
        let active = slot.try_borrow().ok()?;
        let item = active.as_ref()?;
        Some((
            item.pill.get_paused(),
            clock(item.recording.elapsed().as_secs()),
        ))
    })
}

/// The shortcut: stop a recording under way, cancel a pick, or start one.
pub fn toggle(settings: &Settings, dark: bool) {
    if ACTIVE.with(|a| a.borrow().is_some()) {
        stop();
        return;
    }
    if available() {
        crate::snap::start(settings, dark, true);
    }
}

pub(crate) fn available() -> bool {
    !active() && !STARTING.with(Cell::get) && SAVING.with(|s| s.borrow().is_none())
}

fn pause() {
    ACTIVE.with(|slot| {
        if let Some(active) = slot.borrow().as_ref() {
            let paused = !active.pill.get_paused();
            active.recording.set_paused(paused);
            active.pill.set_paused(paused);
        }
    });
}

fn make_pill(dark: bool) -> Result<RecordPill, slint::PlatformError> {
    use std::sync::atomic::Ordering;
    crate::island_host::CREATING_OVERLAY.store(true, Ordering::Relaxed);
    let pill = RecordPill::new();
    crate::island_host::CREATING_OVERLAY.store(false, Ordering::Relaxed);
    let pill = pill?;
    pill.set_dark(dark);
    pill.on_stop(stop);
    pill.on_pause(pause);
    Ok(pill)
}

pub(crate) fn begin(rect: (i32, i32, i32, i32), spot: (i32, i32, i32), options: Options) {
    if !available() {
        return;
    }
    STARTING.with(|s| s.set(true));
    // Allow the picker to leave the compositor before sampling the screen.
    slint::Timer::single_shot(Duration::from_millis(80), move || {
        if STARTING.with(|s| s.replace(false)) {
            start_recording(rect, spot, options);
        }
    });
}

fn start_recording(rect: (i32, i32, i32, i32), spot: (i32, i32, i32), options: Options) {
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
    let recording =
        match zeta_win::recorder::start_with_audio(rect, FPS, options.pointer, path, options.audio)
        {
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
    text_grab::prepare_window(&pill, text_grab::Surface::Pill);
    crate::island_host::CREATING_OVERLAY.store(true, std::sync::atomic::Ordering::Relaxed);
    let shown = pill.show();
    crate::island_host::CREATING_OVERLAY.store(false, std::sync::atomic::Ordering::Relaxed);
    if let Err(err) = shown {
        elog!("recorder: cannot show: {err}");
        let _ = recording.stop();
        return;
    }
    let ticker = slint::Timer::default();
    ticker.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(250),
        || {
            let done = ACTIVE.with(|a| {
                let active = a.borrow();
                let Some(active) = active.as_ref() else {
                    return false;
                };
                active
                    .pill
                    .set_elapsed(clock(active.recording.elapsed().as_secs()).into());
                active.recording.finished()
            });
            if done {
                stop();
            }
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
    STARTING.with(|s| s.set(false));
    let Some(active) = ACTIVE.with(|a| a.borrow_mut().take()) else {
        return;
    };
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
        finished(
            Err(format!("Could not finish recording: {err}")),
            spot,
            options,
        );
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
pub fn smoke(data_root: &Path, pill_only: bool) -> i32 {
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
    let mut failed = false;
    if !pill_only {
        let video = dir.join("recorder.mp4");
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
    }
    let pill = match make_pill(false) {
        Ok(pill) => pill,
        Err(err) => {
            elog!("recorder-smoke: {err}");
            return 1;
        }
    };
    let stopped = std::rc::Rc::new(Cell::new(false));
    let stop_click = stopped.clone();
    pill.on_stop(move || stop_click.set(true));
    let toggle = pill.as_weak();
    pill.on_pause(move || {
        if let Some(pill) = toggle.upgrade() {
            pill.set_paused(!pill.get_paused());
        }
    });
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
            let click = |x| {
                use slint::platform::{PointerEventButton, WindowEvent};
                let position = slint::LogicalPosition::new(x, 22.0);
                let button = PointerEventButton::Left;
                pill.window()
                    .dispatch_event(WindowEvent::PointerPressed { position, button });
                pill.window()
                    .dispatch_event(WindowEvent::PointerReleased { position, button });
            };
            click(153.0);
            let paused = pill.get_paused();
            click(153.0);
            click(197.0);
            if paused && !pill.get_paused() && stopped.get() {
                out!("recorder-check pause-resume-stop: ok");
            } else {
                elog!("recorder-check pause-resume-stop: failed");
                f.set(true);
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
