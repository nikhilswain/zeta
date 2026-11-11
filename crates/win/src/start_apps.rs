// SPDX-License-Identifier: GPL-3.0-or-later
//! The apps Start lists (the shell's AppsFolder): desktop programs and Store
//! apps alike, their icons, and opening one. Read only, except `launch`.

use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::{DeleteObject, HGDIOBJ};
use windows::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize,
};
use windows::Win32::UI::Shell::{
    BHID_EnumItems, IEnumShellItems, IShellItem, IShellItemImageFactory,
    SHCreateItemFromParsingName, SIGDN, SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING,
    SIIGBF_ICONONLY, ShellExecuteW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{HSTRING, w};

use crate::icons::Icon;
use crate::{Error, Result};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartApp {
    pub name: String,
    /// The shell's name for it: an app id (`Microsoft.WindowsTerminal_…!App`)
    /// or a path.
    pub id: String,
}

/// COM for this thread, for as long as it lives.
struct Com(bool);

impl Com {
    fn init() -> Com {
        // SAFETY: paired with CoUninitialize in Drop when it succeeded.
        Com(unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok())
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: balances the successful CoInitializeEx above.
            unsafe { CoUninitialize() };
        }
    }
}

/// What a person would not open from a search: uninstallers, read-me files
/// and web links.
fn wanted(name: &str, id: &str) -> bool {
    let name = name.to_lowercase();
    let id = id.to_lowercase();
    !name.is_empty()
        && !name.contains("uninstall")
        && !id.starts_with("http")
        && ![
            ".txt", ".pdf", ".chm", ".htm", ".html", ".url", ".rtf", ".ini", ".log",
        ]
        .iter()
        .any(|ext| id.ends_with(ext))
}

/// # Safety
/// `item` must be a live shell item.
unsafe fn name_of(item: &IShellItem, kind: SIGDN) -> Option<String> {
    // SAFETY: the returned string is ours to free, and freed once.
    unsafe {
        let text = item.GetDisplayName(kind).ok()?;
        let out = text.to_string().ok();
        CoTaskMemFree(Some(text.0 as *const _));
        out
    }
}

/// Every app in Start, in the shell's order. Call it off the UI thread.
pub fn list() -> Result<Vec<StartApp>> {
    let _com = Com::init();
    let mut out = Vec::new();
    // SAFETY: shell COM objects used on this thread only; every name string
    // is freed in `name_of`.
    unsafe {
        let folder: IShellItem = SHCreateItemFromParsingName(w!("shell:AppsFolder"), None)?;
        let items: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
        loop {
            let mut got = [None];
            let mut fetched = 0u32;
            if items.Next(&mut got, Some(&mut fetched)).is_err() || fetched == 0 {
                break;
            }
            let Some(item) = got[0].take() else { break };
            let (Some(name), Some(id)) = (
                name_of(&item, SIGDN_NORMALDISPLAY),
                name_of(&item, SIGDN_PARENTRELATIVEPARSING),
            ) else {
                continue;
            };
            if wanted(&name, &id) {
                out.push(StartApp { name, id });
            }
        }
    }
    Ok(out)
}

/// The app's icon, `size` pixels square. Call it off the UI thread.
pub fn icon(id: &str, size: i32) -> Option<Icon> {
    let _com = Com::init();
    let path = HSTRING::from(format!("shell:AppsFolder\\{id}"));
    // SAFETY: the bitmap GetImage hands over is read and then deleted.
    let mut icon = unsafe {
        let item: IShellItemImageFactory = SHCreateItemFromParsingName(&path, None).ok()?;
        let bitmap = item
            .GetImage(SIZE { cx: size, cy: size }, SIIGBF_ICONONLY)
            .ok()?;
        let icon = crate::icons::read_bitmap(bitmap);
        let _ = DeleteObject(HGDIOBJ(bitmap.0));
        icon?
    };
    // The shell's bitmaps carry premultiplied alpha.
    for pixel in icon.rgba.as_chunks_mut::<4>().0 {
        let alpha = u32::from(pixel[3]);
        if alpha > 0 && alpha < 255 {
            for channel in &mut pixel[..3] {
                *channel = (u32::from(*channel) * 255 / alpha).min(255) as u8;
            }
        }
    }
    Some(icon)
}

/// Open an app from Start, as clicking it there would.
pub fn launch(id: &str) -> Result<()> {
    let target = HSTRING::from(format!("shell:AppsFolder\\{id}"));
    // SAFETY: both strings outlive the call; ShellExecuteW only reads them.
    let result = unsafe { ShellExecuteW(None, w!("open"), &target, None, None, SW_SHOWNORMAL) };
    // ShellExecute reports success as a value above 32.
    if result.0 as isize > 32 {
        Ok(())
    } else {
        Err(Error::Unavailable("opening that app"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skips_uninstallers_and_documents() {
        assert!(wanted(
            "Visual Studio Code",
            r"{6D809377}\Microsoft VS Code\Code.exe"
        ));
        assert!(wanted(
            "Terminal",
            "Microsoft.WindowsTerminal_8wekyb3d8bbwe!App"
        ));
        assert!(!wanted("Uninstall 7-Zip", r"C:\x\uninstall.exe"));
        assert!(!wanted("Read me", r"C:\x\README.txt"));
        assert!(!wanted("Website", "https://example.com"));
    }

    #[test]
    fn start_lists_some_apps_with_icons() {
        let apps = list().unwrap();
        assert!(apps.len() > 5, "{} apps", apps.len());
        let found = apps.iter().find_map(|a| icon(&a.id, 32)).expect("an icon");
        assert!(found.width > 0 && found.rgba.as_chunks::<4>().0.iter().any(|p| p[3] > 0));
    }
}
