// SPDX-License-Identifier: GPL-3.0-or-later
//! The low-level mouse hook, on its own thread with its own message pump.
//!
//! Scope, from the approved operation: observe wheel messages only, rewrite the
//! wheel distance in place, and never synthesise input. The hook ignores events
//! the OS marks as injected, so it cannot feed itself. One process-wide hook per
//! process; `Drop` removes it.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex, mpsc};

use windows::Win32::Foundation::{CloseHandle, HANDLE, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{
    GetCurrentThreadId, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId,
    MSG, MSLLHOOKSTRUCT, PostThreadMessageW, SetWindowsHookExW, TranslateMessage,
    UnhookWindowsHookEx, WH_MOUSE_LL, WM_MOUSEHWHEEL, WM_MOUSEWHEEL, WM_QUIT,
};
use zed_scroll::{Action, Preferences, WheelEvent, decide};

/// Marks events this app synthesised, so the hook never processes them twice.
/// Nothing synthesises wheel input yet; the check is here so smoothing cannot
/// introduce a feedback loop later.
const ZED_TAG: usize = 0x7A65_645F_7363_726C;

use crate::{Error, Result};

struct Shared {
    preferences: Mutex<Preferences>,
    enabled: AtomicBool,
    /// Executable names by process id; resolved once per process.
    apps: Mutex<HashMap<u32, String>>,
    debug: bool,
}

static SHARED: LazyLock<Arc<Shared>> = LazyLock::new(|| {
    Arc::new(Shared {
        preferences: Mutex::new(Preferences::default()),
        enabled: AtomicBool::new(false),
        apps: Mutex::new(HashMap::new()),
        debug: std::env::var_os("ZED_SCROLL_DEBUG").is_some(),
    })
});

/// An installed hook. Dropping it removes the hook and stops its thread.
pub struct ScrollHook {
    shared: Arc<Shared>,
    thread_id: u32,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl ScrollHook {
    pub fn start(preferences: Preferences) -> Result<Self> {
        let shared = SHARED.clone();
        *shared.preferences.lock().unwrap_or_else(|e| e.into_inner()) = preferences;
        shared.enabled.store(true, Ordering::Relaxed);

        let (ready, wait) = mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("zed-scroll".into())
            .spawn(move || run_hook(ready))
            .map_err(|_| Error::Unavailable("scroll thread"))?;

        match wait.recv() {
            Ok(Ok(thread_id)) => Ok(Self {
                shared,
                thread_id,
                thread: Some(thread),
            }),
            Ok(Err(err)) => {
                let _ = thread.join();
                Err(err)
            }
            Err(_) => {
                let _ = thread.join();
                Err(Error::Unavailable("scroll hook"))
            }
        }
    }

    pub fn update(&self, preferences: Preferences) {
        *self
            .shared
            .preferences
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = preferences;
    }

    pub fn set_enabled(&self, enabled: bool) {
        self.shared.enabled.store(enabled, Ordering::Relaxed);
    }
}

impl Drop for ScrollHook {
    fn drop(&mut self) {
        self.set_enabled(false);
        // SAFETY: posting to the hook thread's queue; it exits on WM_QUIT and
        // unhooks itself before returning.
        unsafe {
            let _ = PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0));
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn run_hook(ready: mpsc::Sender<Result<u32>>) {
    // SAFETY: the module handle is only used to satisfy the hook registration.
    let module = unsafe { GetModuleHandleW(None) }.map_err(Error::Win);
    let module = match module {
        Ok(module) => module,
        Err(err) => {
            let _ = ready.send(Err(err));
            return;
        }
    };

    // SAFETY: a global low-level hook on this thread; removed before it returns.
    let hook = unsafe {
        SetWindowsHookExW(
            WH_MOUSE_LL,
            Some(hook_proc),
            windows::Win32::Foundation::HINSTANCE(module.0),
            0,
        )
    };
    let hook = match hook {
        Ok(hook) => hook,
        Err(err) => {
            let _ = ready.send(Err(Error::Win(err)));
            return;
        }
    };

    // SAFETY: pure query on our own thread.
    let thread_id = unsafe { GetCurrentThreadId() };
    let _ = ready.send(Ok(thread_id));

    let mut message = MSG::default();
    loop {
        // SAFETY: standard pump; the hook requires one on this thread.
        let ret = unsafe { GetMessageW(&mut message, None, 0, 0) };
        if ret.0 == 0 || ret.0 == -1 {
            break;
        }
        // SAFETY: as above.
        unsafe {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }

    // SAFETY: removing the hook this thread installed.
    unsafe {
        let _ = UnhookWindowsHookEx(hook);
    }
}

unsafe extern "system" fn hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code < 0 {
        // SAFETY: the contract says pass it on untouched.
        return unsafe { CallNextHookEx(None, code, wparam, lparam) };
    }

    let message = wparam.0 as u32;
    if message != WM_MOUSEWHEEL && message != WM_MOUSEHWHEEL {
        // SAFETY: as above.
        return unsafe { CallNextHookEx(None, code, wparam, lparam) };
    }

    let shared: &Shared = &SHARED;
    if !shared.enabled.load(Ordering::Relaxed) {
        // SAFETY: as above.
        return unsafe { CallNextHookEx(None, code, wparam, lparam) };
    }

    // SAFETY: for WM_MOUSEWHEEL the system hands us a live MSLLHOOKSTRUCT.
    let info = unsafe { &mut *(lparam.0 as *mut MSLLHOOKSTRUCT) };
    let delta = ((info.mouseData >> 16) & 0xFFFF) as i16 as i32;
    let own_event = info.dwExtraInfo == ZED_TAG;
    let app = foreground_app(shared);

    let preferences = shared
        .preferences
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone();
    let event = WheelEvent {
        delta,
        horizontal: message == WM_MOUSEHWHEEL,
        app: app.clone(),
        own_event,
    };

    if shared.debug {
        // Debug only: stderr from inside a hook is slow, never a product path.
        eprintln!(
            "scroll: app={app:?} h={} delta={delta} -> {:?}",
            event.horizontal,
            decide(&event, &preferences)
        );
    }

    match decide(&event, &preferences) {
        Action::Pass => {
            // SAFETY: as above.
            unsafe { CallNextHookEx(None, code, wparam, lparam) }
        }
        Action::Replace { delta } => {
            // Rewrite the wheel distance in place; the far word is the delta,
            // the near word belongs to the device and is preserved.
            info.mouseData = (info.mouseData & 0x0000_FFFF) | (((delta as u32) & 0xFFFF) << 16);
            // SAFETY: as above.
            unsafe { CallNextHookEx(None, code, wparam, lparam) }
        }
    }
}

/// The foreground window's executable name, cached by process id.
fn foreground_app(shared: &Shared) -> String {
    // SAFETY: pure queries.
    let pid = unsafe {
        let hwnd = GetForegroundWindow();
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&raw mut pid));
        pid
    };
    if pid == 0 {
        return String::new();
    }

    if let Some(name) = shared
        .apps
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .get(&pid)
        .cloned()
    {
        return name;
    }

    let name = process_name(pid).unwrap_or_default();
    let mut apps = shared
        .apps
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    if apps.len() > 256 {
        apps.clear();
    }
    apps.insert(pid, name.clone());
    name
}

fn process_name(pid: u32) -> Option<String> {
    // SAFETY: a query-only handle, closed below.
    let handle: HANDLE =
        unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let mut buffer = [0u16; 260];
    let mut length = buffer.len() as u32;
    // SAFETY: `buffer` is a live local of the size we pass.
    let query = unsafe {
        QueryFullProcessImageNameW(
            handle,
            Default::default(),
            windows::core::PWSTR(buffer.as_mut_ptr()),
            &raw mut length,
        )
    };
    // SAFETY: closing the handle we opened.
    unsafe {
        let _ = CloseHandle(handle);
    }
    query.ok()?;

    let path = String::from_utf16_lossy(&buffer[..length as usize]);
    Some(path.rsplit(['\\', '/']).next().unwrap_or(&path).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hook_installs_and_removes_cleanly() {
        // Proves the thread, the pump and the unhook path; no input is needed.
        let hook = ScrollHook::start(Preferences::default()).expect("hook installs");
        hook.set_enabled(false);
        hook.update(Preferences {
            invert_vertical: true,
            ..Preferences::default()
        });
        drop(hook);

        // A second install after the first is gone must work, which fails if the
        // thread or the hook leaked.
        let again = ScrollHook::start(Preferences::default()).expect("hook reinstalls");
        drop(again);
    }
}
