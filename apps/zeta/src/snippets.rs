// SPDX-License-Identifier: GPL-3.0-or-later
//! Text snippets while the feature is installed: the keyboard hook feeds a
//! worker that spots triggers and types their text in place.

use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use zeta_snippets::{Fields, Typed, expand};
use zeta_win::keys::{KeyHook, Typing};

/// (trigger, text) pairs.
pub type List = Vec<(String, String)>;

pub struct Snippets {
    list: Arc<Mutex<List>>,
    // Dropping the hook ends the worker too: its channel closes.
    _hook: KeyHook,
}

impl Snippets {
    pub fn start(list: List) -> Result<Self, String> {
        let list = Arc::new(Mutex::new(list));
        let (sink, typed) = mpsc::channel();
        let hook = KeyHook::start(sink).map_err(|err| err.to_string())?;
        let shared = list.clone();
        std::thread::Builder::new()
            .name("zeta-snippets".into())
            .spawn(move || work(&typed, &shared))
            .map_err(|err| err.to_string())?;
        Ok(Self { list, _hook: hook })
    }

    pub fn set(&self, list: List) {
        *self.list.lock().unwrap_or_else(|e| e.into_inner()) = list;
    }
}

fn work(typed: &mpsc::Receiver<Typing>, list: &Mutex<List>) {
    let mut tail = Typed::default();
    while let Ok(event) = typed.recv() {
        match event {
            Typing::Back => tail.backspace(),
            Typing::Reset => tail.clear(),
            Typing::Char(c) => {
                tail.push(c);
                let found = {
                    let list = list.lock().unwrap_or_else(|e| e.into_inner());
                    let triggers: Vec<&str> = list.iter().map(|(t, _)| t.as_str()).collect();
                    tail.take_match(&triggers)
                        .map(|i| (list[i].0.chars().count(), list[i].1.clone()))
                };
                if let Some((erase, text)) = found {
                    // Let the trigger's last key reach the app before erasing it.
                    std::thread::sleep(Duration::from_millis(40));
                    let text = expand(&text, &fields(&text));
                    zeta_win::keys::type_over(erase, &text);
                    // Keys typed meanwhile were for the old text.
                    while typed.try_recv().is_ok() {}
                }
            }
        }
    }
}

fn fields(text: &str) -> Fields {
    let now = crate::workspace::now();
    let (date, seconds) = now.split(now.unix);
    Fields {
        date: zeta_workspace::clock::date_text(date),
        time: zeta_workspace::clock::clock_text(seconds),
        clipboard: if text.contains("{{clipboard}}") {
            zeta_win::clipboard::read_text().unwrap_or_default()
        } else {
            String::new()
        },
    }
}
