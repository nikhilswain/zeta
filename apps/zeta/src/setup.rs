// SPDX-License-Identifier: GPL-3.0-or-later
//! Installing Zeta for the signed-in user, and taking it off again.
//!
//! The setup file is Zeta itself under another name: run as
//! `Zeta-Setup.exe` (or with `--install`) it copies itself to
//! `%LOCALAPPDATA%\Programs\Zeta` or a folder the person chooses, adds a
//! Start menu shortcut and an entry in Windows' list of installed apps, and
//! starts the installed copy. In a chosen folder the data lives beside the
//! program, in `Data`; in the usual one it stays in `%LOCALAPPDATA%\Zeta`.
//! Running a newer setup file over an older install updates it where it is.
//! Nothing needs administrator rights. Approved in SAFETY.md, 2026-11-22
//! and 2026-11-24.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use zeta_settings::Store;
use zeta_win::install;

const NAME: &str = "Zeta";
const TITLE: &str = "Zeta Setup";
const VERSION: &str = env!("CARGO_PKG_VERSION");

fn local() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
}

/// Where Zeta goes unless the person chooses.
fn usual_folder() -> Option<PathBuf> {
    Some(local()?.join("Programs").join(NAME))
}

/// Where an installed copy is now, as Installed apps has it.
fn current_folder() -> Option<PathBuf> {
    install::registered_folder(NAME)
        .or_else(usual_folder)
        .filter(|folder| folder.join("zeta.exe").is_file())
}

/// Where the installed copy lives, or would.
pub fn folder() -> Option<PathBuf> {
    current_folder().or_else(usual_folder)
}

fn installed_exe() -> Option<PathBuf> {
    folder().map(|folder| folder.join("zeta.exe"))
}

/// Where an install in `folder` keeps its data: beside the program, except
/// in the usual folder, whose data has always been in `%LOCALAPPDATA%\Zeta`.
fn data_of(folder: &Path, usual: &Path, local: &Path) -> PathBuf {
    if same_file(folder, usual) {
        local.join(NAME)
    } else {
        folder.join("Data")
    }
}

/// The folder Zeta goes in for a folder the person picked: a `Zeta` folder
/// inside it, unless they picked one already called that.
fn placed(picked: &Path) -> PathBuf {
    let named = picked
        .file_name()
        .is_some_and(|name| name.to_string_lossy().eq_ignore_ascii_case(NAME));
    if named {
        picked.to_path_buf()
    } else {
        picked.join(NAME)
    }
}

fn same_file(a: &Path, b: &Path) -> bool {
    let tidy = |path: &Path| {
        std::fs::canonicalize(path)
            .unwrap_or_else(|_| path.to_path_buf())
            .to_string_lossy()
            .trim_end_matches(['\\', '/'])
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

/// Put a fresh copy in place, trying again while the old copy is still
/// letting go of its file. Written beside and renamed, so a failure leaves
/// the old copy whole. Not `fs::copy`: that carries over the mark Windows
/// puts on a downloaded file, and it would warn each time Zeta starts.
fn copy_over(from: &Path, to: &Path) -> std::io::Result<()> {
    let beside = to.with_extension("exe.new");
    std::fs::write(&beside, std::fs::read(from)?)?;
    let started = Instant::now();
    loop {
        match std::fs::rename(&beside, to) {
            Ok(()) => return Ok(()),
            Err(err) if started.elapsed() > Duration::from_secs(6) => {
                let _ = std::fs::remove_file(&beside);
                return Err(err);
            }
            Err(_) => std::thread::sleep(Duration::from_millis(200)),
        }
    }
}

/// Copy a folder and what is in it. Links are left out, never followed.
fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let (kind, target) = (entry.file_type()?, to.join(entry.file_name()));
        if kind.is_symlink() {
            continue;
        } else if kind.is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

/// Move the data folder: a rename on the same drive, else a copy that is
/// checked to have finished before the old folder is deleted. On failure
/// the old folder is as it was and nothing half-copied is left.
fn move_data(from: &Path, to: &Path) -> std::io::Result<()> {
    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent)?;
    }
    if std::fs::rename(from, to).is_ok() {
        return Ok(());
    }
    if let Err(err) = copy_tree(from, to) {
        let _ = std::fs::remove_dir_all(to);
        return Err(err);
    }
    if let Err(err) = std::fs::remove_dir_all(from) {
        elog!("setup: the old data in {} stays: {err}", from.display());
    }
    Ok(())
}

/// The installed version, when this setup file would take it backwards.
fn going_back(installed: Option<&str>, this: &str) -> Option<String> {
    installed
        .filter(|installed| crate::self_update::newer(installed, this))
        .map(str::to_owned)
}

fn fail(quiet: bool, message: &str) -> i32 {
    elog!("setup: {message}");
    if !quiet {
        install::tell(TITLE, message, true);
    }
    1
}

/// `Zeta-Setup.exe`, or `zeta --install [--quiet] [--dir FOLDER]`: install,
/// update, or move the install to another folder.
pub fn install(quiet: bool, dir: Option<PathBuf>) -> i32 {
    let (Ok(me), Some(usual), Some(local)) = (std::env::current_exe(), usual_folder(), local())
    else {
        return fail(quiet, "Could not work out where to install Zeta.");
    };
    let current = current_folder();
    let mut folder = dir
        .as_deref()
        .map(placed)
        .or_else(|| current.clone())
        .unwrap_or_else(|| usual.clone());
    if same_file(&me, &folder.join("zeta.exe")) {
        if !quiet {
            install::tell(TITLE, "This copy of Zeta is already installed.", false);
        }
        return 0;
    }
    let installed = install::registered_version(NAME);
    if let Some(newer) = current
        .as_ref()
        .and_then(|_| going_back(installed.as_deref(), VERSION))
    {
        if quiet {
            return fail(
                quiet,
                &format!(
                    "Zeta {newer} is installed, which is newer than this setup file ({VERSION}). Nothing was changed; run setup without --quiet to go back to the older version."
                ),
            );
        }
        let question = format!(
            "Zeta {newer} is installed, which is newer than this setup file ({VERSION}).\n\nGo back to the older version? Your settings and data are kept, but the older version may not understand settings the newer one made."
        );
        if !install::ask(TITLE, &question, false) {
            return 1;
        }
    }
    if !quiet && dir.is_none() {
        let question = match &current {
            Some(current) => format!(
                "Update Zeta to version {VERSION}?\n\nIt is in {}. Zeta closes for a moment and starts again; your settings and data are kept.\n\nYes updates it there. No lets you move it to another folder.",
                current.display()
            ),
            None => format!(
                "Install Zeta {VERSION} for this Windows account?\n\nIt goes in {}, with a Start menu shortcut and an entry in Installed apps. It starts when you sign in, which you can turn off in Settings > General. No administrator rights are needed.\n\nYes installs it there. No lets you choose another folder or drive.",
                usual.display()
            ),
        };
        match install::choose(TITLE, &question) {
            Some(true) => {}
            Some(false) => {
                let Some(picked) =
                    zeta_win::folders::pick_folder(0, "Choose a folder to put Zeta in")
                else {
                    return 1;
                };
                folder = placed(&picked);
            }
            None => return 1,
        }
    }
    let target = folder.join("zeta.exe");
    if same_file(&me, &target) {
        return 0;
    }
    // The data follows the program. What an earlier install left in the
    // usual place is taken along too.
    let old_data = data_of(current.as_deref().unwrap_or(&usual), &usual, &local);
    let data = data_of(&folder, &usual, &local);
    let moving = !same_file(&old_data, &data)
        && old_data.join("settings.json").is_file()
        && !data.join("settings.json").exists();
    if !quiet && dir.is_none() && !same_file(&folder, current.as_deref().unwrap_or(&usual)) {
        let about_data = if moving {
            format!(
                "Your settings and data move from {} to {}.",
                old_data.display(),
                data.display()
            )
        } else {
            format!("Settings and data are kept in {}.", data.display())
        };
        let question = format!(
            "Put Zeta in {}?\n\n{about_data} The folder must be one you can write to without administrator rights.",
            folder.display()
        );
        if !install::ask(TITLE, &question, true) {
            return 1;
        }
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
            &format!(
                "Could not make {}: {err}\n\nChoose a folder you can write to without administrator rights.",
                folder.display()
            ),
        );
    }
    if moving && let Err(err) = move_data(&old_data, &data) {
        return fail(
            quiet,
            &format!(
                "Could not move your data to {}: {err}\n\nNothing was changed; it is still in {}.",
                data.display(),
                old_data.display()
            ),
        );
    }
    // The Data folder is how the installed copy knows where its data is.
    if let Err(err) = std::fs::create_dir_all(&data) {
        return fail(quiet, &format!("Could not make {}: {err}", data.display()));
    }
    if let Err(err) = copy_over(&me, &target) {
        return fail(
            quiet,
            &format!("Could not copy Zeta to {}: {err}", target.display()),
        );
    }
    if let Some(old) = current.filter(|old| !same_file(old, &folder)) {
        remove_program(&old, same_file(&me, &old.join("zeta.exe")));
    }
    // Zeta is in place from here on; what fails below is said, not fatal.
    let mut missed: Vec<String> = Vec::new();
    match install::start_menu() {
        Some(menu) => {
            let link = menu.join("Zeta.lnk");
            if let Err(err) = install::create_shortcut(&link, &target, "Zeta") {
                missed.push(format!("The Start menu shortcut could not be made: {err}"));
            }
        }
        None => missed.push("The Start menu folder was not found, so there is no shortcut.".into()),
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
        missed.push(format!(
            "Zeta could not be added to Installed apps: {err}\nTo remove it later, run \"{}\" --uninstall.",
            target.display()
        ));
    }
    // The installed copy keeps this as the setting says each time it starts.
    let start = Store::at(&data).load().settings.start_at_login;
    let command = format!("\"{}\"", target.display());
    if let Err(err) = install::set_login_command(NAME, start.then_some(command.as_str())) {
        missed.push(format!("Starting when you sign in could not be set: {err}"));
    }
    out!("installed Zeta {VERSION} in {}", folder.display());
    for line in &missed {
        elog!("setup: {line}");
    }
    let started = std::process::Command::new(&target).arg("--ui").spawn();
    if !quiet && !missed.is_empty() {
        let message = format!(
            "Zeta {VERSION} is installed in {}, but not everything worked:\n\n{}",
            folder.display(),
            missed.join("\n\n")
        );
        install::tell(TITLE, &message, true);
    }
    match started {
        Ok(_) => 0,
        Err(err) => fail(
            quiet,
            &format!("Zeta is installed but did not start: {err}"),
        ),
    }
}

/// `zeta --uninstall [--quiet] [--delete-data]`: what Installed apps runs.
pub fn uninstall(quiet: bool, delete_data: bool) -> i32 {
    let (Some(folder), Some(usual), Some(local)) = (folder(), usual_folder(), local()) else {
        return fail(quiet, "Could not work out where Zeta is installed.");
    };
    if !quiet && !install::ask(TITLE, "Remove Zeta from this Windows account?", false) {
        return 1;
    }
    // Only this install's own data folder is ever offered for deletion.
    let data = data_of(&folder, &usual, &local);
    let delete_data = if data.is_dir() && !quiet {
        install::ask(
            TITLE,
            &format!(
                "Also delete your Zeta data?\n\nSettings, clipboard history, shelf and notes in {}. This cannot be undone. Choose No to keep them for a later install.",
                data.display()
            ),
            false,
        )
    } else {
        delete_data && data.is_dir()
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
    if delete_data && let Err(err) = std::fs::remove_dir_all(&data) {
        elog!("uninstall: {}: {err}", data.display());
    }
    let inside = std::env::current_exe()
        .ok()
        .and_then(|me| me.parent().map(|dir| same_file(dir, &folder)))
        .unwrap_or(false);
    remove_program(&folder, inside);
    out!("removed Zeta");
    if !quiet {
        install::tell(TITLE, "Zeta was removed.", false);
    }
    0
}

/// Take the program out of `folder`: its one file, then the folder if that
/// left it empty. Anything else in there (kept data, the person's own
/// files) stays. `running` means this very file is the one to go.
fn remove_program(folder: &Path, running: bool) {
    let exe = folder.join("zeta.exe");
    if !exe.is_file() {
        return;
    }
    if running {
        remove_after_exit(folder);
        return;
    }
    if let Err(err) = std::fs::remove_file(&exe) {
        elog!("setup: {}: {err}", exe.display());
    }
    // Fails when anything is left in it, which is the point.
    let _ = std::fs::remove_dir(folder);
}

/// A running program cannot delete its own file, so a hidden command
/// waits for this one to end, deletes it and removes the folder if empty.
fn remove_after_exit(folder: &Path) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let script = format!(
        "/d /c \"ping -n 3 127.0.0.1 >nul & del /q \"{0}\\zeta.exe\" & rmdir \"{0}\"\"",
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_older_setup_file_goes_back() {
        assert_eq!(going_back(Some("0.2.0"), "0.1.0"), Some("0.2.0".into()));
        assert_eq!(going_back(Some("0.1.0"), "0.1.0"), None);
        assert_eq!(going_back(Some("0.1.0"), "0.1.1"), None);
        assert_eq!(going_back(None, "0.1.0"), None);
        assert_eq!(going_back(Some("not a version"), "0.1.0"), None);
    }

    #[test]
    fn a_picked_folder_gets_a_zeta_folder_inside() {
        assert_eq!(
            placed(Path::new(r"F:\Softwares")),
            Path::new(r"F:\Softwares\Zeta")
        );
        assert_eq!(
            placed(Path::new(r"F:\Apps\zeta")),
            Path::new(r"F:\Apps\zeta")
        );
    }

    #[test]
    fn data_sits_beside_the_program_except_in_the_usual_folder() {
        let (usual, local) = (
            Path::new(r"C:\u\Local\Programs\Zeta"),
            Path::new(r"C:\u\Local"),
        );
        assert_eq!(
            data_of(Path::new(r"c:\u\local\programs\zeta\"), usual, local),
            Path::new(r"C:\u\Local\Zeta")
        );
        assert_eq!(
            data_of(Path::new(r"F:\Softwares\Zeta"), usual, local),
            Path::new(r"F:\Softwares\Zeta\Data")
        );
    }

    #[test]
    fn data_moves_whole_and_leaves_nothing_behind() {
        let root = std::env::temp_dir().join(format!("zeta-setup-test-{}", std::process::id()));
        let (from, to) = (root.join("old"), root.join("new").join("Data"));
        std::fs::create_dir_all(from.join("shelf-drops")).expect("dirs");
        std::fs::write(from.join("settings.json"), "{}").expect("file");
        std::fs::write(from.join("shelf-drops").join("a.txt"), "a").expect("file");
        move_data(&from, &to).expect("moved");
        assert!(!from.exists());
        assert!(to.join("settings.json").is_file());
        assert!(to.join("shelf-drops").join("a.txt").is_file());
        // The copying path, as across drives.
        let back = root.join("copied");
        copy_tree(&to, &back).expect("copied");
        assert!(back.join("shelf-drops").join("a.txt").is_file());
        let _ = std::fs::remove_dir_all(&root);
    }
}
