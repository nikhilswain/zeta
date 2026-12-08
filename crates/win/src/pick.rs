// SPDX-License-Identifier: GPL-3.0-or-later
//! Input while the color picker is up: a left click (or Enter/Space) picks,
//! a right click (or Esc) cancels, arrows move the pointer a pixel. Only
//! those are held back from the app below, and only until the first pick or
//! cancel (or two minutes), after which every event passes untouched.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc;
use std::thread::JoinHandle;

use windows::Win32::Foundation::{LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetCursorPos, GetMessageW, HHOOK, KBDLLHOOKSTRUCT,
    LLKHF_INJECTED, LLMHF_INJECTED, MSG, MSLLHOOKSTRUCT, PostThreadMessageW, SetCursorPos,
    SetWindowsHookExW, TranslateMessage, UnhookWindowsHookEx, WH_KEYBOARD_LL, WH_MOUSE_LL,
    WINDOWS_HOOK_ID, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_QUIT, WM_RBUTTONDOWN,
    WM_RBUTTONUP, WM_SYSKEYDOWN,
};

use crate::{Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickInput {
    Pick,
    Cancel,
    Nudge(i32, i32),
}

/// Picking gives up on its own after this long.
const LIMIT_MS: u64 = 120_000;

static ACTIVE: AtomicBool = AtomicBool::new(false);
static STARTED: AtomicU64 = AtomicU64::new(0);
/// A press was held back, so its release is too.
static HELD_LEFT: AtomicBool = AtomicBool::new(false);
static HELD_RIGHT: AtomicBool = AtomicBool::new(false);
static SENDER: Mutex<Option<mpsc::Sender<PickInput>>> = Mutex::new(None);

/// Dropping it removes the hooks.
pub struct PickHook {
    thread_id: u32,
    thread: Option<JoinHandle<()>>,
}

impl PickHook {
    pub fn start() -> Result<(Self, mpsc::Receiver<PickInput>)> {
        let (send, receive) = mpsc::channel();
        *SENDER.lock().unwrap_or_else(|e| e.into_inner()) = Some(send);
        // SAFETY: pure query.
        STARTED.store(unsafe { GetTickCount64() }, Ordering::SeqCst);
        HELD_LEFT.store(false, Ordering::SeqCst);
        HELD_RIGHT.store(false, Ordering::SeqCst);
        ACTIVE.store(true, Ordering::SeqCst);
        let (ready, started) = mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("zeta-pick".into())
            .spawn(move || run(ready))
            .map_err(|_| Error::Unavailable("picker input thread"))?;
        match started.recv() {
            Ok(Ok(thread_id)) => Ok((
                Self {
                    thread_id,
                    thread: Some(thread),
                },
                receive,
            )),
            Ok(Err(err)) => {
                ACTIVE.store(false, Ordering::SeqCst);
                let _ = thread.join();
                Err(err)
            }
            Err(_) => {
                ACTIVE.store(false, Ordering::SeqCst);
                Err(Error::Unavailable("picker input"))
            }
        }
    }
}

impl Drop for PickHook {
    fn drop(&mut self) {
        ACTIVE.store(false, Ordering::SeqCst);
        // The click that picked is still down. Stay until its release is
        // held back too, or the app below gets a release without a press.
        let waited = std::time::Instant::now();
        while (HELD_LEFT.load(Ordering::SeqCst) || HELD_RIGHT.load(Ordering::SeqCst))
            && waited.elapsed() < std::time::Duration::from_millis(600)
        {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        // SAFETY: posting to the hook thread's queue; it unhooks on WM_QUIT.
        unsafe {
            let _ = PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0));
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        *SENDER.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

fn install(
    id: WINDOWS_HOOK_ID,
    proc: unsafe extern "system" fn(i32, WPARAM, LPARAM) -> LRESULT,
) -> Result<HHOOK> {
    // SAFETY: the module handle only satisfies the hook registration; the
    // hook is owned by this thread and removed before it ends.
    unsafe {
        let module = GetModuleHandleW(None).map_err(Error::Win)?;
        SetWindowsHookExW(
            id,
            Some(proc),
            windows::Win32::Foundation::HINSTANCE(module.0),
            0,
        )
        .map_err(Error::Win)
    }
}

fn run(ready: mpsc::Sender<Result<u32>>) {
    let mouse = match install(WH_MOUSE_LL, mouse_proc) {
        Ok(hook) => hook,
        Err(err) => {
            let _ = ready.send(Err(err));
            return;
        }
    };
    let keys = match install(WH_KEYBOARD_LL, key_proc) {
        Ok(hook) => hook,
        Err(err) => {
            // SAFETY: removing the hook installed above.
            unsafe {
                let _ = UnhookWindowsHookEx(mouse);
            }
            let _ = ready.send(Err(err));
            return;
        }
    };
    // SAFETY: pure query.
    let _ = ready.send(Ok(unsafe { GetCurrentThreadId() }));
    let mut message = MSG::default();
    loop {
        // SAFETY: the pump the hooks need on this thread.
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
    // SAFETY: removing the hooks this thread installed.
    unsafe {
        let _ = UnhookWindowsHookEx(keys);
        let _ = UnhookWindowsHookEx(mouse);
    }
}

/// Still picking: not yet picked or cancelled, and not past the limit.
fn active() -> bool {
    if !ACTIVE.load(Ordering::SeqCst) {
        return false;
    }
    // SAFETY: pure query.
    let now = unsafe { GetTickCount64() };
    if now.saturating_sub(STARTED.load(Ordering::SeqCst)) > LIMIT_MS {
        ACTIVE.store(false, Ordering::SeqCst);
        send(PickInput::Cancel);
        return false;
    }
    true
}

fn send(input: PickInput) {
    if let Some(sender) = SENDER.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        let _ = sender.send(input);
    }
}

/// What a button event does: `Some` holds it back, with the input to send.
pub fn mouse_decision(
    message: u32,
    active: bool,
    held_left: bool,
    held_right: bool,
) -> Option<Option<PickInput>> {
    match message {
        WM_LBUTTONDOWN if active => Some(Some(PickInput::Pick)),
        WM_RBUTTONDOWN if active => Some(Some(PickInput::Cancel)),
        WM_LBUTTONUP if held_left => Some(None),
        WM_RBUTTONUP if held_right => Some(None),
        _ => None,
    }
}

/// What a key press does while picking.
pub fn key_decision(vk: u32) -> Option<PickInput> {
    match vk {
        0x1B => Some(PickInput::Cancel),
        0x0D | 0x20 => Some(PickInput::Pick),
        0x25 => Some(PickInput::Nudge(-1, 0)),
        0x26 => Some(PickInput::Nudge(0, -1)),
        0x27 => Some(PickInput::Nudge(1, 0)),
        0x28 => Some(PickInput::Nudge(0, 1)),
        _ => None,
    }
}

unsafe extern "system" fn mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        // SAFETY: for WH_MOUSE_LL, lparam points at an MSLLHOOKSTRUCT.
        let info = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
        if info.flags & LLMHF_INJECTED == 0 {
            let message = wparam.0 as u32;
            let decision = mouse_decision(
                message,
                active(),
                HELD_LEFT.load(Ordering::SeqCst),
                HELD_RIGHT.load(Ordering::SeqCst),
            );
            if let Some(input) = decision {
                match message {
                    WM_LBUTTONDOWN => HELD_LEFT.store(true, Ordering::SeqCst),
                    WM_RBUTTONDOWN => HELD_RIGHT.store(true, Ordering::SeqCst),
                    WM_LBUTTONUP => HELD_LEFT.store(false, Ordering::SeqCst),
                    WM_RBUTTONUP => HELD_RIGHT.store(false, Ordering::SeqCst),
                    _ => {}
                }
                if let Some(input) = input {
                    ACTIVE.store(false, Ordering::SeqCst);
                    send(input);
                }
                return LRESULT(1);
            }
        }
    }
    // SAFETY: passing the event on unchanged.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

unsafe extern "system" fn key_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let message = wparam.0 as u32;
    if code >= 0 && (message == WM_KEYDOWN || message == WM_SYSKEYDOWN) {
        // SAFETY: for WH_KEYBOARD_LL, lparam points at a KBDLLHOOKSTRUCT.
        let info = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        if (info.flags.0 & LLKHF_INJECTED.0) == 0
            && let Some(input) = key_decision(info.vkCode)
            && active()
        {
            if let PickInput::Nudge(dx, dy) = input {
                nudge(dx, dy);
            } else {
                ACTIVE.store(false, Ordering::SeqCst);
            }
            send(input);
            return LRESULT(1);
        }
    }
    // SAFETY: passing the event on unchanged.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

fn nudge(dx: i32, dy: i32) {
    let mut at = POINT::default();
    // SAFETY: pointer queries and moves.
    unsafe {
        if GetCursorPos(&mut at).is_ok() {
            let _ = SetCursorPos(at.x + dx, at.y + dy);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clicks_pick_or_cancel_once_and_releases_follow() {
        assert_eq!(
            mouse_decision(WM_LBUTTONDOWN, true, false, false),
            Some(Some(PickInput::Pick))
        );
        assert_eq!(
            mouse_decision(WM_RBUTTONDOWN, true, false, false),
            Some(Some(PickInput::Cancel))
        );
        assert_eq!(mouse_decision(WM_LBUTTONUP, false, true, false), Some(None));
        assert_eq!(
            mouse_decision(WM_LBUTTONDOWN, false, false, false),
            None,
            "done: clicks pass"
        );
        assert_eq!(mouse_decision(WM_LBUTTONUP, false, false, false), None);
        assert_eq!(key_decision(0x1B), Some(PickInput::Cancel));
        assert_eq!(key_decision(0x27), Some(PickInput::Nudge(1, 0)));
        assert_eq!(key_decision(0x41), None, "letters pass");
    }
}
