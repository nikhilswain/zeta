// SPDX-License-Identifier: GPL-3.0-or-later
//! Which program is in front, for Screen time. Read-only: asks Windows for
//! the foreground window and its process's file, nothing more; window
//! titles are never read.

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, GetForegroundWindow, GetWindowThreadProcessId,
};
use windows::core::w;

/// One thread's view of the front app. Make it on the thread that uses it.
pub struct Watch {
    /// The last window looked up, so a steady front app costs two calls.
    last: Option<(isize, u32, String)>,
}

impl Default for Watch {
    fn default() -> Self {
        Self::new()
    }
}

impl Watch {
    pub fn new() -> Self {
        use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
        // SAFETY: this thread's own apartment, for the sound check.
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        Self { last: None }
    }

    /// The full path of the program whose window is in front. Nothing
    /// while the PC is locked, or when Windows will not name the program
    /// (one run as administrator).
    pub fn front(&mut self) -> Option<String> {
        // SAFETY: pure queries.
        let (hwnd, pid) = unsafe {
            let hwnd = GetForegroundWindow();
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&raw mut pid));
            (hwnd, pid)
        };
        if hwnd.is_invalid() || pid == 0 {
            return None;
        }
        if let Some((window, owner, path)) = &self.last
            && (*window, *owner) == (hwnd.0 as isize, pid)
        {
            return shown(path);
        }
        let mut path = crate::mixer::image_path(pid)?;
        if file_name(&path).eq_ignore_ascii_case("ApplicationFrameHost.exe") {
            // A Store app: its own process owns a window inside the frame.
            path = hosted(hwnd, pid).unwrap_or(path);
        }
        self.last = Some((hwnd.0 as isize, pid, path.clone()));
        shown(&path)
    }

    /// The program's own name ("Google Chrome"), else its file name.
    pub fn name(&self, path: &str) -> String {
        crate::mixer::app_name(path, 0)
    }

    /// The program is playing sound right now.
    pub fn sounding(&self, path: &str) -> bool {
        let key = path.to_lowercase();
        crate::mixer::list().is_ok_and(|apps| {
            apps.iter()
                .any(|app| app.key == key && app.active && app.peak > 0.001)
        })
    }
}

fn file_name(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or_default()
}

/// The lock and sign-in screens are nobody's screen time.
fn shown(path: &str) -> Option<String> {
    let name = file_name(path);
    let away = ["LockApp.exe", "LogonUI.exe"]
        .iter()
        .any(|lock| name.eq_ignore_ascii_case(lock));
    (!away).then(|| path.to_string())
}

fn hosted(frame: HWND, frame_pid: u32) -> Option<String> {
    // SAFETY: pure queries on a window handle Windows just gave us.
    let pid = unsafe {
        let inner = FindWindowExW(frame, None, w!("Windows.UI.Core.CoreWindow"), None).ok()?;
        let mut pid = 0u32;
        GetWindowThreadProcessId(inner, Some(&raw mut pid));
        pid
    };
    (pid != 0 && pid != frame_pid)
        .then(|| crate::mixer::image_path(pid))
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lock_screens_are_not_apps() {
        assert_eq!(shown(r"C:\Windows\SystemApps\x\LockApp.exe"), None);
        assert_eq!(shown(r"C:\x\logonui.exe"), None);
        assert_eq!(shown(r"C:\a\Code.exe").as_deref(), Some(r"C:\a\Code.exe"));
    }

    /// Read-only: whatever is in front, it has a name.
    #[test]
    fn the_front_app_can_be_read() {
        let mut watch = Watch::new();
        if let Some(path) = watch.front() {
            assert!(!watch.name(&path).is_empty());
            let _ = watch.sounding(&path);
        }
    }
}
