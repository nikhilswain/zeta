// SPDX-License-Identifier: GPL-3.0-or-later
//! Installing Zeta for the signed-in user, and taking it off again.
//!
//! The setup file is Zeta itself under another name: run as
//! `Zeta-Setup.exe` (or with `--install`) it copies itself to
//! `%LOCALAPPDATA%\Programs\Zeta`, adds a Start menu shortcut and an entry
//! in Windows' list of installed apps, and starts the installed copy.
//! Running a newer setup file over an older install updates it.
//! Nothing needs administrator rights. Approved in SAFETY.md, 2026-11-22.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use zeta_settings::Store;
use zeta_win::install;

const NAME: &str = "Zeta";
const TITLE: &str = "Zeta Setup";
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Where the installed copy lives.
pub fn folder() -> Option<PathBuf> {
    let local = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    Some(local.join("Programs").join(NAME))
}

fn installed_exe() -> Option<PathBuf> {
    folder().map(|folder| folder.join("zeta.exe"))
}

fn same_file(a: &Path, b: &Path) -> bool {
    let tidy = |path: &Path| {
        std::fs::canonicalize(path)
            .unwrap_or_else(|_| path.to_path_buf())
            .to_string_lossy()
            .to_lowercase()
    };
    tidy(a) == tidy(b)
}

/// This is the installed copy running, not a build or the setup file.
pub fn is_installed_copy() -> bool {
    match (std::env::current_exe(), installed_exe()) {
        (Ok(me), Some(installed)) => same_file(&me, &installed),
        _ => false,
    }
}

/// This file is named as the setup file, so opening it installs.
pub fn is_setup_file() -> bool {
    std::env::current_exe().ok().is_some_and(|me| {
        me.file_stem().is_some_and(|stem| {
            stem.to_string_lossy()
                .to_lowercase()
                .starts_with("zeta-setup")
        })
    })
}

/// Keep "start when I sign in" as the setting says. Only the installed
/// copy is ever started at sign-in; a build leaves the entry alone.
pub fn sync_login(start: bool) {
    if !is_installed_copy() {
        return;
    }
    let command = installed_exe().map(|exe| format!("\"{}\"", exe.display()));
    let wanted = if start { command.as_deref() } else { None };
    if install::login_command(NAME).as_deref() != wanted
        && let Err(err) = install::set_login_command(NAME, wanted)
    {
        elog!("start at sign-in: {err}");
    }
}

/// Ask the running Zeta to quit and wait until it has.
fn stop_running() -> bool {
    if !zeta_win::tray_running() {
        return true;
    }
    zeta_win::request_quit();
    let asked = Instant::now();
    while asked.elapsed() < Duration::from_secs(10) {
        if !zeta_win::tray_running() {
            // Its file is let go a moment after its loop ends.
            std::thread::sleep(Duration::from_millis(300));
            return true;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    false
}

/// Copy, trying again while the old copy is still letting go of its file.
fn copy_over(from: &Path, to: &Path) -> std::io::Result<()> {
    let started = Instant::now();
    loop {
        match std::fs::copy(from, to) {
            Ok(_) => return Ok(()),
            Err(err) if started.elapsed() > Duration::from_secs(6) => return Err(err),
            Err(_) => std::thread::sleep(Duration::from_millis(200)),
        }
    }
}

fn fail(quiet: bool, message: &str) -> i32 {
    elog!("setup: {message}");
    if !quiet {
        install::tell(TITLE, message, true);
    }
    1
}

/// `Zeta-Setup.exe`, or `zeta --install [--quiet]`: install or update.
pub fn install(quiet: bool) -> i32 {
    let (Ok(me), Some(folder), Some(target)) = (std::env::current_exe(), folder(), installed_exe())
    else {
        return fail(quiet, "Could not work out where to install Zeta.");
    };
    if same_file(&me, &target) {
        if !quiet {
            install::tell(TITLE, "This copy of Zeta is already installed.", false);
        }
        return 0;
    }
    let updating = target.exists();
    let question = if updating {
        format!(
            "Update Zeta to version {VERSION}?\n\nZeta closes for a moment and starts again. Your settings and data are kept."
        )
    } else {
        format!(
            "Install Zeta {VERSION} for this Windows account?\n\nIt goes in {}, with a Start menu shortcut and an entry in Installed apps. It starts when you sign in, which you can turn off in Settings > General. No administrator rights are needed.",
            folder.display()
        )
    };
    if !quiet && !install::ask(TITLE, &question, true) {
        return 1;
    }
    if !stop_running() {
        return fail(
            quiet,
            "Zeta is still running. Quit it from its tray icon and run setup again.",
        );
    }
    if let Err(err) = std::fs::create_dir_all(&folder) {
        return fail(
            quiet,
            &format!("Could not make {}: {err}", folder.display()),
        );
    }
    if let Err(err) = copy_over(&me, &target) {
        return fail(
            quiet,
            &format!("Could not copy Zeta to {}: {err}", target.display()),
        );
    }
    if let Some(menu) = install::start_menu() {
        let link = menu.join("Zeta.lnk");
        if let Err(err) = install::create_shortcut(&link, &target, "Zeta") {
            elog!("setup: Start menu shortcut: {err}");
        }
    }
    let size_kb = std::fs::metadata(&target).map_or(0, |m| (m.len() / 1024) as u32);
    let registered = install::register_app(
        NAME,
        &install::Entry {
            name: NAME,
            version: VERSION,
            publisher: "Zeta",
            folder: &folder,
            exe: &target,
            uninstall: &format!("\"{}\" --uninstall", target.display()),
            size_kb,
        },
    );
    if let Err(err) = registered {
        elog!("setup: Installed apps entry: {err}");
    }
    // The installed copy keeps this as the setting says each time it starts.
    let start = Store::resolve().load().settings.start_at_login;
    let command = format!("\"{}\"", target.display());
    if let Err(err) = install::set_login_command(NAME, start.then_some(command.as_str())) {
        elog!("setup: start at sign-in: {err}");
    }
    out!("installed Zeta {VERSION} in {}", folder.display());
    match std::process::Command::new(&target).arg("--ui").spawn() {
        Ok(_) => 0,
        Err(err) => fail(
            quiet,
            &format!("Zeta is installed but did not start: {err}"),
        ),
    }
}

/// `zeta --uninstall [--quiet] [--delete-data]`: what Installed apps runs.
pub fn uninstall(quiet: bool, delete_data: bool) -> i32 {
    let Some(folder) = folder() else {
        return fail(quiet, "Could not work out where Zeta is installed.");
    };
    if !quiet && !install::ask(TITLE, "Remove Zeta from this Windows account?", false) {
        return 1;
    }
    // Only the usual data folder is ever offered for deletion.
    let data = std::env::var_os("LOCALAPPDATA").map(|local| PathBuf::from(local).join(NAME));
    let delete_data = match &data {
        Some(data) if data.is_dir() && !quiet => install::ask(
            TITLE,
            &format!(
                "Also delete your Zeta data?\n\nSettings, clipboard history, shelf and notes in {}. This cannot be undone. Choose No to keep them for a later install.",
                data.display()
            ),
            false,
        ),
        Some(data) => delete_data && data.is_dir(),
        None => false,
    };
    if !stop_running() {
        return fail(
            quiet,
            "Zeta is still running. Quit it from its tray icon and try again.",
        );
    }
    let _ = install::set_login_command(NAME, None);
    install::unregister_app(NAME);
    if let Some(menu) = install::start_menu() {
        let _ = std::fs::remove_file(menu.join("Zeta.lnk"));
    }
    if delete_data
        && let Some(data) = &data
        && let Err(err) = std::fs::remove_dir_all(data)
    {
        elog!("uninstall: {}: {err}", data.display());
    }
    let inside = std::env::current_exe()
        .ok()
        .and_then(|me| me.parent().map(|dir| same_file(dir, &folder)))
        .unwrap_or(false);
    if !folder.join("zeta.exe").is_file() {
        // Nothing of ours there: leave the folder alone.
    } else if inside {
        remove_after_exit(&folder);
    } else if let Err(err) = std::fs::remove_dir_all(&folder) {
        elog!("uninstall: {}: {err}", folder.display());
    }
    out!("removed Zeta");
    if !quiet {
        install::tell(TITLE, "Zeta was removed.", false);
    }
    0
}

/// A running program cannot delete its own file, so a hidden command
/// waits for this one to end and then removes the install folder.
fn remove_after_exit(folder: &Path) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let script = format!(
        "/d /c \"ping -n 3 127.0.0.1 >nul & rmdir /s /q \"{}\"\"",
        folder.display()
    );
    let spawned = std::process::Command::new("cmd")
        .raw_arg(script)
        .current_dir(std::env::temp_dir())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
    if let Err(err) = spawned {
        elog!("uninstall: {}: {err}", folder.display());
    }
}
