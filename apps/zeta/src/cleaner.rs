// SPDX-License-Identifier: GPL-3.0-or-later
//! Cleaner's work off the UI thread: scanning and deleting, with news for the
//! page as it goes.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use zeta_cleaner::{Env, Event};
use zeta_settings::Settings;
use zeta_ui::pages::cleaner::size_text;
use zeta_ui::window::CleanerNews;

const EVERY: Duration = Duration::from_millis(250);

/// The folders to look in, and whether they are the defaults.
pub fn roots(settings: &Settings) -> (Vec<String>, bool) {
    if !settings.cleaner.roots.is_empty() {
        return (settings.cleaner.roots.clone(), false);
    }
    let home = std::env::var_os("USERPROFILE").map_or_else(|| PathBuf::from("C:\\"), PathBuf::from);
    let system = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
    let roots = zeta_cleaner::default_roots(&home, &zeta_win::folders::fixed_drives(), &system);
    (
        roots.iter().map(|p| p.display().to_string()).collect(),
        true,
    )
}

pub fn scan(roots: Vec<String>, cancel: Arc<AtomicBool>, send: impl Fn(CleanerNews)) {
    let _scan = crate::activity::Job::start("\u{E721}", "Scanning");
    let Some(env) = Env::from_system() else {
        send(CleanerNews::ScanDone { stopped: false });
        return;
    };
    let roots: Vec<PathBuf> = roots
        .iter()
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
        .collect();
    let mut batch = Vec::new();
    let mut last = Instant::now();
    zeta_cleaner::scan(&roots, &env, &cancel, |event| match event {
        Event::Found(found) => batch.push(found),
        Event::Looking { dirs, at } => {
            if last.elapsed() >= EVERY {
                last = Instant::now();
                send(CleanerNews::Found(std::mem::take(&mut batch)));
                send(CleanerNews::Looking(if dirs == 0 {
                    format!("Measuring {}", at.display())
                } else {
                    format!("Looking in {}  ·  {dirs} folders so far", at.display())
                }));
            }
        }
    });
    send(CleanerNews::Found(batch));
    send(CleanerNews::ScanDone {
        stopped: cancel.load(Ordering::Relaxed),
    });
}

/// "node_modules in web", "npm-cache".
fn describe(path: &std::path::Path) -> String {
    let name = |p: Option<&std::path::Path>| {
        p.and_then(|p| p.file_name())
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
    };
    let parent = name(path.parent());
    if parent.is_empty() {
        name(Some(path))
    } else {
        format!("{} in {parent}", name(Some(path)))
    }
}

pub fn delete(paths: Vec<PathBuf>, cancel: Arc<AtomicBool>, send: impl Fn(CleanerNews)) {
    let job = crate::activity::Job::start("\u{E74D}", "Cleaning");
    let (mut freed, mut failed) = (0u64, 0u64);
    let (mut gone, mut left) = (Vec::new(), Vec::new());
    let count = paths.len();
    for (n, path) in paths.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        job.cleaning(n, count);
        let what = describe(path);
        send(CleanerNews::Deleting(format!(
            "Deleting {what} ({} of {count})…",
            n + 1
        )));
        let mut last = Instant::now();
        let done = zeta_cleaner::delete(path, &cancel, |so_far| {
            if last.elapsed() >= EVERY {
                last = Instant::now();
                send(CleanerNews::Deleting(format!(
                    "Deleting {what} ({} of {count})  ·  {} freed so far",
                    n + 1,
                    size_text(freed + so_far)
                )));
            }
        });
        out!(
            "cleaner: deleted {} ({} freed, {} files left)",
            path.display(),
            size_text(done.freed),
            done.failed
        );
        freed += done.freed;
        failed += done.failed;
        if path.exists() {
            let size = zeta_cleaner::measure(path, &AtomicBool::new(false));
            left.push((path.clone(), size.bytes, size.files));
        } else {
            gone.push(path.clone());
        }
    }
    let mut notice = format!("Freed {}.", size_text(freed));
    if failed > 0 {
        notice.push_str(&format!(
            " {failed} file{} could not be deleted: an open app is using {}, or {} administrator rights. Close the app and try again.",
            if failed == 1 { "" } else { "s" },
            if failed == 1 { "it" } else { "them" },
            if failed == 1 { "it needs" } else { "they need" },
        ));
    }
    if cancel.load(Ordering::Relaxed) {
        notice.push_str(" Stopped before the end.");
    }
    send(CleanerNews::Deleted { gone, left, notice });
}
