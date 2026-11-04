// SPDX-License-Identifier: GPL-3.0-or-later
//! The low-level mouse hook, on its own thread with its own message pump.
//!
//! Approved scope: observe wheel messages, rewrite the distance in place, and —
//! for smoothing and for the axis change a hook cannot do in place — inject
//! frames that carry [`ZED_TAG`]. The rules that keep that safe:
//!
//! * our own frames are tagged and skipped, so the hook cannot feed itself;
//! * an event is swallowed only after a frame was emitted successfully;
//! * a full queue or a blocked emitter passes the original event through;
//! * two consecutive emission failures stop emission until the settings change.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex, mpsc};

use windows::Win32::Foundation::{CloseHandle, HANDLE, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{
    GetCurrentThreadId, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_HWHEEL, MOUSEEVENTF_WHEEL,
    MOUSEINPUT, SendInput, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId,
    KillTimer, MSG, MSLLHOOKSTRUCT, PostThreadMessageW, SetTimer, SetWindowsHookExW,
    TranslateMessage, UnhookWindowsHookEx, WH_MOUSE_LL, WM_MOUSEHWHEEL, WM_MOUSEWHEEL, WM_QUIT,
    WM_TIMER,
};
use zed_scroll::{Action, Modifiers, Preferences, WheelEvent, decide, frame_deltas};

use crate::{Error, Result};

/// Marks events this app synthesised, so the hook never processes them twice.
/// Deliberately 32-bit: `dwExtraInfo` reaches a low-level hook truncated to its
/// low half, so a wider tag would never compare equal.
const ZED_TAG: usize = 0x5A45_4453; // "ZEDS"

const TIMER_ID: usize = 1;
/// One frame every 16 ms; eight frames is a ~130 ms glide per notch.
const FRAME_MS: u32 = 16;
/// Frames waiting to be emitted; beyond this the original event passes through.
const MAX_QUEUE: usize = 48;

struct Frame {
    horizontal: bool,
    delta: i32,
}

#[derive(Default)]
struct Emission {
    queue: VecDeque<Frame>,
    /// When the next frame is due. WM_TIMER does not queue duplicates, so a
    /// slow tick must be able to catch up by time rather than by tick count.
    next_due: Option<std::time::Instant>,
    failures: u32,
    blocked: bool,
}

struct Shared {
    preferences: Mutex<Preferences>,
    enabled: AtomicBool,
    /// Executable names by process id; resolved once per process.
    apps: Mutex<HashMap<u32, String>>,
    emission: Mutex<Emission>,
    debug: AtomicBool,
    /// Wheel events the hook has seen, for the probe's "none seen" verdict.
    events: AtomicU64,
}

static SHARED: LazyLock<Arc<Shared>> = LazyLock::new(|| {
    Arc::new(Shared {
        preferences: Mutex::new(Preferences::default()),
        enabled: AtomicBool::new(false),
        apps: Mutex::new(HashMap::new()),
        emission: Mutex::new(Emission::default()),
        debug: AtomicBool::new(std::env::var_os("ZED_SCROLL_DEBUG").is_some()),
        events: AtomicU64::new(0),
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
        shared.reset_emission();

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
        // New settings get a fresh chance at emitting.
        self.shared.reset_emission();
    }

    /// Wheel events seen since the process started.
    pub fn event_count(&self) -> u64 {
        self.shared.events.load(Ordering::Relaxed)
    }

    /// Turn per-event logging on or off while the hook runs.
    pub fn set_debug(&self, debug: bool) {
        self.shared.debug.store(debug, Ordering::Relaxed);
    }

    pub fn set_enabled(&self, enabled: bool) {
        self.shared.enabled.store(enabled, Ordering::Relaxed);
        if !enabled {
            self.shared.reset_emission();
        }
    }
}

impl Shared {
    fn reset_emission(&self) {
        let mut emission = self.emission.lock().unwrap_or_else(|e| e.into_inner());
        emission.queue.clear();
        emission.next_due = None;
        emission.failures = 0;
        emission.blocked = false;
        // SAFETY: our own thread's timer; absent is fine.
        unsafe {
            let _ = KillTimer(None, TIMER_ID);
        }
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
        if message.message == WM_TIMER {
            pump_due_frames();
            continue;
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

/// Emit every frame whose deadline has passed, then stop or re-arm the timer.
fn pump_due_frames() {
    let shared: &Shared = &SHARED;
    let now = std::time::Instant::now();
    let mut emission = shared.emission.lock().unwrap_or_else(|e| e.into_inner());
    let frame_time = std::time::Duration::from_millis(u64::from(FRAME_MS));
    let mut emitted = 0u32;

    while let Some(frame) = emission.queue.pop_front() {
        let due = emission.next_due.unwrap_or(now);
        if now < due {
            emission.queue.push_front(frame);
            break;
        }
        if !emit(&frame) {
            emission.failures += 1;
            if emission.failures >= 2 {
                emission.blocked = true;
                emission.queue.clear();
                if shared.debug.load(Ordering::Relaxed) {
                    eprintln!("scroll: emission blocked after two failures");
                }
                break;
            }
            // Try this frame again on the next tick.
            emission.queue.push_front(frame);
            break;
        }
        emission.failures = 0;
        emission.next_due = Some(due + frame_time);
        emitted += 1;
        if emitted >= 16 {
            break;
        }
    }

    if emission.queue.is_empty() {
        emission.next_due = None;
        // SAFETY: stopping our own timer.
        unsafe {
            let _ = KillTimer(None, TIMER_ID);
        }
    } else {
        // SAFETY: keeping our own timer alive for the next frame.
        unsafe {
            SetTimer(None, TIMER_ID, FRAME_MS, None);
        }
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
    shared.events.fetch_add(1, Ordering::Relaxed);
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
        modifiers: held_modifiers(),
        own_event,
    };
    let action = decide(&event, &preferences);

    if shared.debug.load(Ordering::Relaxed) {
        // Debug only: stderr from a hook is slow, never a product path.
        eprintln!(
            "scroll: app={app:?} h={} delta={delta} extra=0x{:x} -> {action:?}",
            event.horizontal, info.dwExtraInfo
        );
    }

    match action {
        Action::Pass => {
            // SAFETY: as above.
            unsafe { CallNextHookEx(None, code, wparam, lparam) }
        }
        Action::Replace { delta } => {
            // Rewrite the wheel distance in place; the near word belongs to the
            // device and is preserved.
            info.mouseData = (info.mouseData & 0x0000_FFFF) | (((delta as u32) & 0xFFFF) << 16);
            // SAFETY: as above.
            unsafe { CallNextHookEx(None, code, wparam, lparam) }
        }
        Action::Emit {
            horizontal,
            delta,
            frames,
        } => {
            if deliver(shared, horizontal, delta, frames) {
                // Swallow the original only once a frame was delivered.
                LRESULT(1)
            } else {
                // SAFETY: nothing was delivered, so the original must be used.
                unsafe { CallNextHookEx(None, code, wparam, lparam) }
            }
        }
    }
}

/// Queue every frame, start the timer, and only then allow the original to be
/// swallowed. Emitting from inside the hook callback races with the very event
/// being handled; the pump does all of it.
fn deliver(shared: &Shared, horizontal: bool, delta: i32, frames: u32) -> bool {
    let pieces = frame_deltas(delta, frames);
    let mut emission = shared.emission.lock().unwrap_or_else(|e| e.into_inner());

    if emission.blocked || emission.queue.len() + pieces.len() > MAX_QUEUE {
        return false;
    }

    for piece in &pieces {
        emission.queue.push_back(Frame {
            horizontal,
            delta: *piece,
        });
    }
    emission.next_due = Some(std::time::Instant::now());

    // SAFETY: a timer on this thread. If it cannot start, take the frames back
    // and let the original event through instead of swallowing it.
    let timer = unsafe { SetTimer(None, TIMER_ID, FRAME_MS, None) };
    if timer == 0 {
        for _ in 0..pieces.len() {
            emission.queue.pop_back();
        }
        if emission.queue.is_empty() {
            emission.next_due = None;
        }
        return false;
    }
    true
}

fn emit(frame: &Frame) -> bool {
    let input = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx: 0,
                dy: 0,
                mouseData: frame.delta as u32,
                dwFlags: if frame.horizontal {
                    MOUSEEVENTF_HWHEEL
                } else {
                    MOUSEEVENTF_WHEEL
                },
                time: 0,
                dwExtraInfo: ZED_TAG,
            },
        },
    };
    // SAFETY: one well-formed mouse input, tagged so the hook skips it.
    let sent = unsafe { SendInput(&[input], std::mem::size_of::<INPUT>() as i32) };
    sent == 1
}

fn held_modifiers() -> Modifiers {
    // SAFETY: pure key-state queries.
    let down = |key: windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY| {
        (unsafe { GetAsyncKeyState(key.0 as i32) } as u16 & 0x8000) != 0
    };
    Modifiers {
        ctrl: down(VK_CONTROL),
        alt: down(VK_MENU),
        shift: down(VK_SHIFT),
        win: down(VK_LWIN) || down(VK_RWIN),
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

    #[test]
    fn a_tagged_event_is_never_processed() {
        let preferences = Preferences {
            invert_vertical: true,
            ..Preferences::default()
        };
        let event = WheelEvent {
            delta: 120,
            horizontal: false,
            app: String::new(),
            modifiers: Modifiers::default(),
            own_event: true,
        };
        assert_eq!(decide(&event, &preferences), Action::Pass);
    }
}
