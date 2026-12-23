// SPDX-License-Identifier: GPL-3.0-or-later
//! Displays' work off the UI thread: one worker talks to the monitors, so
//! slow DDC/CI calls never queue up behind a dragged slider.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Mutex, OnceLock, mpsc};

use zeta_settings::DisplaySettings;
use zeta_ui::flyout::Screen;
use zeta_ui::window::{DisplayControl, DisplayView, DisplaysAction, DisplaysNews, ListView};
use zeta_win::displays::{self, Choice, Control, Display};

type Sink = Box<dyn Fn(DisplaysNews) + Send>;

fn control(c: DisplayControl) -> Control {
    match c {
        DisplayControl::Brightness => Control::Brightness,
        DisplayControl::Contrast => Control::Contrast,
        DisplayControl::Volume => Control::Volume,
        DisplayControl::Mute => Control::Mute,
        DisplayControl::Mode => Control::Mode,
        DisplayControl::Color => Control::Color,
        DisplayControl::Input => Control::Input,
    }
}

/// Names for a list's values; the ones only the maker knows are numbered.
fn list(control: Control, choice: &Choice, unknown: &str) -> ListView {
    let mut n = 0;
    ListView {
        labels: choice
            .values
            .iter()
            .map(|v| match displays::value_name(control, *v) {
                Some(name) => name.to_string(),
                None => {
                    n += 1;
                    format!("{unknown} {n}")
                }
            })
            .collect(),
        values: choice.values.clone(),
        now: choice
            .now
            .and_then(|now| choice.values.iter().position(|v| *v == now)),
    }
}

static KNOWN: Mutex<DisplaySettings> = Mutex::new(DisplaySettings {
    mode_names: BTreeMap::new(),
    last_mode: BTreeMap::new(),
});

/// Take the owner's mode names and last picks from the settings.
pub fn know(settings: &DisplaySettings) {
    let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    if *known != *settings {
        *known = settings.clone();
    }
}

pub fn mode_key(monitor: &str, value: u32) -> String {
    format!("{monitor}/{value}")
}

/// What to call each picture mode: the owner's name, else the standard
/// one, else a number that stays put when others are named.
pub fn mode_labels(monitor: &str, values: &[u32]) -> Vec<String> {
    let known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    let mut n = 0;
    values
        .iter()
        .map(|v| {
            let standard = displays::value_name(Control::Mode, *v);
            if standard.is_none() {
                n += 1;
            }
            match (known.mode_names.get(&mode_key(monitor, *v)), standard) {
                (Some(name), _) => name.clone(),
                (None, Some(name)) => name.to_string(),
                (None, None) => format!("Mode {n}"),
            }
        })
        .collect()
}

pub fn view(d: &Display) -> DisplayView {
    let level = |l: Option<displays::Level>| l.map(|l| (l.now, l.max));
    DisplayView {
        name: d.name.clone(),
        built_in: d.built_in,
        brightness: level(d.brightness),
        contrast: level(d.contrast),
        volume: level(d.volume),
        muted: d.muted,
        mode: ListView {
            labels: mode_labels(&d.name, &d.mode.values),
            values: d.mode.values.clone(),
            now: d
                .mode
                .now
                .or_else(|| {
                    let known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
                    known.last_mode.get(&d.name).copied()
                })
                .and_then(|now| d.mode.values.iter().position(|v| *v == now)),
        },
        color: list(Control::Color, &d.color, "Preset"),
        input: list(Control::Input, &d.input, "Input"),
    }
}

static LAST: Mutex<Vec<DisplayView>> = Mutex::new(Vec::new());

fn read() -> Vec<DisplayView> {
    let views: Vec<DisplayView> = displays::read().iter().map(view).collect();
    *LAST.lock().unwrap_or_else(|e| e.into_inner()) = views.clone();
    views
}

/// The screens with a brightness to set, for the tray flyout.
pub fn dimmable(views: &[DisplayView]) -> Vec<Screen> {
    views
        .iter()
        .enumerate()
        .filter_map(|(index, d)| {
            let (now, max) = d.brightness?;
            Some(Screen {
                index,
                name: d.name.clone(),
                now,
                max,
            })
        })
        .collect()
}

/// What the last read found; empty before the first.
pub fn last() -> Vec<DisplayView> {
    LAST.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

fn worker() -> &'static Mutex<mpsc::Sender<(DisplaysAction, Sink)>> {
    static WORKER: OnceLock<Mutex<mpsc::Sender<(DisplaysAction, Sink)>>> = OnceLock::new();
    WORKER.get_or_init(|| {
        let (send, receive) = mpsc::channel::<(DisplaysAction, Sink)>();
        let _ = std::thread::Builder::new()
            .name("zeta-displays".into())
            .spawn(move || {
                while let Ok(first) = receive.recv() {
                    // Everything that piled up: only the last value of each
                    // control is worth sending.
                    let mut jobs = vec![first];
                    jobs.extend(receive.try_iter());
                    let Some((_, sink)) = jobs.last() else {
                        continue;
                    };
                    let mut sets: HashMap<(usize, DisplayControl), u32> = HashMap::new();
                    let mut reread = false;
                    for (job, _) in &jobs {
                        match *job {
                            DisplaysAction::Read => reread = true,
                            DisplaysAction::Set {
                                index,
                                control,
                                value,
                            } => {
                                sets.insert((index, control), value);
                            }
                        }
                    }
                    for ((index, what), value) in sets {
                        match displays::set(index, control(what), value) {
                            Ok(()) => {
                                out!("displays: screen {index} {what:?} = {value}");
                                if what == DisplayControl::Brightness
                                    && let Some(d) = LAST
                                        .lock()
                                        .unwrap_or_else(|e| e.into_inner())
                                        .get_mut(index)
                                    && let Some(level) = d.brightness.as_mut()
                                {
                                    level.0 = value;
                                    if level.1 != 0 {
                                        crate::activity::level(
                                            "\u{E706}",
                                            value as f32 / level.1 as f32,
                                        );
                                    }
                                }
                            }
                            Err(why) => {
                                elog!("displays: screen {index} {what:?}: {why}");
                                sink(DisplaysNews::Failed(why));
                                reread = true;
                            }
                        }
                        // A preset moves the sliders too.
                        reread |= matches!(what, DisplayControl::Mode | DisplayControl::Color);
                    }
                    if reread {
                        sink(DisplaysNews::Listed(read()));
                    }
                }
            });
        Mutex::new(send)
    })
}

pub fn submit(action: DisplaysAction, sink: impl Fn(DisplaysNews) + Send + 'static) {
    let _ = worker()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .send((action, Box::new(sink)));
}

/// `zeta --displays`: print each screen and what can be changed. Changes
/// nothing.
pub fn print() -> i32 {
    for d in read() {
        out!("{}{}", d.name, if d.built_in { " (built in)" } else { "" });
        for (name, level) in [
            ("brightness", d.brightness),
            ("contrast", d.contrast),
            ("volume", d.volume),
        ] {
            if let Some((now, max)) = level {
                out!("  {name}: {now} of {max}");
            }
        }
        if let Some(muted) = d.muted {
            out!("  muted: {muted}");
        }
        for (name, list) in [("mode", &d.mode), ("colour", &d.color), ("input", &d.input)] {
            if !list.labels.is_empty() {
                let now = list.now.map_or("?", |i| list.labels[i].as_str());
                out!("  {name}: {now}  [{}]", list.labels.join(", "));
            }
        }
    }
    0
}
