// SPDX-License-Identifier: GPL-3.0-or-later
//! Installed Windows apps, as Settings > Apps lists them (the Uninstall keys
//! in the registry, read only), and starting an app's own uninstaller.

use windows::Win32::Foundation::{CloseHandle, ERROR_NO_MORE_ITEMS, WAIT_OBJECT_0};
use windows::Win32::System::Registry::HKEY_LOCAL_MACHINE; // safety-allow: read, never written
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY, REG_SAM_FLAGS,
    RRF_RT_REG_DWORD, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ, RegCloseKey, RegEnumKeyExW,
    RegGetValueW, RegOpenKeyExW,
};
use windows::core::{HSTRING, PCWSTR, PWSTR, w};

use crate::{Error, Result};

/// One Uninstall key's values; empty strings for values it lacks.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RegApp {
    /// Where it came from: "HKLM", "HKLM32" or "HKCU", and the key's name. (safety-allow: read only)
    pub hive: &'static str,
    pub key: String,
    pub name: String,
    pub version: String,
    pub publisher: String,
    /// `YYYYMMDD`, when the installer wrote it.
    pub date: String,
    pub size_kb: Option<u32>,
    pub location: String,
    pub uninstall: String,
    /// Hidden from Settings > Apps: a part of something else.
    pub system: bool,
    /// An update or a part of another entry.
    pub child: bool,
}

/// Every app in the Uninstall keys, 64-bit, 32-bit and per-user.
pub fn installed() -> Vec<RegApp> {
    let views: [(HKEY, REG_SAM_FLAGS, &'static str); 3] = [
        (HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY, "HKLM"), // safety-allow: the Uninstall keys are read, never written
        (HKEY_LOCAL_MACHINE, KEY_WOW64_32KEY, "HKLM32"), // safety-allow: the Uninstall keys are read, never written
        (HKEY_CURRENT_USER, REG_SAM_FLAGS(0), "HKCU"),
    ];
    let mut out = Vec::new();
    for (hive, view, label) in views {
        let mut root = HKEY::default();
        // SAFETY: a read-only key, closed below; every buffer is local.
        unsafe {
            if RegOpenKeyExW(
                hive,
                w!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall"),
                0,
                KEY_READ | view,
                &mut root,
            )
            .is_err()
            {
                continue;
            }
            let mut index = 0;
            loop {
                let mut name = [0u16; 256];
                let mut len = name.len() as u32;
                let status = RegEnumKeyExW(
                    root,
                    index,
                    PWSTR(name.as_mut_ptr()),
                    &mut len,
                    None,
                    PWSTR::null(),
                    None,
                    None,
                );
                index += 1;
                if status == ERROR_NO_MORE_ITEMS {
                    break;
                }
                if status.is_err() {
                    continue;
                }
                let key = String::from_utf16_lossy(&name[..len as usize]);
                let sub = HSTRING::from(key.as_str());
                let text = |value: PCWSTR| read_text(root, &sub, value);
                let dword = |value: PCWSTR| read_dword(root, &sub, value);
                out.push(RegApp {
                    hive: label,
                    name: text(w!("DisplayName")),
                    version: text(w!("DisplayVersion")),
                    publisher: text(w!("Publisher")),
                    date: text(w!("InstallDate")),
                    size_kb: dword(w!("EstimatedSize")),
                    location: text(w!("InstallLocation")),
                    uninstall: text(w!("UninstallString")),
                    system: dword(w!("SystemComponent")) == Some(1),
                    child: !text(w!("ParentKeyName")).is_empty()
                        || matches!(
                            text(w!("ReleaseType")).as_str(),
                            "Update" | "Hotfix" | "Security Update"
                        ),
                    key,
                });
            }
            let _ = RegCloseKey(root);
        }
    }
    out
}

fn read_text(root: HKEY, sub: &HSTRING, value: PCWSTR) -> String {
    let mut buf = [0u16; 2048];
    let mut size = (buf.len() * 2) as u32;
    // SAFETY: the buffer and its byte size describe the same array.
    let status = unsafe {
        RegGetValueW(
            root,
            sub,
            value,
            RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    if status.is_err() {
        return String::new();
    }
    let len = (size as usize / 2).min(buf.len());
    let text = &buf[..len];
    let end = text.iter().position(|&c| c == 0).unwrap_or(text.len());
    String::from_utf16_lossy(&text[..end]).trim().to_string()
}

fn read_dword(root: HKEY, sub: &HSTRING, value: PCWSTR) -> Option<u32> {
    let mut out = 0u32;
    let mut size = 4u32;
    // SAFETY: the buffer and its size describe the same u32.
    let status = unsafe {
        RegGetValueW(
            root,
            sub,
            value,
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut out).cast()),
            Some(&mut size),
        )
    };
    status.is_ok().then_some(out)
}

/// Start an app's own uninstaller, visibly, and wait until it closes.
/// Windows asks for permission itself when the uninstaller needs it.
pub fn run_and_wait(program: &str, args: &str) -> Result<()> {
    use windows::Win32::System::Threading::{INFINITE, WaitForSingleObject};
    use windows::Win32::UI::Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let program = HSTRING::from(program);
    let args = HSTRING::from(args);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: w!("open"),
        lpFile: PCWSTR(program.as_ptr()),
        lpParameters: PCWSTR(args.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // SAFETY: the strings outlive the call; the process handle is waited on
    // and closed once.
    unsafe {
        ShellExecuteExW(&mut info)?;
        if info.hProcess.is_invalid() {
            return Err(Error::Unavailable(
                "the uninstaller handed over to another program",
            ));
        }
        let waited = WaitForSingleObject(info.hProcess, INFINITE);
        let _ = CloseHandle(info.hProcess);
        if waited != WAIT_OBJECT_0 {
            return Err(Error::Unavailable("waiting for the uninstaller"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_list_has_named_apps() {
        let apps = super::installed();
        assert!(
            apps.iter()
                .any(|a| !a.name.is_empty() && !a.uninstall.is_empty())
        );
    }
}
