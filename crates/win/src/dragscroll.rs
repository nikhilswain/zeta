// SPDX-License-Identifier: GPL-3.0-or-later
//! Scrolling without a wheel: while a trigger is held, moving the mouse
//! scrolls instead of moving the pointer. Swipe drags the page like a
//! touchscreen; Circle scrolls down while the mouse turns clockwise and up
//! while it turns the other way. A trigger button pressed and released
//! without moving is passed on as the ordinary click it was, and with Shift
//! held the button is left to the app altogether.

use std::sync::Mutex;
use std::sync::mpsc;
use std::thread::JoinHandle;

use windows::Win32::Foundation::{LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, INPUT, INPUT_0, INPUT_MOUSE, MOUSE_EVENT_FLAGS, MOUSEEVENTF_HWHEEL,
    MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP,
    MOUSEEVENTF_WHEEL, MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, MOUSEINPUT, SendInput, VK_CONTROL,
    VK_MENU, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetCursorPos, GetMessageW, LLMHF_INJECTED, MSG,
    MSLLHOOKSTRUCT, PostThreadMessageW, SetWindowsHookExW, TranslateMessage, UnhookWindowsHookEx,
    WH_MOUSE_LL, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEMOVE, WM_QUIT, WM_RBUTTONDOWN, WM_RBUTTONUP,
    WM_XBUTTONDOWN, WM_XBUTTONUP,
};

use crate::{Error, Result};

/// What is held to scroll.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trigger {
    Right,
    Middle,
    /// The first side button.
    Back,
    /// Ctrl and Alt together; no button.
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

enum Out {
    Wheel(i32, i32),
    /// The trigger button was only clicked: press and release it for real.
    Click(Trigger),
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
    worker: None,
});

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
        let (ready, started) = mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("zeta-dragscroll".into())
            .spawn(move || run_hook(ready))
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
            shared.config = Some(config);
            shared.phase = Phase::Idle;
            shared.tracker.reset();
        }
    }
}

impl Drop for DragScroll {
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
        shared.config = None;
        shared.phase = Phase::Idle;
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

fn keys_held() -> bool {
    // SAFETY: pure key state queries.
    unsafe {
        (GetAsyncKeyState(i32::from(VK_CONTROL.0)) as u16 & 0x8000) != 0
            && (GetAsyncKeyState(i32::from(VK_MENU.0)) as u16 & 0x8000) != 0
    }
}

fn shift_held() -> bool {
    // SAFETY: a pure key state query.
    unsafe { (GetAsyncKeyState(i32::from(VK_SHIFT.0)) as u16 & 0x8000) != 0 }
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
    if message == WM_MOUSEMOVE {
        return match shared.phase {
            Phase::Idle if config.trigger == Trigger::Keys && keys_held() => {
                shared.phase = Phase::Scrolling;
                shared.tracker.reset();
                scroll(shared);
                true
            }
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
            Phase::Scrolling if config.trigger == Trigger::Keys && !keys_held() => {
                shared.phase = Phase::Idle;
                false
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
