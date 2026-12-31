// SPDX-License-Identifier: GPL-3.0-or-later
//! Typing, for text snippets: a low-level keyboard hook that reports the
//! characters people type (as characters, never stored or logged here), and
//! typing text back as Unicode keystrokes, so the clipboard is left alone.

use std::sync::Mutex;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::mpsc;
use std::thread::JoinHandle;

use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyState, GetKeyboardLayout, INPUT, INPUT_0, INPUT_KEYBOARD,
    KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, SendInput, ToUnicodeEx,
    VIRTUAL_KEY, VK_BACK, VK_CAPITAL, VK_CONTROL, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN,
    VK_MENU, VK_RCONTROL, VK_RETURN, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SHIFT, VK_TAB,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId,
    HOOKPROC, KBDLLHOOKSTRUCT, LLKHF_INJECTED, MSG, PostThreadMessageW, SetWindowsHookExW,
    TranslateMessage, UnhookWindowsHookEx, WH_KEYBOARD_LL, WM_KEYDOWN, WM_QUIT, WM_SYSKEYDOWN,
};

use crate::{Error, Result};

/// What a key press means for snippet matching.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Typing {
    Char(char),
    Back,
    /// The caret moved or the window changed: forget what was typed.
    Reset,
}

static SINK: Mutex<Option<mpsc::Sender<Typing>>> = Mutex::new(None);
static LAST_WINDOW: AtomicIsize = AtomicIsize::new(0);

/// The hook, on a thread of its own; removed when dropped.
pub struct KeyHook {
    _hook: HookThread,
}

#[derive(Debug)]
pub(crate) struct HookThread {
    thread_id: u32,
    thread: Option<JoinHandle<()>>,
}

impl KeyHook {
    pub fn start(sink: mpsc::Sender<Typing>) -> Result<Self> {
        let hook = HookThread::start(Some(hook_proc), || {})?;
        *SINK.lock().unwrap_or_else(|e| e.into_inner()) = Some(sink);
        Ok(Self { _hook: hook })
    }
}

impl Drop for KeyHook {
    fn drop(&mut self) {
        *SINK.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

impl HookThread {
    pub(crate) fn start(proc: HOOKPROC, init: impl FnOnce() + Send + 'static) -> Result<Self> {
        let (ready, started) = mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("zeta-keys".into())
            .spawn(move || {
                init();
                run_hook(ready, proc)
            })
            .map_err(|_| Error::Unavailable("key hook thread"))?;
        match started.recv() {
            Ok(Ok(thread_id)) => Ok(Self {
                thread_id,
                thread: Some(thread),
            }),
            Ok(Err(err)) => {
                let _ = thread.join();
                Err(err)
            }
            Err(_) => Err(Error::Unavailable("key hook")),
        }
    }
}

impl Drop for HookThread {
    fn drop(&mut self) {
        // SAFETY: posting to the hook thread's queue; it unhooks on WM_QUIT.
        unsafe {
            let _ = PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0));
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn run_hook(ready: mpsc::Sender<Result<u32>>, proc: HOOKPROC) {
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
            WH_KEYBOARD_LL,
            proc,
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

unsafe extern "system" fn hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let down = wparam.0 as u32 == WM_KEYDOWN || wparam.0 as u32 == WM_SYSKEYDOWN;
    if code >= 0 && down {
        // SAFETY: for WH_KEYBOARD_LL, lparam points at a KBDLLHOOKSTRUCT.
        let key = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        // Our own typing comes back injected; it must not match again.
        if key.flags.0 & LLKHF_INJECTED.0 == 0 {
            let events = classify(key.vkCode, key.scanCode);
            if !events.is_empty()
                && let Some(sink) = SINK.lock().unwrap_or_else(|e| e.into_inner()).as_ref()
            {
                for event in events {
                    let _ = sink.send(event);
                }
            }
        }
    }
    // SAFETY: passing the event on unchanged.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

pub(crate) fn held(key: VIRTUAL_KEY) -> bool {
    // SAFETY: plain read.
    unsafe { GetAsyncKeyState(i32::from(key.0)) as u16 & 0x8000 != 0 }
}

fn classify(vk: u32, scan: u32) -> Vec<Typing> {
    let mut events = Vec::new();
    // SAFETY: plain reads of the foreground window and its thread's layout.
    let (window, layout) = unsafe {
        let window = GetForegroundWindow();
        let thread = GetWindowThreadProcessId(window, None);
        (window, GetKeyboardLayout(thread))
    };
    if LAST_WINDOW.swap(window.0 as isize, Ordering::Relaxed) != window.0 as isize {
        events.push(Typing::Reset);
    }
    let modifiers = [
        VK_SHIFT,
        VK_LSHIFT,
        VK_RSHIFT,
        VK_CONTROL,
        VK_LCONTROL,
        VK_RCONTROL,
        VK_MENU,
        VK_LMENU,
        VK_RMENU,
        VK_LWIN,
        VK_RWIN,
        VK_CAPITAL,
    ];
    if modifiers.iter().any(|m| u32::from(m.0) == vk) {
        return events;
    }
    if vk == u32::from(VK_BACK.0) {
        events.push(Typing::Back);
        return events;
    }
    let (ctrl, alt) = (held(VK_CONTROL), held(VK_MENU));
    // Ctrl+Alt together is AltGr, which types characters; either alone, or
    // Win, is a shortcut.
    if ctrl != alt || held(VK_LWIN) || held(VK_RWIN) {
        events.push(Typing::Reset);
        return events;
    }
    let mut state = [0u8; 256];
    if held(VK_SHIFT) {
        state[usize::from(VK_SHIFT.0)] = 0x80;
    }
    if ctrl && alt {
        state[usize::from(VK_CONTROL.0)] = 0x80;
        state[usize::from(VK_MENU.0)] = 0x80;
    }
    // SAFETY: plain read of the toggle state.
    if unsafe { GetKeyState(i32::from(VK_CAPITAL.0)) } & 1 != 0 {
        state[usize::from(VK_CAPITAL.0)] = 0x01;
    }
    let mut buffer = [0u16; 8];
    // SAFETY: buffers on our stack; flag 4 leaves the keyboard state (and
    // dead keys in progress) untouched for the app that gets the key.
    let n = unsafe { ToUnicodeEx(vk, scan, &state, &mut buffer, 4, layout) };
    if n < 0 {
        // A dead key waiting for the next one.
        return events;
    }
    let text = String::from_utf16_lossy(&buffer[..n as usize]);
    let mut chars = text.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) if !c.is_control() => events.push(Typing::Char(c)),
        _ => events.push(Typing::Reset),
    }
    events
}

pub(crate) fn key_input(vk: VIRTUAL_KEY, unit: u16, up: bool) -> INPUT {
    let mut flags = if up {
        KEYEVENTF_KEYUP
    } else {
        KEYBD_EVENT_FLAGS(0)
    };
    if vk.0 == 0 {
        flags |= KEYEVENTF_UNICODE;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: unit,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

/// The key presses that erase `erase` characters and type `text`.
pub fn typing_inputs(erase: usize, text: &str) -> Vec<INPUT> {
    let mut inputs = Vec::new();
    let mut press = |vk: VIRTUAL_KEY, unit: u16| {
        inputs.push(key_input(vk, unit, false));
        inputs.push(key_input(vk, unit, true));
    };
    for _ in 0..erase {
        press(VK_BACK, 0);
    }
    for c in text.chars() {
        match c {
            '\r' => {}
            '\n' => press(VK_RETURN, 0),
            '\t' => press(VK_TAB, 0),
            c => {
                let mut units = [0u16; 2];
                for unit in c.encode_utf16(&mut units) {
                    press(VIRTUAL_KEY(0), *unit);
                }
            }
        }
    }
    inputs
}

/// Erase `erase` characters before the caret and type `text` in their place.
pub fn type_over(erase: usize, text: &str) {
    for chunk in typing_inputs(erase, text).chunks(200) {
        // SAFETY: fully built keyboard inputs.
        unsafe {
            SendInput(chunk, std::mem::size_of::<INPUT>() as i32);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_erases_then_types_unicode() {
        let inputs = typing_inputs(2, "a\nü😀");
        // 2 backspaces, a, Enter, ü, and the emoji as two UTF-16 units; each
        // a press and a release.
        assert_eq!(inputs.len(), 2 * (2 + 1 + 1 + 1 + 2));
        // SAFETY: reading the union member these inputs were built with.
        let ki = |i: usize| unsafe { inputs[i].Anonymous.ki };
        assert_eq!(ki(0).wVk, VK_BACK);
        assert_eq!(ki(4).wScan, u16::from(b'a'));
        assert!(ki(4).dwFlags.contains(KEYEVENTF_UNICODE));
        assert_eq!(ki(6).wVk, VK_RETURN);
        assert!(ki(7).dwFlags.contains(KEYEVENTF_KEYUP));
    }
}
