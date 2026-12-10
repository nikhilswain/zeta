// SPDX-License-Identifier: GPL-3.0-or-later
//! Mouse side buttons as Back and Forward: in the apps listed, the side
//! buttons are replaced by Alt+Left and Alt+Right. Everywhere else (games
//! included) they pass through untouched.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread::JoinHandle;

use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY,
    KEYEVENTF_KEYUP, SendInput, VIRTUAL_KEY, VK_LEFT, VK_MENU, VK_RIGHT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId,
    LLMHF_INJECTED, MSG, MSLLHOOKSTRUCT, PostThreadMessageW, SetWindowsHookExW, TranslateMessage,
    UnhookWindowsHookEx, WH_MOUSE_LL, WM_QUIT, WM_XBUTTONDOWN, WM_XBUTTONUP,
};

use crate::{Error, Result};

/// Which way a side button goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Nav {
    Back,
    Forward,
}

struct Shared {
    /// Lower-case program names, like "discord.exe".
    apps: Vec<String>,
    worker: Option<mpsc::Sender<Nav>>,
}

static SHARED: Mutex<Shared> = Mutex::new(Shared {
    apps: Vec::new(),
    worker: None,
});
/// A press was swallowed, so its release must be too (per button).
static HELD: [AtomicBool; 2] = [AtomicBool::new(false), AtomicBool::new(false)];

pub struct SideButtons {
    thread_id: u32,
    thread: Option<JoinHandle<()>>,
}

impl SideButtons {
    pub fn start(apps: &[String]) -> Result<Self> {
        let (send, receive) = mpsc::channel::<Nav>();
        std::thread::Builder::new()
            .name("zeta-sidebuttons-keys".into())
            .spawn(move || {
                while let Ok(nav) = receive.recv() {
                    press(nav);
                }
            })
            .map_err(|_| Error::Unavailable("side button worker"))?;
        {
            let mut shared = SHARED.lock().unwrap_or_else(|e| e.into_inner());
            shared.worker = Some(send);
        }
        set_apps(apps);
        let (ready, started) = mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("zeta-sidebuttons".into())
            .spawn(move || run_hook(ready))
            .map_err(|_| Error::Unavailable("side button hook thread"))?;
        match started.recv() {
            Ok(Ok(thread_id)) => Ok(Self {
                thread_id,
                thread: Some(thread),
            }),
            Ok(Err(err)) => {
                let _ = thread.join();
                Err(err)
            }
            Err(_) => Err(Error::Unavailable("side button hook")),
        }
    }

    pub fn update(&self, apps: &[String]) {
        set_apps(apps);
    }
}

fn set_apps(apps: &[String]) {
    let mut shared = SHARED.lock().unwrap_or_else(|e| e.into_inner());
    shared.apps = apps.iter().map(|a| a.to_ascii_lowercase()).collect();
}

impl Drop for SideButtons {
    fn drop(&mut self) {
        // SAFETY: posting to the hook thread's queue; it unhooks on WM_QUIT.
        unsafe {
            let _ = PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0));
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        let mut shared = SHARED.lock().unwrap_or_else(|e| e.into_inner());
        // Dropping the sender ends the worker.
        shared.worker = None;
        shared.apps.clear();
    }
}

fn run_hook(ready: mpsc::Sender<Result<u32>>) {
    // SAFETY: the module handle only satisfies the hook registration.
    let module = match unsafe { GetModuleHandleW(None) } {
        Ok(module) => module,
        Err(err) => {
            let _ = ready.send(Err(Error::Win(err)));
            return;
        }
    };
    // SAFETY: a low-level hook owned by this thread, removed before it ends.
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
    // SAFETY: pure query.
    let _ = ready.send(Ok(unsafe { GetCurrentThreadId() }));
    let mut message = MSG::default();
    loop {
        // SAFETY: the pump the hook needs on this thread.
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

/// Whether the hook should look at this side button event. A press made by
/// another program is not ours to change. With the Back button as the trigger
/// of Scroll without a wheel, the hand's own presses of it belong to that,
/// and the click it sends afterwards (`from_scroll`) stands for the hand's.
pub fn ours(button: u16, injected: bool, from_scroll: bool, scroll_takes_back: bool) -> bool {
    match button {
        1 if scroll_takes_back => from_scroll,
        1 | 2 => !injected,
        _ => false,
    }
}

/// What a side button event should do: `None` passes it on.
pub fn decide(
    down: bool,
    button: u16,
    front_app: &str,
    apps: &[String],
    held: bool,
) -> Option<Option<Nav>> {
    let nav = match button {
        1 => Nav::Back,
        2 => Nav::Forward,
        _ => return None,
    };
    if !down {
        // A release goes where its press went.
        return held.then_some(None);
    }
    apps.iter()
        .any(|a| a.eq_ignore_ascii_case(front_app))
        .then_some(Some(nav))
}

unsafe extern "system" fn hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let message = wparam.0 as u32;
    if code >= 0 && (message == WM_XBUTTONDOWN || message == WM_XBUTTONUP) {
        // SAFETY: for WH_MOUSE_LL, lparam points at an MSLLHOOKSTRUCT.
        let info = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
        let button = (info.mouseData >> 16) as u16;
        let injected = info.flags & LLMHF_INJECTED != 0;
        let from_scroll = injected && info.dwExtraInfo == crate::scroll::ZETA_TAG;
        if ours(
            button,
            injected,
            from_scroll,
            crate::dragscroll::takes_back(),
        ) {
            let slot = &HELD[usize::from(button - 1)];
            let down = message == WM_XBUTTONDOWN;
            let shared = SHARED.lock().unwrap_or_else(|e| e.into_inner());
            let app = if down && !shared.apps.is_empty() {
                front_app()
            } else {
                String::new()
            };
            if let Some(nav) = decide(
                down,
                button,
                &app,
                &shared.apps,
                slot.load(Ordering::Relaxed),
            ) {
                slot.store(down, Ordering::Relaxed);
                if let (Some(nav), Some(worker)) = (nav, &shared.worker) {
                    let _ = worker.send(nav);
                }
                // Swallowed: the app never sees the side button.
                return LRESULT(1);
            }
        }
    }
    // SAFETY: passing the event on unchanged.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

fn front_app() -> String {
    // SAFETY: pure queries.
    let pid = unsafe {
        let mut pid = 0u32;
        GetWindowThreadProcessId(GetForegroundWindow(), Some(&raw mut pid));
        pid
    };
    if pid == 0 {
        return String::new();
    }
    crate::scroll::process_name(pid).unwrap_or_default()
}

fn key(vk: VIRTUAL_KEY, up: bool, extended: bool) -> INPUT {
    let mut flags = if up {
        KEYEVENTF_KEYUP
    } else {
        KEYBD_EVENT_FLAGS(0)
    };
    if extended {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn press(nav: Nav) {
    let arrow = match nav {
        Nav::Back => VK_LEFT,
        Nav::Forward => VK_RIGHT,
    };
    let inputs = [
        key(VK_MENU, false, false),
        key(arrow, false, true),
        key(arrow, true, true),
        key(VK_MENU, true, false),
    ];
    // SAFETY: fully built keyboard inputs.
    unsafe {
        SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_back_button_is_shared_with_scroll_without_a_wheel() {
        // Alone: the hand's presses, never another program's.
        assert!(ours(1, false, false, false));
        assert!(ours(2, false, false, false));
        assert!(!ours(1, true, false, false));
        assert!(!ours(1, true, true, false));
        // Back is the scroll trigger: only the click it sends after a hold
        // that scrolled nothing. Forward is untouched by all this.
        assert!(!ours(1, false, false, true));
        assert!(ours(1, true, true, true));
        assert!(!ours(1, true, false, true));
        assert!(ours(2, false, false, true));
        assert!(!ours(3, false, false, false));
    }

    #[test]
    fn only_listed_apps_get_back_and_forward() {
        let apps = vec!["Discord.exe".to_string()];
        assert_eq!(
            decide(true, 1, "discord.exe", &apps, false),
            Some(Some(Nav::Back))
        );
        assert_eq!(
            decide(true, 2, "Discord.exe", &apps, false),
            Some(Some(Nav::Forward))
        );
        assert_eq!(
            decide(true, 1, "game.exe", &apps, false),
            None,
            "games keep their buttons"
        );
        assert_eq!(
            decide(false, 1, "", &apps, true),
            Some(None),
            "release follows its press"
        );
        assert_eq!(decide(false, 1, "", &apps, false), None);
        assert_eq!(decide(true, 3, "discord.exe", &apps, false), None);
    }

    #[test]
    fn the_hook_installs_and_removes_cleanly() {
        let hook = SideButtons::start(&["x.exe".to_string()]).expect("hook installs");
        hook.update(&[]);
        drop(hook);
        let again = SideButtons::start(&[]).expect("hook reinstalls");
        drop(again);
    }
}
