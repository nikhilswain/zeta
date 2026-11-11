// SPDX-License-Identifier: GPL-3.0-or-later
//! Choosing a folder, and the PC's fixed drives.

use std::path::PathBuf;

use windows::Win32::Foundation::HWND;
use windows::core::PCWSTR;

/// The standard folder picker; `None` when cancelled. Blocks, so call it off
/// the UI thread; `owner` is the raw HWND to sit over.
pub fn pick_folder(owner: isize, title: &str) -> Option<PathBuf> {
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
        CoTaskMemFree, CoUninitialize,
    };
    use windows::Win32::UI::Shell::{
        FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog, SIGDN_FILESYSPATH,
    };
    let title: Vec<u16> = title.encode_utf16().chain(Some(0)).collect();
    // SAFETY: COM is set up for this thread for the dialog's life; the title
    // buffer outlives the modal call and the returned name is freed once.
    unsafe {
        let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let picked = (|| -> windows::core::Result<PathBuf> {
            let dialog: IFileOpenDialog =
                CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
            dialog.SetOptions(dialog.GetOptions()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM)?;
            dialog.SetTitle(PCWSTR(title.as_ptr()))?;
            dialog.Show(HWND(owner as *mut _))?;
            let name = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
            let path = name.to_string();
            CoTaskMemFree(Some(name.0 as *const _));
            Ok(PathBuf::from(path.unwrap_or_default()))
        })();
        if com {
            CoUninitialize();
        }
        picked.ok().filter(|p| !p.as_os_str().is_empty())
    }
}

/// Every fixed (internal) drive's root, like `C:\`.
pub fn fixed_drives() -> Vec<PathBuf> {
    use windows::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives};
    const DRIVE_FIXED: u32 = 3;
    // SAFETY: plain queries; each root string is NUL-terminated and lives
    // across its call.
    let mask = unsafe { GetLogicalDrives() };
    (0..26u8)
        .filter(|i| mask & (1 << i) != 0)
        .filter_map(|i| {
            let root = format!("{}:\\", (b'A' + i) as char);
            let wide: Vec<u16> = root.encode_utf16().chain(Some(0)).collect();
            let kind = unsafe { GetDriveTypeW(PCWSTR(wide.as_ptr())) };
            (kind == DRIVE_FIXED).then(|| PathBuf::from(root))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_windows_drive_is_fixed() {
        let system = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
        let drives = super::fixed_drives();
        assert!(
            drives
                .iter()
                .any(|d| d.to_string_lossy().starts_with(&system))
        );
    }
}
