// SPDX-License-Identifier: GPL-3.0-or-later
//! Scrolling without a wheel: while a trigger is held, moving the mouse
//! scrolls instead of moving the pointer. Swipe drags the page like a
//! touchscreen; Circle scrolls down while the mouse turns clockwise and up
//! while it turns the other way. A trigger button pressed and released
//! without moving is passed on as the ordinary click it was, and with Shift
//! held the button is left to the app altogether.
//!
//! The Ctrl+Alt trigger lifts those keys for the rest of the system while it
//! scrolls, or the wheel would arrive as Ctrl+Alt+wheel (Magnifier, zoom). A
//! keyboard hook, there only while that trigger is chosen, watches Ctrl and
//! Alt so the keys go back down for a shortcut and the scroll ends when one
//! is let go.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBD_EVENT_FLAGS, KEYBDINPUT,
    KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, MAPVK_VK_TO_VSC, MOUSE_EVENT_FLAGS, MOUSEEVENTF_HWHEEL,
    MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP,
    MOUSEEVENTF_WHEEL, MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, MOUSEINPUT, MapVirtualKeyW, SendInput,
    VIRTUAL_KEY, VK_CONTROL, VK_LCONTROL, VK_LMENU, VK_RCONTROL, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetCursorPos, GetMessageW, HHOOK, KBDLLHOOKSTRUCT,
    LLKHF_EXTENDED, LLMHF_INJECTED, MSG, MSLLHOOKSTRUCT, PostThreadMessageW, SetWindowsHookExW,
    TranslateMessage, UnhookWindowsHookEx, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_APP, WM_KEYDOWN,
    WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEMOVE, WM_QUIT, WM_RBUTTONDOWN, WM_RBUTTONUP,
    WM_SYSKEYDOWN, WM_XBUTTONDOWN, WM_XBUTTONUP,
};

use crate::{Error, Result};

/// What is held to scroll.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trigger {
    Right,
    Middle,
    /// The first side button.
    Back,
    /// Ctrl and the left Alt together; no button.
    Keys,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gesture {
    Swipe,
    Circle,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Config {
    pub trigger: Trigger,
    pub gesture: Gesture,
    /// 1.0 is normal.
    pub speed: f32,
    pub reverse: bool,
}

/// Pointer travel before a held button counts as a scroll, not a click.
const SLOP: i32 = 10;
/// A hold that scrolled nothing is still a click if the hand stayed this near.
const CLICK_REACH: f32 = 24.0;
/// Wheel units per pixel swiped at normal speed (a notch is 120).
const PER_PIXEL: f32 = 3.0;
/// Degrees turned per notch at normal speed.
const DEGREES_PER_NOTCH: f32 = 30.0;
/// A direction is read once the mouse has moved this far, to steady it.
const STROKE: f32 = 5.0;
/// Wheel amounts are sent in steps of this, for smooth small scrolls.
const STEP: f32 = 24.0;
/// The keys the Ctrl+Alt trigger answers to and lifts. The right Alt is left
/// out: AltGr reports as Ctrl with the right Alt.
const LIFT_KEYS: [VIRTUAL_KEY; 3] = [VK_LCONTROL, VK_RCONTROL, VK_LMENU];
const LEFT_ALT: usize = 2;
/// A held key repeats. With no repeat for this long, a lifted key is taken
/// as let go where the hook could not see it (the lock screen, a UAC prompt),
/// and is never pressed again on the person's behalf.
const STALE: Duration = Duration::from_millis(1500);
/// A key code that means nothing, pressed so a lone Alt opens no menu.
const MASK_KEY: VIRTUAL_KEY = VIRTUAL_KEY(0xE8);
/// Thread message: put the keyboard hook in (1) or take it out (0).
const SET_KEYS: u32 = WM_APP + 1;

/// Turns mouse movement into wheel amounts.
#[derive(Debug, Default)]
pub struct Tracker {
    vertical: f32,
    horizontal: f32,
    stroke: (f32, f32),
    heading: Option<(f32, f32)>,
}

impl Tracker {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// The mouse moved by (`dx`, `dy`) pixels: the (vertical, horizontal)
    /// wheel amounts to send now. Positive vertical scrolls up, positive
    /// horizontal scrolls right, as Windows counts them.
    pub fn feed(&mut self, dx: f32, dy: f32, config: &Config) -> (i32, i32) {
        let sign = if config.reverse { -1.0 } else { 1.0 };
        match config.gesture {
            // Like a finger on a touchscreen: the page follows the hand.
            Gesture::Swipe => {
                let k = PER_PIXEL * config.speed * sign;
                if dy.abs() >= dx.abs() {
                    self.vertical += dy * k;
                } else {
                    self.horizontal -= dx * k;
                }
            }
            Gesture::Circle => {
                self.stroke = (self.stroke.0 + dx, self.stroke.1 + dy);
                let (x, y) = self.stroke;
                if (x * x + y * y).sqrt() >= STROKE {
                    if let Some((px, py)) = self.heading {
                        // Positive: turning clockwise on screen.
                        let turn = (px * y - py * x).atan2(px * x + py * y).to_degrees();
                        // A near reversal is a shaky hand, not a turn.
                        if turn.abs() < 150.0 {
                            self.vertical -= turn / DEGREES_PER_NOTCH * 120.0 * config.speed * sign;
                        }
                    }
                    self.heading = Some((x, y));
                    self.stroke = (0.0, 0.0);
                }
            }
        }
        let take = |amount: &mut f32| {
            let whole = (*amount / STEP).trunc() * STEP;
            *amount -= whole;
            whole as i32
        };
        (take(&mut self.vertical), take(&mut self.horizontal))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Idle,
    /// The trigger button is down and has not moved far yet.
    Pending(i32, i32),
    Scrolling,
}

/// A key to press again after it was held back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Key {
    vk: u16,
    scan: u16,
    extended: bool,
}

enum Out {
    Wheel(i32, i32),
    /// The trigger button was only clicked: press and release it for real.
    Click(Trigger),
    /// Let these of `LIFT_KEYS` go, for everyone but the person holding them.
    Lift([bool; 3]),
    /// Press these of `LIFT_KEYS` again, then the key that was held back.
    Restore([bool; 3], Option<Key>),
}

/// What a key event means to the Ctrl+Alt trigger.
#[derive(Debug, PartialEq, Eq)]
enum KeyStep {
    Pass,
    /// A lifted key repeating: the system must not see it go down again.
    Swallow,
    /// A trigger key was let go: the scroll is over.
    End,
    /// Another key while the keys are lifted: a shortcut, so they go back first.
    GiveBack,
}

fn key_step(lifted: &mut [bool; 3], slot: Option<usize>, down: bool) -> KeyStep {
    match (slot, down) {
        (Some(i), true) if lifted[i] => KeyStep::Swallow,
        (Some(i), false) => {
            lifted[i] = false;
            KeyStep::End
        }
        (None, true) if lifted.contains(&true) => KeyStep::GiveBack,
        _ => KeyStep::Pass,
    }
}

struct Shared {
    config: Option<Config>,
    phase: Phase,
    tracker: Tracker,
    /// Whether this hold has scrolled anything yet.
    sent: bool,
    /// Where the hand is from where it pressed, and the farthest it got.
    offset: (f32, f32),
    reach: f32,
    /// Which of `LIFT_KEYS` are held by the person but lifted for the system.
    lifted: [bool; 3],
    /// When a lifted key was last seen held.
    beat: Option<Instant>,
    /// A shortcut was pressed mid-scroll: no scrolling until a key is let go.
    blocked: bool,
    /// The keyboard hook is in; without it nothing is lifted.
    hooked: bool,
    worker: Option<mpsc::Sender<Out>>,
}

static SHARED: Mutex<Shared> = Mutex::new(Shared {
    config: None,
    phase: Phase::Idle,
    tracker: Tracker {
        vertical: 0.0,
        horizontal: 0.0,
        stroke: (0.0, 0.0),
        heading: None,
    },
    sent: false,
    offset: (0.0, 0.0),
    reach: 0.0,
    lifted: [false; 3],
    beat: None,
    blocked: false,
    hooked: false,
    worker: None,
});

/// The Back side button is the trigger right now.
static BACK: AtomicBool = AtomicBool::new(false);

/// Whether Scroll without a wheel is holding the Back side button for
/// itself. Side buttons then leaves real presses of it alone and acts on the
/// click this module sends once it knows the press was not a scroll.
pub fn takes_back() -> bool {
    BACK.load(Ordering::Relaxed)
}

pub struct DragScroll {
    thread_id: u32,
    thread: Option<JoinHandle<()>>,
}

impl DragScroll {
    pub fn start(config: Config) -> Result<Self> {
        let (send, receive) = mpsc::channel::<Out>();
        std::thread::Builder::new()
            .name("zeta-dragscroll-out".into())
            .spawn(move || {
                while let Ok(out) = receive.recv() {
                    emit(out);
                }
            })
            .map_err(|_| Error::Unavailable("drag scroll worker"))?;
        {
            let mut shared = SHARED.lock().unwrap_or_else(|e| e.into_inner());
            shared.worker = Some(send);
            shared.config = Some(config);
            shared.phase = Phase::Idle;
        }
        BACK.store(config.trigger == Trigger::Back, Ordering::Relaxed);
        let (ready, started) = mpsc::channel();
        let keys = config.trigger == Trigger::Keys;
        let thread = std::thread::Builder::new()
            .name("zeta-dragscroll".into())
            .spawn(move || run_hook(ready, keys))
            .map_err(|_| Error::Unavailable("drag scroll hook thread"))?;
        match started.recv() {
            Ok(Ok(thread_id)) => Ok(Self {
                thread_id,
                thread: Some(thread),
            }),
            Ok(Err(err)) => {
                let _ = thread.join();
                Err(err)
            }
            Err(_) => Err(Error::Unavailable("drag scroll hook")),
        }
    }

    pub fn update(&self, config: Config) {
        let mut shared = SHARED.lock().unwrap_or_else(|e| e.into_inner());
        if shared.config != Some(config) {
            end_keys(&mut shared, None);
            shared.config = Some(config);
            shared.tracker.reset();
            drop(shared);
            BACK.store(config.trigger == Trigger::Back, Ordering::Relaxed);
            let keys = usize::from(config.trigger == Trigger::Keys);
            // SAFETY: posting to the hook thread's queue.
            unsafe {
                let _ = PostThreadMessageW(self.thread_id, SET_KEYS, WPARAM(keys), LPARAM(0));
            }
        }
    }
}

impl Drop for DragScroll {
    fn drop(&mut self) {
        BACK.store(false, Ordering::Relaxed);
        end_keys(&mut SHARED.lock().unwrap_or_else(|e| e.into_inner()), None);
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
        shared.config = None;
        shared.phase = Phase::Idle;
    }
}

fn set_key_hook(hook: &mut Option<HHOOK>, want: bool) {
    if want && hook.is_none() {
        // SAFETY: a low-level hook owned by this thread, removed before it ends.
        *hook = unsafe {
            GetModuleHandleW(None).and_then(|module| {
                SetWindowsHookExW(
                    WH_KEYBOARD_LL,
                    Some(key_proc),
                    windows::Win32::Foundation::HINSTANCE(module.0),
                    0,
                )
            })
        }
        .ok();
    } else if !want && let Some(old) = hook.take() {
        // SAFETY: removing the hook this thread installed.
        unsafe {
            let _ = UnhookWindowsHookEx(old);
        }
    }
    SHARED.lock().unwrap_or_else(|e| e.into_inner()).hooked = hook.is_some();
}

fn run_hook(ready: mpsc::Sender<Result<u32>>, keys: bool) {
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
    let mut key_hook = None;
    set_key_hook(&mut key_hook, keys);
    // SAFETY: pure query.
    let _ = ready.send(Ok(unsafe { GetCurrentThreadId() }));
    let mut message = MSG::default();
    loop {
        // SAFETY: the pump the hook needs on this thread.
        let ret = unsafe { GetMessageW(&mut message, None, 0, 0) };
        if ret.0 == 0 || ret.0 == -1 {
            break;
        }
        if message.message == SET_KEYS {
            set_key_hook(&mut key_hook, message.wParam.0 != 0);
            continue;
        }
        // SAFETY: as above.
        unsafe {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    set_key_hook(&mut key_hook, false);
    // SAFETY: removing the hook this thread installed.
    unsafe {
        let _ = UnhookWindowsHookEx(hook);
    }
}

/// Is this message the trigger button going down (`Some(true)`) or up?
fn button_edge(trigger: Trigger, message: u32, data: u32) -> Option<bool> {
    let side = (data >> 16) as u16 == 1;
    match (trigger, message) {
        (Trigger::Right, WM_RBUTTONDOWN) | (Trigger::Middle, WM_MBUTTONDOWN) => Some(true),
        (Trigger::Right, WM_RBUTTONUP) | (Trigger::Middle, WM_MBUTTONUP) => Some(false),
        (Trigger::Back, WM_XBUTTONDOWN) if side => Some(true),
        (Trigger::Back, WM_XBUTTONUP) if side => Some(false),
        _ => None,
    }
}

fn key_down(vk: VIRTUAL_KEY) -> bool {
    // SAFETY: a pure key state query.
    unsafe { (GetAsyncKeyState(i32::from(vk.0)) as u16 & 0x8000) != 0 }
}

/// A lifted key reads as up, so it counts as held until its release is seen.
fn keys_held(lifted: &[bool; 3]) -> bool {
    (lifted[0] || lifted[1] || key_down(VK_CONTROL)) && (lifted[LEFT_ALT] || key_down(VK_LMENU))
}

fn shift_held() -> bool {
    key_down(VK_SHIFT)
}

fn lift(shared: &mut Shared) {
    let mut keys = [false; 3];
    for (slot, vk) in LIFT_KEYS.iter().enumerate() {
        keys[slot] = key_down(*vk);
    }
    shared.lifted = keys;
    shared.beat = Some(Instant::now());
    if let Some(worker) = &shared.worker {
        let _ = worker.send(Out::Lift(keys));
    }
}

/// Ends a Ctrl+Alt scroll: the keys still lifted go down again, then `then`.
fn end_keys(shared: &mut Shared, then: Option<Key>) {
    let back = std::mem::take(&mut shared.lifted);
    if (back.contains(&true) || then.is_some())
        && let Some(worker) = &shared.worker
    {
        let _ = worker.send(Out::Restore(back, then));
    }
    shared.phase = Phase::Idle;
    shared.blocked = false;
}

fn forget_stale(shared: &mut Shared) {
    if shared.lifted.contains(&true) && shared.beat.is_none_or(|at| at.elapsed() > STALE) {
        shared.lifted = [false; 3];
        shared.phase = Phase::Idle;
    }
}

unsafe extern "system" fn key_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        // SAFETY: for WH_KEYBOARD_LL, lparam points at a KBDLLHOOKSTRUCT.
        let info = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        let message = wparam.0 as u32;
        let down = message == WM_KEYDOWN || message == WM_SYSKEYDOWN;
        if info.dwExtraInfo != crate::scroll::ZETA_TAG && key(down, info) {
            return LRESULT(1);
        }
    }
    // SAFETY: passing the event on unchanged.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

/// True when the key was held back.
fn key(down: bool, info: &KBDLLHOOKSTRUCT) -> bool {
    let mut guard = SHARED.lock().unwrap_or_else(|e| e.into_inner());
    let shared = &mut *guard;
    if shared.config.map(|c| c.trigger) != Some(Trigger::Keys) || shared.worker.is_none() {
        return false;
    }
    forget_stale(shared);
    let slot = LIFT_KEYS
        .iter()
        .position(|vk| u32::from(vk.0) == info.vkCode);
    match key_step(&mut shared.lifted, slot, down) {
        KeyStep::Pass => false,
        KeyStep::Swallow => {
            shared.beat = Some(Instant::now());
            true
        }
        KeyStep::End => {
            end_keys(shared, None);
            false
        }
        KeyStep::GiveBack => {
            let pressed = Key {
                vk: info.vkCode as u16,
                scan: info.scanCode as u16,
                extended: info.flags.0 & LLKHF_EXTENDED.0 != 0,
            };
            end_keys(shared, Some(pressed));
            shared.blocked = true;
            true
        }
    }
}

/// Whether letting go of the trigger button should press it for real.
fn is_click(sent: bool, reach: f32) -> bool {
    !sent && reach <= CLICK_REACH
}

/// How far this move would take the pointer from where it is now.
fn travel(to: POINT) -> (f32, f32) {
    let mut at = POINT::default();
    // SAFETY: pure query into a local.
    if unsafe { GetCursorPos(&mut at) }.is_err() {
        return (0.0, 0.0);
    }
    ((to.x - at.x) as f32, (to.y - at.y) as f32)
}

unsafe extern "system" fn hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        // SAFETY: for WH_MOUSE_LL, lparam points at an MSLLHOOKSTRUCT.
        let info = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
        if info.flags & LLMHF_INJECTED == 0 && handle(wparam.0 as u32, info) {
            // Swallowed: the pointer stays put and no app sees the event.
            return LRESULT(1);
        }
    }
    // SAFETY: passing the event on unchanged.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

/// True when the event was used up.
fn handle(message: u32, info: &MSLLHOOKSTRUCT) -> bool {
    let mut guard = SHARED.lock().unwrap_or_else(|e| e.into_inner());
    let shared = &mut *guard;
    let Some(config) = shared.config else {
        return false;
    };
    let scroll = |shared: &mut Shared| {
        let (dx, dy) = travel(info.pt);
        shared.offset = (shared.offset.0 + dx, shared.offset.1 + dy);
        shared.reach = shared
            .reach
            .max(shared.offset.0.abs().max(shared.offset.1.abs()));
        let (v, h) = shared.tracker.feed(dx, dy, &config);
        if (v, h) != (0, 0)
            && let Some(worker) = &shared.worker
        {
            let _ = worker.send(Out::Wheel(v, h));
            shared.sent = true;
        }
    };
    if config.trigger == Trigger::Keys {
        if message != WM_MOUSEMOVE || !shared.hooked {
            return false;
        }
        forget_stale(shared);
        if !keys_held(&shared.lifted) {
            end_keys(shared, None);
            return false;
        }
        if shared.blocked {
            return false;
        }
        return match shared.phase {
            Phase::Idle => {
                shared.phase = Phase::Pending(info.pt.x, info.pt.y);
                false
            }
            Phase::Pending(x, y) => {
                let far = (info.pt.x - x).abs().max((info.pt.y - y).abs()) > SLOP;
                if far {
                    shared.phase = Phase::Scrolling;
                    shared.tracker.reset();
                    lift(shared);
                }
                far
            }
            Phase::Scrolling => {
                scroll(shared);
                true
            }
        };
    }
    if message == WM_MOUSEMOVE {
        return match shared.phase {
            Phase::Idle => false,
            Phase::Pending(x, y) => {
                shared.offset = ((info.pt.x - x) as f32, (info.pt.y - y) as f32);
                shared.reach = shared.offset.0.abs().max(shared.offset.1.abs());
                let far = shared.reach > SLOP as f32;
                if far {
                    shared.phase = Phase::Scrolling;
                    shared.tracker.reset();
                }
                far
            }
            Phase::Scrolling => {
                scroll(shared);
                true
            }
        };
    }
    match (
        button_edge(config.trigger, message, info.mouseData),
        shared.phase,
    ) {
        // Shift held: the button is the app's, drag and all.
        (Some(true), _) if shift_held() => {
            shared.phase = Phase::Idle;
            false
        }
        (Some(true), _) => {
            shared.phase = Phase::Pending(info.pt.x, info.pt.y);
            shared.sent = false;
            shared.offset = (0.0, 0.0);
            shared.reach = 0.0;
            true
        }
        // A click with an unsteady hand is still a click; a drag that
        // scrolled nothing (a straight line in Circle) is not.
        (Some(false), Phase::Pending(..) | Phase::Scrolling) => {
            shared.phase = Phase::Idle;
            if is_click(shared.sent, shared.reach)
                && let Some(worker) = &shared.worker
            {
                let _ = worker.send(Out::Click(config.trigger));
            }
            true
        }
        _ => false,
    }
}

fn mouse(flags: MOUSE_EVENT_FLAGS, data: i32) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx: 0,
                dy: 0,
                mouseData: data as u32,
                dwFlags: flags,
                time: 0,
                // Zeta's wheel hook leaves its own events alone.
                dwExtraInfo: crate::scroll::ZETA_TAG,
            },
        },
    }
}

fn key_input(vk: VIRTUAL_KEY, up: bool, scan: u16, extended: bool) -> INPUT {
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
                wScan: scan,
                dwFlags: flags,
                time: 0,
                // The keyboard hook leaves its own events alone.
                dwExtraInfo: crate::scroll::ZETA_TAG,
            },
        },
    }
}

fn lift_key(slot: usize, up: bool) -> INPUT {
    let vk = LIFT_KEYS[slot];
    // SAFETY: a pure lookup.
    let scan = unsafe { MapVirtualKeyW(u32::from(vk.0), MAPVK_VK_TO_VSC) } as u16;
    key_input(vk, up, scan, vk == VK_RCONTROL)
}

fn mask() -> [INPUT; 2] {
    [
        key_input(MASK_KEY, false, 0, false),
        key_input(MASK_KEY, true, 0, false),
    ]
}

fn emit(out: Out) {
    let inputs: Vec<INPUT> = match out {
        Out::Wheel(v, h) => [(MOUSEEVENTF_WHEEL, v), (MOUSEEVENTF_HWHEEL, h)]
            .into_iter()
            .filter(|(_, amount)| *amount != 0)
            .map(|(flags, amount)| mouse(flags, amount))
            .collect(),
        Out::Click(Trigger::Right) => {
            vec![
                mouse(MOUSEEVENTF_RIGHTDOWN, 0),
                mouse(MOUSEEVENTF_RIGHTUP, 0),
            ]
        }
        Out::Click(Trigger::Middle) => {
            vec![
                mouse(MOUSEEVENTF_MIDDLEDOWN, 0),
                mouse(MOUSEEVENTF_MIDDLEUP, 0),
            ]
        }
        Out::Click(Trigger::Back) => vec![mouse(MOUSEEVENTF_XDOWN, 1), mouse(MOUSEEVENTF_XUP, 1)],
        Out::Click(Trigger::Keys) => Vec::new(),
        Out::Lift(keys) => {
            let mut inputs = mask().to_vec();
            // Alt first, while Ctrl is still down.
            for slot in [LEFT_ALT, 1, 0] {
                if keys[slot] {
                    inputs.push(lift_key(slot, true));
                }
            }
            inputs
        }
        Out::Restore(keys, then) => {
            let mut inputs: Vec<INPUT> = (0..3)
                .filter(|slot| keys[*slot])
                .map(|slot| lift_key(slot, false))
                .collect();
            match then {
                Some(key) => inputs.push(key_input(
                    VIRTUAL_KEY(key.vk),
                    false,
                    key.scan,
                    key.extended,
                )),
                None if keys[LEFT_ALT] => inputs.extend(mask()),
                None => {}
            }
            inputs
        }
    };
    if !inputs.is_empty() {
        // SAFETY: well-formed mouse inputs.
        unsafe {
            SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(gesture: Gesture) -> Config {
        Config {
            trigger: Trigger::Right,
            gesture,
            speed: 1.0,
            reverse: false,
        }
    }

    fn total(t: &mut Tracker, moves: &[(f32, f32)], c: &Config) -> (i32, i32) {
        moves.iter().fold((0, 0), |sum, &(dx, dy)| {
            let (v, h) = t.feed(dx, dy, c);
            (sum.0 + v, sum.1 + h)
        })
    }

    #[test]
    fn a_swipe_moves_the_page_with_the_hand() {
        let c = config(Gesture::Swipe);
        let mut t = Tracker::default();
        // Hand up: the page goes up, which is scrolling down (negative).
        assert_eq!(total(&mut t, &[(0.0, -10.0); 4], &c), (-120, 0));
        // Hand left: the page goes left, which is scrolling right.
        t.reset();
        assert_eq!(total(&mut t, &[(-10.0, 1.0); 4], &c), (0, 120));
        // Small moves add up instead of being lost.
        t.reset();
        assert_eq!(t.feed(0.0, 3.0, &c), (0, 0));
        assert_eq!(total(&mut t, &[(0.0, 3.0); 7], &c), (72, 0));
        let fast = Config {
            speed: 2.0,
            reverse: true,
            ..c
        };
        t.reset();
        assert_eq!(total(&mut t, &[(0.0, -10.0); 4], &fast), (240, 0));
    }

    #[test]
    fn turning_clockwise_scrolls_down_and_back_scrolls_up() {
        let c = config(Gesture::Circle);
        let ring = |clockwise: bool| -> Vec<(f32, f32)> {
            (0..36)
                .map(|i| {
                    let a = (i as f32 * 10.0).to_radians() * if clockwise { 1.0 } else { -1.0 };
                    // On screen y grows downward, so this turns clockwise.
                    (-a.sin() * 8.0, a.cos() * 8.0)
                })
                .collect()
        };
        let mut t = Tracker::default();
        let (down, sideways) = total(&mut t, &ring(true), &c);
        // A full turn, less the first stroke: about 350 degrees at 30 a notch.
        assert!((-1420..=-1380).contains(&down), "{down}");
        assert_eq!(sideways, 0);
        t.reset();
        let (up, _) = total(&mut t, &ring(false), &c);
        assert!((1380..=1420).contains(&up), "{up}");
        // A straight line does not scroll, and a jerk back is ignored.
        t.reset();
        assert_eq!(total(&mut t, &[(6.0, 0.0); 10], &c), (0, 0));
        assert_eq!(t.feed(-12.0, 0.5, &c), (0, 0));
    }

    #[test]
    fn only_a_hold_that_stayed_put_is_a_click() {
        assert!(is_click(false, 0.0));
        assert!(is_click(false, 14.0));
        // A long drag that scrolled nothing, like a straight line in Circle.
        assert!(!is_click(false, 80.0));
        assert!(!is_click(true, 3.0));
    }

    #[test]
    fn lifted_keys_stay_up_until_let_go_or_a_shortcut() {
        let mut lifted = [true, false, true];
        // Held keys repeat; the system must not see them go down again.
        assert_eq!(key_step(&mut lifted, Some(2), true), KeyStep::Swallow);
        assert_eq!(key_step(&mut lifted, Some(0), true), KeyStep::Swallow);
        // A Ctrl that was never lifted is nobody's business.
        assert_eq!(key_step(&mut lifted, Some(1), true), KeyStep::Pass);
        // Another key is a shortcut: the keys go back first.
        assert_eq!(key_step(&mut lifted, None, true), KeyStep::GiveBack);
        assert_eq!(key_step(&mut lifted, None, false), KeyStep::Pass);
        // Letting Alt go ends the scroll and its release passes.
        assert_eq!(key_step(&mut lifted, Some(2), false), KeyStep::End);
        assert_eq!(lifted, [true, false, false]);
        // With nothing lifted every key passes.
        let mut none = [false; 3];
        assert_eq!(key_step(&mut none, Some(0), true), KeyStep::Pass);
        assert_eq!(key_step(&mut none, None, true), KeyStep::Pass);
        assert_eq!(key_step(&mut none, Some(0), false), KeyStep::End);
    }

    #[test]
    fn only_the_chosen_button_triggers() {
        assert_eq!(button_edge(Trigger::Right, WM_RBUTTONDOWN, 0), Some(true));
        assert_eq!(button_edge(Trigger::Right, WM_RBUTTONUP, 0), Some(false));
        assert_eq!(button_edge(Trigger::Right, WM_MBUTTONDOWN, 0), None);
        assert_eq!(
            button_edge(Trigger::Back, WM_XBUTTONDOWN, 1 << 16),
            Some(true)
        );
        assert_eq!(button_edge(Trigger::Back, WM_XBUTTONDOWN, 2 << 16), None);
        assert_eq!(button_edge(Trigger::Keys, WM_RBUTTONDOWN, 0), None);
    }
}
