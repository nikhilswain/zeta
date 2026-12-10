// SPDX-License-Identifier: GPL-3.0-or-later
//! What installing Zeta for the signed-in user needs from Windows: its entry
//! in the list of installed apps, starting at sign-in, a Start menu
//! shortcut and plain questions. Everything is per user; nothing here needs
//! or asks for administrator rights. Approved in SAFETY.md, 2026-11-22.

use std::path::{Path, PathBuf};

use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegDeleteTreeW, RegGetValueW,
    RegSetKeyValueW,
};
use windows::core::HSTRING;

use crate::{Error, Result};

const REG_SZ: u32 = 1;
const REG_DWORD: u32 = 4;

/// Where Windows keeps what starts when this user signs in.
fn login_key() -> HSTRING {
    HSTRING::from("Software\\Microsoft\\Windows\\CurrentVersion\\Run") // safety-allow: the user's own start-at-sign-in key, approved 2026-11-22
}

/// Where Windows keeps this user's installed apps.
fn apps_key(id: &str) -> HSTRING {
    HSTRING::from(format!(
        "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\{id}" // safety-allow: the user's own installed-apps list, approved 2026-11-22
    ))
}

fn set_text(key: &HSTRING, name: &str, value: &str) -> Result<()> {
    let wide: Vec<u16> = value.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: the buffer and its length in bytes describe the same string;
    // only this value under the current user's key is written.
    let status = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            key,
            &HSTRING::from(name),
            REG_SZ,
            Some(wide.as_ptr().cast()),
            (wide.len() * 2) as u32,
        )
    };
    if status.0 == 0 {
        Ok(())
    } else {
        Err(Error::Unavailable("writing the user's registry"))
    }
}

fn set_number(key: &HSTRING, name: &str, value: u32) -> Result<()> {
    let bytes = value.to_le_bytes();
    // SAFETY: as in `set_text`, for one u32.
    let status = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            key,
            &HSTRING::from(name),
            REG_DWORD,
            Some(bytes.as_ptr().cast()),
            bytes.len() as u32,
        )
    };
    if status.0 == 0 {
        Ok(())
    } else {
        Err(Error::Unavailable("writing the user's registry"))
    }
}

fn text(key: &HSTRING, name: &str) -> Option<String> {
    let mut buffer = vec![0u16; 1024];
    let mut size = (buffer.len() * 2) as u32;
    // SAFETY: the buffer and its size in bytes match; the call only reads.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key,
            &HSTRING::from(name),
            RRF_RT_REG_SZ,
            None,
            Some(buffer.as_mut_ptr().cast()),
            Some(&raw mut size),
        )
    };
    if status.0 != 0 {
        return None;
    }
    let units = (size as usize / 2).min(buffer.len());
    let text = String::from_utf16_lossy(&buffer[..units]);
    Some(text.trim_end_matches('\0').to_string())
}

/// What starts under `name` when this user signs in, if anything.
pub fn login_command(name: &str) -> Option<String> {
    text(&login_key(), name)
}

/// Start `command` when this user signs in, or stop doing so.
pub fn set_login_command(name: &str, command: Option<&str>) -> Result<()> {
    match command {
        Some(command) => set_text(&login_key(), name, command),
        None => {
            // SAFETY: removes the one value we wrote; absent is fine.
            let _ = unsafe {
                RegDeleteKeyValueW(HKEY_CURRENT_USER, &login_key(), &HSTRING::from(name))
            };
            Ok(())
        }
    }
}

/// An app as the list of installed apps shows it.
pub struct Entry<'a> {
    pub name: &'a str,
    pub version: &'a str,
    pub publisher: &'a str,
    pub folder: &'a Path,
    pub exe: &'a Path,
    /// The command that takes it off again.
    pub uninstall: &'a str,
    pub size_kb: u32,
}

/// Put the app in this user's list of installed apps, under `id`.
pub fn register_app(id: &str, entry: &Entry) -> Result<()> {
    let key = apps_key(id);
    set_text(&key, "DisplayName", entry.name)?;
    set_text(&key, "DisplayVersion", entry.version)?;
    set_text(&key, "Publisher", entry.publisher)?;
    set_text(&key, "InstallLocation", &entry.folder.display().to_string())?;
    set_text(&key, "DisplayIcon", &entry.exe.display().to_string())?;
    set_text(&key, "UninstallString", entry.uninstall)?;
    set_number(&key, "EstimatedSize", entry.size_kb)?;
    set_number(&key, "NoModify", 1)?;
    set_number(&key, "NoRepair", 1)
}

/// The folder the app registered under `id` was put in.
pub fn registered_folder(id: &str) -> Option<PathBuf> {
    text(&apps_key(id), "InstallLocation")
        .filter(|folder| !folder.is_empty())
        .map(PathBuf::from)
}

/// The version the app registered under `id` said it was.
pub fn registered_version(id: &str) -> Option<String> {
    text(&apps_key(id), "DisplayVersion").filter(|version| !version.is_empty())
}

/// Take the app out of this user's list of installed apps.
pub fn unregister_app(id: &str) {
    // SAFETY: deletes the one key `register_app` wrote; absent is fine.
    let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &apps_key(id)) };
}

/// This user's Start menu folder for programs.
pub fn start_menu() -> Option<PathBuf> {
    let roaming = PathBuf::from(std::env::var_os("APPDATA")?);
    Some(roaming.join("Microsoft\\Windows\\Start Menu\\Programs")) // safety-allow: the user's own Start menu folder, approved 2026-11-22
}

/// Write a shortcut at `link` that opens `target`.
pub fn create_shortcut(link: &Path, target: &Path, description: &str) -> Result<()> {
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
        CoUninitialize, IPersistFile,
    };
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
    use windows::core::Interface;

    // SAFETY: plain COM calls on objects made here; the strings outlive them.
    unsafe {
        let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let made = (|| -> windows::core::Result<()> {
            let shortcut: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            shortcut.SetPath(&HSTRING::from(target.as_os_str()))?;
            shortcut.SetDescription(&HSTRING::from(description))?;
            if let Some(folder) = target.parent() {
                shortcut.SetWorkingDirectory(&HSTRING::from(folder.as_os_str()))?;
            }
            let file: IPersistFile = shortcut.cast()?;
            file.Save(&HSTRING::from(link.as_os_str()), true)
        })();
        if com {
            CoUninitialize();
        }
        made.map_err(Error::Win)
    }
}

/// A yes-or-no question in a plain Windows box; "no" is the safe answer
/// and the one Enter gives unless `yes_first`.
pub fn ask(title: &str, question: &str, yes_first: bool) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{
        IDYES, MB_DEFBUTTON2, MB_ICONQUESTION, MB_SETFOREGROUND, MB_YESNO, MessageBoxW,
    };
    let mut style = MB_YESNO | MB_ICONQUESTION | MB_SETFOREGROUND;
    if !yes_first {
        style |= MB_DEFBUTTON2;
    }
    // SAFETY: a modal box of our own with strings that outlive the call.
    unsafe { MessageBoxW(None, &HSTRING::from(question), &HSTRING::from(title), style) == IDYES }
}

/// A question with Yes, No and Cancel; nothing for Cancel or a closed box.
pub fn choose(title: &str, question: &str) -> Option<bool> {
    use windows::Win32::UI::WindowsAndMessaging::{
        IDNO, IDYES, MB_ICONQUESTION, MB_SETFOREGROUND, MB_YESNOCANCEL, MessageBoxW,
    };
    let style = MB_YESNOCANCEL | MB_ICONQUESTION | MB_SETFOREGROUND;
    // SAFETY: as in `ask`.
    let answer =
        unsafe { MessageBoxW(None, &HSTRING::from(question), &HSTRING::from(title), style) };
    match answer {
        a if a == IDYES => Some(true),
        a if a == IDNO => Some(false),
        _ => None,
    }
}

/// Something to tell the user, in a plain Windows box.
pub fn tell(title: &str, message: &str, problem: bool) {
    use windows::Win32::UI::WindowsAndMessaging::{
        MB_ICONERROR, MB_ICONINFORMATION, MB_OK, MB_SETFOREGROUND, MessageBoxW,
    };
    let icon = if problem {
        MB_ICONERROR
    } else {
        MB_ICONINFORMATION
    };
    // SAFETY: as in `ask`.
    unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(message),
            &HSTRING::from(title),
            MB_OK | icon | MB_SETFOREGROUND,
        );
    }
}

/// Started from a terminal, write to it: a windowed program has no console
/// of its own. Nothing happens when there is no terminal.
pub fn attach_console() {
    use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
    // SAFETY: joins the parent's console when it has one; failing is normal.
    let _ = unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "writes a throwaway value in the user's registry; run by hand"]
    fn a_sign_in_entry_is_written_read_and_removed() {
        let name = "ZetaInstallTest";
        set_login_command(name, Some("\"C:\\nowhere\\zeta-test.exe\" --never")).expect("write");
        assert_eq!(
            login_command(name).as_deref(),
            Some("\"C:\\nowhere\\zeta-test.exe\" --never")
        );
        set_login_command(name, None).expect("remove");
        assert_eq!(login_command(name), None);
    }

    #[test]
    #[ignore = "writes a throwaway key in the user's registry; run by hand"]
    fn an_app_entry_is_written_read_and_removed() {
        let id = "ZetaInstallTest";
        let folder = PathBuf::from("C:\\nowhere\\Zeta test");
        let exe = folder.join("zeta.exe");
        register_app(
            id,
            &Entry {
                name: "Zeta install test",
                version: "0.0.0",
                publisher: "Zeta",
                folder: &folder,
                exe: &exe,
                uninstall: "\"C:\\nowhere\\Zeta test\\zeta.exe\" --uninstall",
                size_kb: 1,
            },
        )
        .expect("register");
        assert_eq!(registered_folder(id), Some(folder));
        unregister_app(id);
        assert_eq!(registered_folder(id), None);
    }
}
