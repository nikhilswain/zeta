// SPDX-License-Identifier: GPL-3.0-or-later
//! The scratchpad window: Ctrl+Alt+N shows the Workspace's note pads in a
//! small window and puts it away again. Edits go to the shared Workspace,
//! which writes them to `notes.json` in the data root.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;

use zeta_core::Feature;
use zeta_ui::scratchpad::ScratchpadUi;
use zeta_workspace::notes::{self, MAX_PADS};

use crate::runtime::Runtime;
use crate::workspace;

struct Pad {
    ui: Rc<ScratchpadUi>,
    dir: PathBuf,
    /// The Workspace generation last drawn.
    shown: Cell<u64>,
}

thread_local! {
    static PAD: RefCell<Option<Rc<Pad>>> = const { RefCell::new(None) };
}

/// The shortcut: show the pad, or put it away when it is in use.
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

/// Show it, or bring it forward (the Open buttons).
pub fn open(runtime: &Runtime) {
    if !runtime.settings().is_installed(Feature::Scratchpad) {
        return;
    }
    if let Some(pad) = pad(runtime) {
        open_pad(&pad, runtime);
    }
}

/// Uninstalled: close the window.
pub fn close() {
    let pad = PAD.with(|slot| slot.borrow_mut().take());
    if let Some(pad) = pad {
        put_away(&pad);
    }
}

/// The notes changed elsewhere (the island): redraw unless being typed in.
pub fn sync() {
    let Some(pad) = PAD.with(|slot| slot.borrow().clone()) else {
        return;
    };
    if pad.ui.is_visible() && !pad.ui.is_active() && pad.shown.get() != workspace::generation() {
        draw(&pad);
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
        dir: runtime.data_root().to_path_buf(),
        shown: Cell::new(0),
    });
    let weak = Rc::downgrade(&pad);
    ui.on_edited(move |text| {
        if let Some(pad) = weak.upgrade() {
            let (words, generation) = workspace::with(&pad.dir, |ws| {
                let id = ws.notes.selected;
                if ws.notes.set_text(id, &text, workspace::now().unix) {
                    ws.notes_changed();
                }
                (notes::words(&text), ws.generation)
            });
            pad.ui.set_status("", false);
            pad.ui.set_words(words);
            pad.shown.set(generation);
        }
    });
    let weak = Rc::downgrade(&pad);
    ui.on_select(move |id| {
        if let Some(pad) = weak.upgrade() {
            edit(&pad, |ws| ws.notes.select(id));
            pad.ui.focus_text();
        }
    });
    let weak = Rc::downgrade(&pad);
    ui.on_add(move || {
        if let Some(pad) = weak.upgrade() {
            edit(&pad, |ws| ws.notes.add().is_some());
            pad.ui.focus_text();
        }
    });
    let weak = Rc::downgrade(&pad);
    ui.on_rename(move |id, name| {
        if let Some(pad) = weak.upgrade() {
            edit(&pad, |ws| ws.notes.rename(id, &name));
        }
    });
    let weak = Rc::downgrade(&pad);
    ui.on_close(move |id| {
        if let Some(pad) = weak.upgrade() {
            edit(&pad, |ws| ws.notes.delete(id, workspace::now().unix));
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
            let now = workspace::now().unix;
            edit(&pad, |ws| {
                let id = ws.notes.selected;
                ws.notes.set_text(id, "", now)
            });
        }
    });
    let weak = Rc::downgrade(&pad);
    ui.on_dismiss(move || {
        if let Some(pad) = weak.upgrade() {
            put_away(&pad);
        }
    });
    // The title bar's close button only hides it.
    ui.window().on_close_requested(|| {
        workspace::flush();
        zeta_ui::slint::CloseRequestResponse::HideWindow
    });
    PAD.with(|slot| *slot.borrow_mut() = Some(pad.clone()));
    Some(pad)
}

/// Change the notes, save, and redraw the window.
fn edit(pad: &Pad, change: impl FnOnce(&mut workspace::State) -> bool) {
    workspace::with(&pad.dir, |ws| {
        if change(ws) {
            ws.notes_changed();
        }
    });
    draw(pad);
}

fn draw(pad: &Pad) {
    let (tabs, selected, text, can_add, failed, generation) = workspace::with(&pad.dir, |ws| {
        let tabs: Vec<(u64, String)> = ws
            .notes
            .pads
            .iter()
            .map(|p| (p.id, p.name.clone()))
            .collect();
        let (selected, text) = ws
            .notes
            .selected()
            .map(|p| (p.id, p.text.clone()))
            .unwrap_or_default();
        (
            tabs,
            selected,
            text,
            ws.notes.pads.len() < MAX_PADS,
            ws.save_failed,
            ws.generation,
        )
    });
    pad.ui.set_tabs(&tabs, selected, can_add);
    if pad.ui.text() != text {
        pad.ui.set_text(&text);
    }
    pad.ui.set_words(notes::words(&text));
    if failed {
        pad.ui
            .set_status("Could not save: the notes are kept while Zeta runs", true);
    }
    pad.shown.set(generation);
}

fn open_pad(pad: &Pad, runtime: &Runtime) {
    if pad.ui.is_visible() {
        pad.ui.bring_forward();
        return;
    }
    let settings = runtime.settings();
    let days = settings.workspace.clear_after_days;
    workspace::with(&pad.dir, |ws| {
        if ws.notes.expire(days, workspace::now().unix) {
            ws.notes_changed();
        }
    });
    pad.ui.set_status("", false);
    pad.ui
        .set_dark(crate::ui_host::is_dark(settings.appearance));
    draw(pad);
    if let Err(err) = pad.ui.show() {
        elog!("scratchpad: {err}");
    }
}

/// `--ui-smoke`: the window with sample pads (not the user's), off screen.
pub fn smoke_window(dark: bool) -> Result<ScratchpadUi, String> {
    let ui = ScratchpadUi::new().map_err(|err| err.to_string())?;
    let text = "Lead the landing page with the notch\nIdea: a weekly review every Friday\nAsk Sam about the API";
    ui.set_dark(dark);
    ui.set_tabs(
        &[
            (1, "Notes".into()),
            (2, "Ideas".into()),
            (3, "Groceries".into()),
        ],
        2,
        true,
    );
    ui.set_text(text);
    ui.set_words(notes::words(text));
    ui.window()
        .set_position(zeta_ui::slint::PhysicalPosition::new(-4000, -4000));
    ui.window().show().map_err(|err| err.to_string())?;
    Ok(ui)
}

fn put_away(pad: &Pad) {
    workspace::flush();
    pad.ui.hide();
}
