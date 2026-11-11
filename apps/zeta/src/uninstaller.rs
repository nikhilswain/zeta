// SPDX-License-Identifier: GPL-3.0-or-later
//! Uninstaller's work off the UI thread: reading what is installed, and
//! removing an app or package its own way.

use std::os::windows::process::CommandExt;
use std::path::Component;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use zeta_cleaner::{Env, Installed, Remove, Source, WinEntry};
use zeta_ui::window::AppsNews;

const NO_WINDOW: u32 = 0x0800_0000;

fn read_all() -> Vec<Installed> {
    let mut items: Vec<Installed> = Vec::new();
    for app in zeta_win::apps::installed() {
        let entry = WinEntry {
            key: app.key,
            name: app.name,
            version: app.version,
            publisher: app.publisher,
            date: app.date,
            size_kb: app.size_kb,
            location: app.location,
            uninstall: app.uninstall,
            system: app.system,
            child: app.child,
        };
        let Some(found) = zeta_cleaner::windows_app(&entry) else {
            continue;
        };
        // The same app under both the 64-bit and 32-bit keys: once.
        let twice = items
            .iter()
            .any(|i| i.name.eq_ignore_ascii_case(&found.name) && i.version == found.version);
        if !twice {
            items.push(found);
        }
    }
    if let Some(env) = Env::from_system() {
        items.extend(zeta_cleaner::packages(&env, &AtomicBool::new(false)));
    }
    items
}

/// Sizes Windows did not record: measured from each app's install folder.
fn measure_missing(items: &[Installed], send: &impl Fn(AppsNews)) {
    let cancel = AtomicBool::new(false);
    let mut batch = Vec::new();
    let mut last = Instant::now();
    for item in items
        .iter()
        .filter(|i| i.bytes.is_none() && i.source == Source::Windows)
    {
        let Some(location) = &item.location else {
            continue;
        };
        // Never a drive or a top-level folder like Program Files itself. (safety-allow: a guard, never a target)
        let deep = location
            .components()
            .filter(|c| matches!(c, Component::Normal(_)))
            .count()
            >= 2;
        if !deep || !location.is_dir() {
            continue;
        }
        let size = zeta_cleaner::measure(location, &cancel);
        batch.push((item.source, item.id.clone(), size.bytes));
        if last.elapsed() >= Duration::from_millis(400) {
            last = Instant::now();
            send(AppsNews::Sized(std::mem::take(&mut batch)));
        }
    }
    send(AppsNews::Sized(batch));
}

pub fn list(send: impl Fn(AppsNews)) {
    let items = read_all();
    send(AppsNews::Listed(items.clone()));
    measure_missing(&items, &send);
}

pub fn uninstall(item: Installed, send: impl Fn(AppsNews)) {
    let notice = match &item.remove {
        Remove::Uninstaller { program, args } => {
            match zeta_win::apps::run_and_wait(program, args) {
                Ok(()) => format!("{}'s uninstaller closed.", item.name),
                Err(err) => format!("Could not start {}'s uninstaller: {err}", item.name),
            }
        }
        Remove::Command { program, args } => {
            send(AppsNews::Status(format!("Uninstalling {}…", item.name)));
            match std::process::Command::new(program)
                .args(args)
                .creation_flags(NO_WINDOW)
                .output()
            {
                Ok(out) if out.status.success() => format!("Uninstalled {}.", item.name),
                Ok(out) => {
                    let said = String::from_utf8_lossy(&out.stderr).into_owned()
                        + &String::from_utf8_lossy(&out.stdout);
                    let line = said
                        .lines()
                        .map(str::trim)
                        .find(|l| !l.is_empty())
                        .unwrap_or("it gave no reason");
                    format!("{} was not uninstalled: {line}", item.name)
                }
                Err(err) => format!("Could not run {program}: {err}"),
            }
        }
        Remove::Admin(_) => return,
    };
    out!(
        "uninstaller: {} ({}): {notice}",
        item.name,
        item.source.label()
    );
    let items = read_all();
    send(AppsNews::Listed(items.clone()));
    send(AppsNews::Done(notice));
    measure_missing(&items, &send);
}
