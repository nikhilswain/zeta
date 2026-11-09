// SPDX-License-Identifier: GPL-3.0-or-later
//! The scratchpad: Ctrl+Alt+N shows a small window for short-lived notes and
//! puts it away again. The text is saved as it is typed, to `scratchpad.txt`
//! in the data root, and cleared once older than the chosen number of days.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, SystemTime};

use zeta_core::Feature;
use zeta_ui::scratchpad::{ScratchpadUi, expired};
use zeta_ui::slint;

use crate::runtime::Runtime;

const FILE: &str = "scratchpad.txt";
/// Typing pauses this long before the text is written.
const SAVE_AFTER: Duration = Duration::from_millis(500);

struct Pad {
    ui: Rc<ScratchpadUi>,
    path: PathBuf,
    save: slint::Timer,
    /// The text differs from the file: edited since the last good save, or
    /// that save failed. Reopening keeps it rather than reading the file.
    dirty: Cell<bool>,
}

thread_local! {
    static PAD: RefCell<Option<Rc<Pad>>> = const { RefCell::new(None) };
}

/// The shortcut: show the pad, or put it away when it is showing.
pub fn toggle(runtime: &Runtime) {
    if !runtime.settings().is_installed(Feature::Scratchpad) {
        return;
    }
    let Some(pad) = pad(runtime) else { return };
    if pad.ui.is_active() {
        put_away(&pad);
    } else {
        open_pad(&pad, runtime);
    }
}

/// Show it (the Scratchpad page's Open button).
pub fn open(runtime: &Runtime) {
    if !runtime.settings().is_installed(Feature::Scratchpad) {
        return;
    }
    if let Some(pad) = pad(runtime) {
        open_pad(&pad, runtime);
    }
}

/// Zeta is quitting: write what was typed since the last save.
pub fn flush() {
    if let Some(pad) = PAD.with(|slot| slot.borrow().clone()) {
        pad.save.stop();
        save(&pad);
    }
}

/// Uninstalled: save what is there and close the window.
pub fn close() {
    let pad = PAD.with(|slot| slot.borrow_mut().take());
    if let Some(pad) = pad {
        put_away(&pad);
    }
}

fn pad(runtime: &Runtime) -> Option<Rc<Pad>> {
    if let Some(pad) = PAD.with(|slot| slot.borrow().clone()) {
        return Some(pad);
    }
    let ui = match ScratchpadUi::new() {
        Ok(ui) => Rc::new(ui),
        Err(err) => {
            elog!("scratchpad: {err}");
            return None;
        }
    };
    let pad = Rc::new(Pad {
        ui: ui.clone(),
        path: runtime.data_root().join(FILE),
        save: slint::Timer::default(),
        dirty: Cell::new(false),
    });
    let weak = Rc::downgrade(&pad);
    ui.on_edited(move |_| {
        if let Some(pad) = weak.upgrade() {
            pad.dirty.set(true);
            pad.ui.set_status("", false);
            let later = Rc::downgrade(&pad);
            pad.save
                .start(slint::TimerMode::SingleShot, SAVE_AFTER, move || {
                    if let Some(pad) = later.upgrade() {
                        save(&pad);
                    }
                });
        }
    });
    let weak = Rc::downgrade(&pad);
    ui.on_copy_all(move || {
        if let Some(pad) = weak.upgrade() {
            match zeta_win::clipboard::write_text(&pad.ui.text()) {
                Ok(()) => pad.ui.set_status("Copied", false),
                Err(err) => pad.ui.set_status(&format!("Could not copy: {err}"), true),
            }
        }
    });
    let weak = Rc::downgrade(&pad);
    ui.on_clear(move || {
        if let Some(pad) = weak.upgrade() {
            pad.ui.set_text("");
            pad.dirty.set(true);
            save(&pad);
        }
    });
    let weak = Rc::downgrade(&pad);
    ui.on_dismiss(move || {
        if let Some(pad) = weak.upgrade() {
            put_away(&pad);
        }
    });
    // The title bar's close button only hides it; the text is kept.
    let weak = Rc::downgrade(&pad);
    ui.window().on_close_requested(move || {
        if let Some(pad) = weak.upgrade() {
            pad.save.stop();
            save(&pad);
        }
        slint::CloseRequestResponse::HideWindow
    });
    PAD.with(|slot| *slot.borrow_mut() = Some(pad.clone()));
    Some(pad)
}

/// Show it, or bring it forward when it is minimized or behind a window.
fn open_pad(pad: &Pad, runtime: &Runtime) {
    let settings = runtime.settings();
    if pad.ui.is_visible() {
        pad.ui.bring_forward();
        return;
    }
    // Text that could not be saved stays; otherwise the file is the truth.
    if !pad.dirty.get() {
        let text = load(
            &pad.path,
            settings.scratchpad.retention_days,
            SystemTime::now(),
        );
        pad.ui.set_text(&text);
        pad.ui.set_status("", false);
    }
    pad.ui
        .set_dark(crate::ui_host::is_dark(settings.appearance));
    if let Err(err) = pad.ui.show() {
        elog!("scratchpad: {err}");
    }
}

fn put_away(pad: &Pad) {
    pad.save.stop();
    save(pad);
    pad.ui.hide();
}

/// Writes only a changed text, so opening the pad to read it does not make
/// old notes look new to Clear old notes.
fn save(pad: &Pad) {
    if !pad.dirty.get() {
        return;
    }
    match write(&pad.path, &pad.ui.text()) {
        Ok(()) => {
            pad.dirty.set(false);
            pad.ui.set_status("Saved", false);
        }
        Err(err) => {
            elog!("scratchpad: save: {err}");
            pad.ui
                .set_status("Could not save: the text is still here", true);
        }
    }
}

/// The saved text, or nothing once older than `days`.
fn load(path: &Path, days: u32, now: SystemTime) -> String {
    let Ok(text) = std::fs::read_to_string(path) else {
        return String::new();
    };
    let age = std::fs::metadata(path)
        .and_then(|meta| meta.modified())
        .ok()
        .and_then(|at| now.duration_since(at).ok())
        .unwrap_or_default();
    if expired(age, days) {
        let _ = write(path, "");
        return String::new();
    }
    text
}

/// Written beside, then moved over, so a crash never leaves half a note.
fn write(path: &Path, text: &str) -> std::io::Result<()> {
    if text.is_empty() && !path.exists() {
        return Ok(());
    }
    let temporary = path.with_extension("txt.tmp");
    std::fs::write(&temporary, text)?;
    std::fs::rename(&temporary, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_are_kept_until_too_old() {
        let dir = std::env::temp_dir().join(format!("zeta-scratch-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(FILE);
        write(&path, "call the bank").unwrap();
        let now = SystemTime::now();
        assert_eq!(load(&path, 0, now), "call the bank");
        assert_eq!(load(&path, 1, now), "call the bank");
        let later = now + Duration::from_secs(2 * 24 * 60 * 60);
        assert_eq!(load(&path, 7, later), "call the bank");
        assert_eq!(load(&path, 1, later), "");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
