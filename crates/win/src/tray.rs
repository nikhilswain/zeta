// SPDX-License-Identifier: GPL-3.0-or-later
//! Tray icon + menu, owned by one hidden window on the main thread.
//!
//! Scope notes (safety): the notification area is user-scope UI. Adding and
//! removing our own icon touches nothing else, needs no elevation and leaves no
//! state behind. The window is never shown; it exists only to receive the
//! shell's callback message.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{
    ERROR_CLASS_ALREADY_EXISTS, HWND, LPARAM, LRESULT, POINT, WPARAM,
};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIN_SELECT, NOTIFYICONDATAW,
    Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    DispatchMessageW, FindWindowW, GWLP_USERDATA, GetCursorPos, GetMessageW, GetWindowLongPtrW,
    IDI_APPLICATION, LoadIconW, MF_CHECKED, MF_SEPARATOR, MF_STRING, MF_UNCHECKED, MSG, PM_REMOVE,
    PeekMessageW, PostMessageW, PostQuitMessage, RegisterClassW, SendMessageW, SetForegroundWindow,
    SetWindowLongPtrW, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, TranslateMessage, WM_APP,
    WM_CONTEXTMENU, WM_COPYDATA, WM_DESTROY, WM_HOTKEY, WM_LBUTTONUP, WM_NULL, WM_QUIT,
    WM_RBUTTONUP, WM_TIMER, WNDCLASSW, WS_OVERLAPPED,
};
use windows::core::w;

use crate::{Error, Result};

const CALLBACK_MESSAGE: u32 = WM_APP + 1;

/// `WM_CLIPBOARDUPDATE`; not in this feature set on windows 0.58.
const WM_CLIPBOARDUPDATE: u32 = 0x031D;
pub(crate) const TRAY_UID: u32 = 1;

const MENU_TOGGLE: usize = 1;
const MENU_CLEAN: usize = 2;
const MENU_SHOW: usize = 3;
const MENU_PANEL: usize = 4;
const MENU_QUIT: usize = 5;

/// Something the user asked for from the tray menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrayEvent {
    /// The "Keep awake" item was chosen; the item's check state was flipped.
    ToggleKeepAwake,
    /// A registered global hotkey fired (`WM_HOTKEY`), carrying its id.
    Hotkey(u32),
    /// The panel timer fired; the app reloads settings.
    Tick,
    /// The clipboard changed (`WM_CLIPBOARDUPDATE`).
    Clipboard,
    /// "Clean clipboard" was chosen from the menu.
    CleanClipboard,
    /// "Show clipboard" was chosen from the menu.
    ShowClipboard,
    /// "Open panel" was chosen from the menu.
    OpenPanel,
    /// Left click on the icon (the flyout, later; the settings window for now).
    LeftClick,
    /// Right click; the menu is still shown by the tray itself.
    RightClick,
    /// Another `zeta --ui [page]` asked the running instance for its settings.
    ShowSettings(Option<String>),
    Quit,
}

#[derive(Default)]
struct TrayState {
    events: VecDeque<TrayEvent>,
    quit: bool,
    keep_awake: bool,
    keep_awake_installed: bool,
    clipboard_history_installed: bool,
    url_cleaner_installed: bool,
    waker: Option<Box<dyn Fn()>>,
}

impl TrayState {
    fn push(&mut self, event: TrayEvent) {
        self.events.push_back(event);
        if let Some(wake) = &self.waker {
            wake();
        }
    }
}

/// Owns the hidden window and the notification icon.
pub struct Tray {
    hwnd: HWND,
    nid: NOTIFYICONDATAW,
    state: Box<TrayState>,
    instance: windows::Win32::Foundation::HINSTANCE,
    listening_to_clipboard: bool,
}

impl Tray {
    pub fn new(tooltip: &str, keep_awake: bool) -> Result<Self> {
        Self::new_with_features(tooltip, keep_awake, true, true, true, true)
    }

    /// Create the shell with only the installed feature surfaces and services.
    pub fn new_with_features(
        tooltip: &str,
        keep_awake: bool,
        keep_awake_installed: bool,
        clipboard_history_installed: bool,
        url_cleaner_installed: bool,
        url_cleaner_listens: bool,
    ) -> Result<Self> {
        let mut tray = Self::create(
            keep_awake,
            keep_awake_installed,
            clipboard_history_installed,
            url_cleaner_installed,
        )?;
        tray.add_icon(tooltip)?;
        if clipboard_history_installed || url_cleaner_listens {
            tray.listening_to_clipboard = crate::clipboard::listen(tray.hwnd).is_ok();
        }
        Ok(tray)
    }

    /// The message window without a notification icon (tests, probes).
    pub fn window_only() -> Result<Self> {
        Self::create(false, false, false, false)
    }

    fn create(
        keep_awake: bool,
        keep_awake_installed: bool,
        clipboard_history_installed: bool,
        url_cleaner_installed: bool,
    ) -> Result<Self> {
        let instance = unsafe { GetModuleHandleW(None) }.map_err(Error::Win)?;
        let hinstance = windows::Win32::Foundation::HINSTANCE(instance.0);

        let class_name = w!("ZetaTrayWindow");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: hinstance,
            lpszClassName: class_name,
            ..Default::default()
        };

        // SAFETY: a well-formed WNDCLASSW that outlives the call.
        let atom = unsafe { RegisterClassW(&wc) };
        if atom == 0 {
            let err = windows::core::Error::from_win32();
            if err.code() != ERROR_CLASS_ALREADY_EXISTS.to_hresult() {
                return Err(Error::Win(err));
            }
        }

        let mut state = Box::new(TrayState {
            keep_awake,
            keep_awake_installed,
            clipboard_history_installed,
            url_cleaner_installed,
            ..TrayState::default()
        });
        let state_ptr = (&raw mut *state) as *const core::ffi::c_void;

        // SAFETY: the pointer handed over points at `state`, which lives in this
        // struct and is only dropped after the window is destroyed in `Drop`.
        let hwnd = unsafe {
            CreateWindowExW(
                Default::default(),
                class_name,
                w!("Zeta"),
                WS_OVERLAPPED,
                0,
                0,
                0,
                0,
                None,
                None,
                hinstance,
                Some(state_ptr),
            )
        }
        .map_err(Error::Win)?;

        // SAFETY: storing the state pointer in our own window's user data.
        unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, state_ptr as isize) };

        Ok(Self {
            hwnd,
            nid: NOTIFYICONDATAW::default(),
            state,
            instance: hinstance,
            listening_to_clipboard: false,
        })
    }

    fn add_icon(&mut self, tooltip: &str) -> Result<()> {
        // SAFETY: a standard system icon; LoadIconW only reads.
        let icon = unsafe { LoadIconW(None, IDI_APPLICATION) }.map_err(Error::Win)?;

        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: TRAY_UID,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: CALLBACK_MESSAGE,
            hIcon: icon,
            ..Default::default()
        };
        let wide: Vec<u16> = tooltip.encode_utf16().take(nid.szTip.len() - 1).collect();
        nid.szTip[..wide.len()].copy_from_slice(&wide);

        // SAFETY: `nid` is fully initialized and lives until NIM_DELETE.
        if !unsafe { Shell_NotifyIconW(NIM_ADD, &nid) }.as_bool() {
            return Err(Error::Unavailable("notification area"));
        }
        self.nid = nid;
        Ok(())
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    /// Called from the window proc whenever an event is queued, so a host
    /// event loop that does the pumping (Slint/winit) knows to drain.
    pub fn set_waker(&mut self, waker: Box<dyn Fn()>) {
        self.state.waker = Some(waker);
    }

    /// Post `WM_HOTKEY` to this window, exactly as a registered chord would.
    pub fn simulate_hotkey(&self, id: u32) {
        // SAFETY: posting to our own window.
        unsafe {
            let _ = PostMessageW(self.hwnd, WM_HOTKEY, WPARAM(id as usize), LPARAM(0));
        }
    }

    /// Queued events, without pumping messages.
    pub fn take_events(&mut self) -> Vec<TrayEvent> {
        self.state.events.drain(..).collect()
    }

    /// Reflect the app's real state in the next menu that opens.
    pub fn set_keep_awake(&mut self, on: bool) {
        self.state.keep_awake = on;
    }

    /// Apply an availability change without restarting the host. Clipboard
    /// notifications are registered only while one of their consumers exists.
    pub fn set_features(
        &mut self,
        keep_awake: bool,
        clipboard_history: bool,
        url_cleaner: bool,
        url_cleaner_listens: bool,
    ) {
        self.state.keep_awake_installed = keep_awake;
        self.state.clipboard_history_installed = clipboard_history;
        self.state.url_cleaner_installed = url_cleaner;

        let wants_clipboard = clipboard_history || url_cleaner_listens;
        match (wants_clipboard, self.listening_to_clipboard) {
            (true, false) => {
                self.listening_to_clipboard = crate::clipboard::listen(self.hwnd).is_ok();
            }
            (false, true) => {
                crate::clipboard::stop_listening(self.hwnd);
                self.listening_to_clipboard = false;
            }
            _ => {}
        }
    }

    /// Drain pending messages without blocking. Returns the events the user
    /// triggered since the last call.
    pub fn pump(&mut self) -> Vec<TrayEvent> {
        let mut msg = MSG::default();
        // SAFETY: `msg` is a live local; PeekMessage only fills it.
        unsafe {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_QUIT {
                    self.state.quit = true;
                    continue;
                }
                if let Some(event) = event_for(&msg) {
                    self.state.events.push_back(event);
                    continue;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        self.state.events.drain(..).collect()
    }

    /// Ask for a `Tick` event every `millis` milliseconds; used to pick up
    /// settings changes made in the panel.
    pub fn set_timer(&mut self, millis: u32) {
        // SAFETY: a timer on our own window; the id is fixed and passed back.
        unsafe {
            windows::Win32::UI::WindowsAndMessaging::SetTimer(self.hwnd, 1, millis, None);
        }
    }

    pub fn quit_requested(&self) -> bool {
        self.state.quit
    }

    /// Pump until the deadline (used by `--tray-smoke`).
    pub fn run_for(&mut self, duration: Duration) -> Vec<TrayEvent> {
        let deadline = Instant::now() + duration;
        let mut collected = Vec::new();
        while Instant::now() < deadline && !self.state.quit {
            collected.extend(self.pump());
            std::thread::sleep(Duration::from_millis(10));
        }
        collected
    }

    /// Blocking message loop. Events are delivered as they arrive, so a hotkey
    /// or a menu choice takes effect immediately; the loop ends on Quit.
    pub fn run_with(&mut self, mut on_event: impl FnMut(&mut Self, TrayEvent)) {
        let mut msg = MSG::default();
        loop {
            // SAFETY: standard GetMessage pump; `msg` is a live local.
            let ret = unsafe { GetMessageW(&mut msg, None, 0, 0) };
            if ret.0 == 0 || ret.0 == -1 {
                break;
            }
            if msg.message == WM_QUIT {
                break;
            }
            if let Some(event) = event_for(&msg) {
                // Thread-registered hotkeys have no window to dispatch to.
                self.state.events.push_back(event);
            } else {
                // SAFETY: as above.
                unsafe {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }

            let events: Vec<TrayEvent> = self.state.events.drain(..).collect();
            for event in events {
                on_event(self, event);
            }
            if self.state.quit {
                break;
            }
        }

        let events: Vec<TrayEvent> = self.state.events.drain(..).collect();
        for event in events {
            on_event(self, event);
        }
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        // SAFETY: removing our own icon, then our own window and class.
        unsafe {
            if self.nid.cbSize != 0 {
                let _ = Shell_NotifyIconW(NIM_DELETE, &self.nid);
            }
            if self.listening_to_clipboard {
                crate::clipboard::stop_listening(self.hwnd);
            }
            let _ = DestroyWindow(self.hwnd);
            let _ = windows::Win32::UI::WindowsAndMessaging::UnregisterClassW(
                w!("ZetaTrayWindow"),
                self.instance,
            );
        }
        // `state` is dropped normally afterwards; the window no longer exists.
        let _ = &self.state;
    }
}

fn state_of<'a>(hwnd: HWND) -> Option<&'a mut TrayState> {
    // SAFETY: the pointer was installed by `Tray::create` and stays valid for
    // the window's lifetime; messages arrive on the owning thread only.
    unsafe { (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut TrayState).as_mut() }
}

/// `dwData` tag on `WM_COPYDATA`, so foreign senders are ignored.
const COPYDATA_SHOW_SETTINGS: usize = 0x5A45_5441;

/// Ask the running instance to show its settings window, optionally on a page.
pub fn request_ui(page: Option<&str>) -> bool {
    // SAFETY: looking up a top-level window by our own class name.
    match unsafe { FindWindowW(w!("ZetaTrayWindow"), None) } {
        Ok(hwnd) if !hwnd.is_invalid() => request_ui_to(hwnd, page),
        _ => false,
    }
}

fn request_ui_to(hwnd: HWND, page: Option<&str>) -> bool {
    let wide: Vec<u16> = page.unwrap_or("").encode_utf16().collect();
    let data = COPYDATASTRUCT {
        dwData: COPYDATA_SHOW_SETTINGS,
        cbData: (wide.len() * 2) as u32,
        lpData: wide.as_ptr() as *mut _,
    };
    // SAFETY: `data` and `wide` outlive the synchronous SendMessage.
    let handled = unsafe {
        SendMessageW(
            hwnd,
            WM_COPYDATA,
            WPARAM(0),
            LPARAM(&data as *const _ as isize),
        )
    };
    handled.0 == 1
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_HOTKEY | WM_CLIPBOARDUPDATE | WM_TIMER => {
            let message = MSG {
                message: msg,
                wParam: wparam,
                ..Default::default()
            };
            if let (Some(state), Some(event)) = (state_of(hwnd), event_for(&message)) {
                state.push(event);
            }
            LRESULT(0)
        }
        WM_COPYDATA => {
            // SAFETY: WM_COPYDATA guarantees lparam points at a COPYDATASTRUCT
            // that is valid for the duration of this call.
            let data = unsafe { &*(lparam.0 as *const COPYDATASTRUCT) };
            if data.dwData != COPYDATA_SHOW_SETTINGS {
                return LRESULT(0);
            }
            let units = data.cbData as usize / 2;
            let page = if units == 0 || data.lpData.is_null() {
                None
            } else {
                // SAFETY: cbData bytes at lpData, as sent by `request_ui_to`.
                let wide = unsafe { std::slice::from_raw_parts(data.lpData as *const u16, units) };
                Some(String::from_utf16_lossy(wide))
            };
            if let Some(state) = state_of(hwnd) {
                state.push(TrayEvent::ShowSettings(page));
            }
            LRESULT(1)
        }
        WM_DESTROY => {
            // SAFETY: posting the quit message is always valid.
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        _ if msg == CALLBACK_MESSAGE => {
            let Some(state) = state_of(hwnd) else {
                return LRESULT(0);
            };
            let event = (lparam.0 as u32) & 0xFFFF;
            if event == WM_CONTEXTMENU || event == WM_RBUTTONUP {
                state.push(TrayEvent::RightClick);
                show_menu(hwnd, state);
            } else if event == WM_LBUTTONUP || event == NIN_SELECT {
                state.push(TrayEvent::LeftClick);
            }
            LRESULT(0)
        }
        _ => {
            // SAFETY: default handling for everything we do not own.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
    }
}

/// Thread-registered hotkeys arrive in this queue, not at a window.
fn event_for(msg: &MSG) -> Option<TrayEvent> {
    match msg.message {
        WM_HOTKEY => Some(TrayEvent::Hotkey(msg.wParam.0 as u32)),
        WM_CLIPBOARDUPDATE => Some(TrayEvent::Clipboard),
        WM_TIMER => Some(TrayEvent::Tick),
        _ => None,
    }
}

fn show_menu(hwnd: HWND, state: &mut TrayState) {
    let mut point = POINT::default();
    // SAFETY: `point` is a live local.
    if unsafe { GetCursorPos(&mut point) }.is_err() {
        return;
    }

    // SAFETY: menu handles are owned here and destroyed below.
    unsafe {
        let Ok(menu) = CreatePopupMenu() else {
            return;
        };
        let check = if state.keep_awake {
            MF_CHECKED
        } else {
            MF_UNCHECKED
        };
        let mut built = true;
        if state.keep_awake_installed {
            built &= AppendMenuW(menu, MF_STRING | check, MENU_TOGGLE, w!("Keep awake")).is_ok();
        }
        if state.clipboard_history_installed {
            built &= AppendMenuW(menu, MF_STRING, MENU_SHOW, w!("Show clipboard history")).is_ok();
        }
        if state.url_cleaner_installed {
            built &= AppendMenuW(menu, MF_STRING, MENU_CLEAN, w!("Clean clipboard link")).is_ok();
        }
        built &= AppendMenuW(menu, MF_STRING, MENU_PANEL, w!("Open panel")).is_ok();
        built &= AppendMenuW(menu, MF_SEPARATOR, 0, w!("")).is_ok();
        built &= AppendMenuW(menu, MF_STRING, MENU_QUIT, w!("Quit")).is_ok();
        if built {
            // Required so the menu closes when the user clicks elsewhere.
            let _ = SetForegroundWindow(hwnd);
            let command = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_RIGHTBUTTON,
                point.x,
                point.y,
                0,
                hwnd,
                None,
            );
            let _ = PostMessageW(hwnd, WM_NULL, WPARAM(0), LPARAM(0));
            match command.0 as usize {
                MENU_TOGGLE => {
                    state.keep_awake = !state.keep_awake;
                    state.push(TrayEvent::ToggleKeepAwake);
                }
                MENU_SHOW => state.push(TrayEvent::ShowClipboard),
                MENU_PANEL => state.push(TrayEvent::OpenPanel),
                MENU_CLEAN => state.push(TrayEvent::CleanClipboard),
                MENU_QUIT => {
                    state.quit = true;
                    state.push(TrayEvent::Quit);
                }
                _ => {}
            }
        }
        let _ = DestroyMenu(menu);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hotkey_messages_map_to_their_id() {
        let message = MSG {
            message: WM_HOTKEY,
            wParam: WPARAM(7),
            ..Default::default()
        };
        assert_eq!(event_for(&message), Some(TrayEvent::Hotkey(7)));
    }

    #[test]
    fn clipboard_updates_map_to_one_event() {
        let message = MSG {
            message: WM_CLIPBOARDUPDATE,
            ..Default::default()
        };
        assert_eq!(event_for(&message), Some(TrayEvent::Clipboard));
    }

    #[test]
    fn other_messages_are_left_to_the_window_proc() {
        let message = MSG {
            message: 0x0111, // WM_COMMAND, handled by the window proc
            ..Default::default()
        };
        assert_eq!(event_for(&message), None);
    }

    #[test]
    fn hotkey_event_from_window_proc() {
        let mut tray = Tray::window_only().expect("message window");
        // SAFETY: posting to our own window.
        unsafe { PostMessageW(tray.hwnd(), WM_HOTKEY, WPARAM(7), LPARAM(0)) }.unwrap();
        crate::pump_once();
        assert_eq!(tray.take_events(), vec![TrayEvent::Hotkey(7)]);
    }

    #[test]
    fn waker_runs_when_an_event_is_queued() {
        let mut tray = Tray::window_only().expect("message window");
        let woken = std::rc::Rc::new(std::cell::Cell::new(0));
        let seen = woken.clone();
        tray.set_waker(Box::new(move || seen.set(seen.get() + 1)));
        // SAFETY: posting to our own window.
        unsafe { PostMessageW(tray.hwnd(), WM_HOTKEY, WPARAM(3), LPARAM(0)) }.unwrap();
        crate::pump_once();
        assert_eq!(woken.get(), 1);
    }

    #[test]
    fn ui_request_reaches_running_instance() {
        let mut tray = Tray::window_only().expect("message window");
        assert!(request_ui_to(tray.hwnd(), Some("home")));
        assert!(request_ui_to(tray.hwnd(), None));
        assert_eq!(
            tray.take_events(),
            vec![
                TrayEvent::ShowSettings(Some("home".into())),
                TrayEvent::ShowSettings(None)
            ]
        );
    }
}
