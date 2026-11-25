// SPDX-License-Identifier: GPL-3.0-or-later
//! The Displays page's state and callbacks. Reading and changing monitors
//! runs on a thread in the app and reports through
//! [`SettingsUi::displays_sink`].

use std::cell::RefCell;
use std::rc::Rc;

use slint::{ComponentHandle, Weak};

use super::{SettingsUi, model};
use crate::{DisplayData, Displays, SettingsWindow};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DisplayControl {
    Brightness,
    Contrast,
    Volume,
    Mute,
    Mode,
    Color,
    Input,
}

/// A list control: what each choice is called, its value on the monitor,
/// and which one is set, when the monitor says.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ListView {
    pub labels: Vec<String>,
    pub values: Vec<u32>,
    pub now: Option<usize>,
}

/// One screen; a slider is (value, top value).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DisplayView {
    pub name: String,
    pub built_in: bool,
    pub brightness: Option<(u32, u32)>,
    pub contrast: Option<(u32, u32)>,
    pub volume: Option<(u32, u32)>,
    pub muted: Option<bool>,
    pub mode: ListView,
    pub color: ListView,
    pub input: ListView,
}

/// What the Displays page asks of the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DisplaysAction {
    Read,
    Set {
        index: usize,
        control: DisplayControl,
        value: u32,
    },
}

/// News from the monitor thread; sent from any thread.
#[derive(Debug, Clone)]
pub enum DisplaysNews {
    Listed(Vec<DisplayView>),
    /// A change the monitor refused, and why.
    Failed(String),
}

#[derive(Default)]
struct State {
    items: Vec<DisplayView>,
    loading: bool,
    listed: bool,
    /// The page is on show; coming back to it asks the screens again.
    shown: bool,
    /// Sample screens are on show: no monitor is ever asked.
    sample: bool,
    status: String,
    /// An input switch waiting for a yes: (screen, position in the list).
    pending: Option<(usize, usize)>,
    window: Option<Weak<SettingsWindow>>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::default();
}

fn row(d: &DisplayView) -> DisplayData {
    let level = |l: Option<(u32, u32)>| l.map_or((0, 100), |(now, max)| (now as i32, max as i32));
    let labels = |l: &ListView| model(l.labels.iter().map(|s| s.as_str().into()).collect());
    let at = |l: &ListView| l.now.map_or(-1, |i| i as i32);
    let (brightness, brightness_max) = level(d.brightness);
    let (contrast, contrast_max) = level(d.contrast);
    let (volume, volume_max) = level(d.volume);
    let any = d.brightness.is_some()
        || d.contrast.is_some()
        || d.volume.is_some()
        || !d.mode.values.is_empty()
        || !d.color.values.is_empty()
        || !d.input.values.is_empty();
    DisplayData {
        name: d.name.as_str().into(),
        detail: if !any {
            "This screen does not accept changes from the PC".into()
        } else if d.built_in {
            "This PC's own screen".into()
        } else {
            "External monitor".into()
        },
        has_brightness: d.brightness.is_some(),
        brightness,
        brightness_max,
        has_contrast: d.contrast.is_some(),
        contrast,
        contrast_max,
        has_volume: d.volume.is_some(),
        volume,
        volume_max,
        has_mute: d.muted.is_some(),
        muted: d.muted == Some(true),
        modes: labels(&d.mode),
        mode: at(&d.mode),
        colors: labels(&d.color),
        color: at(&d.color),
        inputs: labels(&d.input),
        input: at(&d.input),
    }
}

fn show(window: &SettingsWindow, s: &State) {
    let g = window.global::<Displays>();
    g.set_rows(model(s.items.iter().map(row).collect()));
    g.set_loading(s.loading);
    g.set_status(
        if s.loading && s.items.is_empty() {
            "Asking your screens what they can do\u{2026}"
        } else if !s.status.is_empty() {
            s.status.as_str()
        } else if s.listed && s.items.is_empty() {
            "No screens found."
        } else {
            ""
        }
        .into(),
    );
}

/// Change the state; redraw the page only when `redraw` (a slider being
/// dragged must not have its row replaced under the pointer).
fn update(redraw: bool, change: impl FnOnce(&mut State)) {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        change(&mut s);
        if redraw && let Some(window) = s.window.clone().and_then(|w| w.upgrade()) {
            show(&window, &s);
        }
    });
}

fn list_of(d: &mut DisplayView, control: DisplayControl) -> Option<&mut ListView> {
    match control {
        DisplayControl::Mode => Some(&mut d.mode),
        DisplayControl::Color => Some(&mut d.color),
        DisplayControl::Input => Some(&mut d.input),
        _ => None,
    }
}

/// Note a change in the state and say what to send to the monitor.
fn picked(s: &mut State, index: usize, control: DisplayControl, value: i32) -> Option<u32> {
    let d = s.items.get_mut(index)?;
    let value = u32::try_from(value).ok()?;
    let slide = |level: &mut Option<(u32, u32)>| {
        let (now, max) = level.as_mut()?;
        *now = value.min(*max);
        Some(*now)
    };
    match control {
        DisplayControl::Brightness => slide(&mut d.brightness),
        DisplayControl::Contrast => slide(&mut d.contrast),
        DisplayControl::Volume => slide(&mut d.volume),
        DisplayControl::Mute => {
            d.muted = Some(value == 1);
            Some(value)
        }
        _ => {
            let list = list_of(d, control)?;
            let sent = *list.values.get(value as usize)?;
            list.now = Some(value as usize);
            Some(sent)
        }
    }
}

fn control_of(key: &str) -> Option<DisplayControl> {
    Some(match key {
        "brightness" => DisplayControl::Brightness,
        "contrast" => DisplayControl::Contrast,
        "volume" => DisplayControl::Volume,
        "mute" => DisplayControl::Mute,
        "mode" => DisplayControl::Mode,
        "color" => DisplayControl::Color,
        "input" => DisplayControl::Input,
        _ => return None,
    })
}

impl SettingsUi {
    /// Where the monitor thread sends its news.
    pub fn displays_sink(&self) -> impl Fn(DisplaysNews) + Send + Clone + 'static {
        |news| {
            let _ = slint::invoke_from_event_loop(move || {
                update(true, |s| match news {
                    DisplaysNews::Listed(items) => {
                        s.items = items;
                        s.loading = false;
                        s.listed = true;
                    }
                    DisplaysNews::Failed(why) => s.status = why,
                })
            });
        }
    }

    /// True once, the first time the page needs its screens.
    pub fn displays_wants_read(&self) -> bool {
        let mut wants = false;
        // Asked on every refresh: a redraw here would rebuild the rows and
        // pull a slider out of the hand dragging it.
        update(false, |s| {
            if !s.listed && !s.loading {
                s.loading = true;
                wants = true;
            }
        });
        if wants {
            update(true, |_| {});
        }
        wants
    }

    /// Tell the page whether it is on show. True when it has just come
    /// back: its sliders are redrawn from `known` (what was last set, here
    /// or in the tray flyout) and the screens should be asked again.
    pub fn displays_visited(
        &self,
        showing: bool,
        known: impl FnOnce() -> Vec<DisplayView>,
    ) -> bool {
        let mut back = false;
        update(false, |s| {
            back = showing && !s.shown && s.listed && !s.sample;
            s.shown = showing;
        });
        if back {
            update(true, |s| {
                let known = known();
                if known.len() == s.items.len() {
                    s.items = known;
                }
            });
        }
        back
    }

    /// Sample screens for the screenshot run.
    pub fn smoke_displays(&self, items: Vec<DisplayView>) {
        update(true, |s| {
            s.items = items;
            s.listed = true;
            s.loading = false;
            s.sample = true;
        });
    }

    /// `f(monitor, values, value, name)`: the mode `value` of `monitor` gets
    /// a name ("" takes it away); `f` answers with the labels for `values`.
    pub fn on_display_rename(&self, f: impl Fn(&str, &[u32], u32, &str) -> Vec<String> + 'static) {
        self.window
            .global::<Displays>()
            .on_rename(move |index, name| {
                update(true, |s| {
                    let Some(d) = s.items.get_mut(index.max(0) as usize) else {
                        return;
                    };
                    let Some(value) = d.mode.now.and_then(|at| d.mode.values.get(at)) else {
                        return;
                    };
                    let labels = f(&d.name, &d.mode.values, *value, name.trim());
                    if labels.len() == d.mode.values.len() {
                        d.mode.labels = labels;
                    }
                });
            });
    }

    pub fn on_displays(&self, f: impl Fn(DisplaysAction) + 'static) {
        let g = self.window.global::<Displays>();
        update(false, |s| {
            s.window = Some(self.window.as_weak());
            s.shown = false;
        });
        let f = Rc::new(f);
        let h = f.clone();
        g.on_refresh(move || {
            update(true, |s| {
                s.loading = true;
                s.status.clear();
            });
            h(DisplaysAction::Read);
        });
        let h = f.clone();
        let weak = self.window.as_weak();
        g.on_set(move |index, what, value| {
            let (Ok(index), Some(control)) = (usize::try_from(index), control_of(&what)) else {
                return;
            };
            if control == DisplayControl::Input {
                // Switching input takes the picture away: ask first.
                let Some(window) = weak.upgrade() else { return };
                update(false, |s| {
                    let Some(name) = s
                        .items
                        .get(index)
                        .and_then(|d| d.input.labels.get(value.max(0) as usize))
                    else {
                        return;
                    };
                    window.global::<Displays>().set_confirm(
                        format!(
                            "Switch this monitor to {name}? It will stop showing this PC until you switch back, here or with the monitor's own buttons."
                        )
                        .into(),
                    );
                    s.pending = Some((index, value.max(0) as usize));
                });
                return;
            }
            let mut sent = None;
            // Sliders keep their row; a new mode shows its name to edit.
            update(control == DisplayControl::Mode, |s| {
                s.status.clear();
                sent = picked(s, index, control, value);
            });
            if let Some(value) = sent {
                h(DisplaysAction::Set {
                    index,
                    control,
                    value,
                });
            }
        });
        let weak = self.window.as_weak();
        g.on_answer(move |yes| {
            if let Some(window) = weak.upgrade() {
                window.global::<Displays>().set_confirm("".into());
            }
            let mut act = None;
            // Redraw either way: a refused pick goes back to what is set.
            update(true, |s| {
                let Some((index, at)) = s.pending.take().filter(|_| yes) else {
                    return;
                };
                if let Some(value) = picked(s, index, DisplayControl::Input, at as i32) {
                    act = Some(DisplaysAction::Set {
                        index,
                        control: DisplayControl::Input,
                        value,
                    });
                }
            });
            if let Some(act) = act {
                f(act);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn acer() -> DisplayView {
        DisplayView {
            name: "SA272U P1".into(),
            brightness: Some((80, 100)),
            muted: Some(false),
            input: ListView {
                labels: vec!["DisplayPort".into(), "HDMI".into()],
                values: vec![0x0F, 0x11],
                now: Some(1),
            },
            ..DisplayView::default()
        }
    }

    #[test]
    fn a_pick_becomes_the_monitors_own_value() {
        let mut s = State {
            items: vec![acer()],
            ..State::default()
        };
        assert_eq!(
            picked(&mut s, 0, DisplayControl::Brightness, 250),
            Some(100)
        );
        assert_eq!(s.items[0].brightness, Some((100, 100)));
        assert_eq!(picked(&mut s, 0, DisplayControl::Input, 0), Some(0x0F));
        assert_eq!(s.items[0].input.now, Some(0));
        assert_eq!(picked(&mut s, 0, DisplayControl::Mute, 1), Some(1));
        // Not there on this screen, or no such screen.
        assert_eq!(picked(&mut s, 0, DisplayControl::Contrast, 5), None);
        assert_eq!(picked(&mut s, 0, DisplayControl::Mode, 0), None);
        assert_eq!(picked(&mut s, 3, DisplayControl::Brightness, 5), None);
    }

    #[test]
    fn the_page_asks_before_switching_input() {
        i_slint_backend_testing::init_no_event_loop();
        let ui = SettingsUi::new().expect("window");
        let seen = Rc::new(RefCell::new(Vec::new()));
        let log = seen.clone();
        ui.on_displays(move |action| log.borrow_mut().push(action));
        ui.smoke_displays(vec![acer()]);
        let g = ui.window.global::<Displays>();
        assert_eq!(g.get_rows().row_count(), 1);
        g.invoke_set(0, "brightness".into(), 40);
        g.invoke_set(0, "input".into(), 0);
        assert!(g.get_confirm().contains("DisplayPort"));
        assert_eq!(seen.borrow().len(), 1, "nothing sent before the answer");
        g.invoke_answer(false);
        assert_eq!(seen.borrow().len(), 1);
        g.invoke_set(0, "input".into(), 0);
        g.invoke_answer(true);
        let set = |control, value| DisplaysAction::Set {
            index: 0,
            control,
            value,
        };
        assert_eq!(
            *seen.borrow(),
            [
                set(DisplayControl::Brightness, 40),
                set(DisplayControl::Input, 0x0F)
            ]
        );
        use slint::Model;
        let _ = g.get_rows().row_count();
    }
}
