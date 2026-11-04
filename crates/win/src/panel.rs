// SPDX-License-Identifier: GPL-3.0-or-later
//! A small native panel: one window, N sections, a list, an optional text field
//! and up to four buttons.
//!
//! Deliberately not a UI framework. The app owns the data and the meaning; this
//! owns only Win32 control plumbing, so the panel costs no dependency and stays
//! in the same message loop as the tray.

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{DEFAULT_GUI_FONT, GetStockObject};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    BS_PUSHBUTTON, CreateWindowExW, DefWindowProcW, DispatchMessageW, ES_AUTOHSCROLL,
    GetClientRect, GetMessageW, GetWindowTextW, HMENU, LB_ADDSTRING, LB_GETCURSEL, LB_RESETCONTENT,
    LBS_NOINTEGRALHEIGHT, LBS_NOTIFY, MSG, MoveWindow, PostQuitMessage, RegisterClassW, SW_HIDE,
    SW_SHOW, SendMessageW, SetWindowTextW, ShowWindow, TranslateMessage, WM_SETFONT, WNDCLASSW,
    WS_CHILD, WS_OVERLAPPEDWINDOW, WS_TABSTOP, WS_VISIBLE, WS_VSCROLL,
};
use windows::core::{PCWSTR, w};

use crate::{Error, Result};

/// What the panel shows and what its buttons mean. The app implements this.
pub trait PanelModel {
    fn title(&self) -> String;
    fn sections(&self) -> Vec<&'static str>;
    /// Which section the panel opens on.
    fn initial_section(&self) -> usize {
        0
    }
    fn rows(&self, section: usize) -> Vec<String>;
    /// Button labels for the current section; at most [`MAX_BUTTONS`].
    fn buttons(&self, section: usize) -> Vec<&'static str>;
    /// Whether the text field is shown for this section.
    fn needs_text(&self, section: usize) -> bool;
    /// Placeholder for the text field.
    fn text_hint(&self, section: usize) -> &'static str {
        let _ = section;
        ""
    }
    /// A button was pressed. Returns the new status line.
    fn activate(
        &mut self,
        section: usize,
        button: usize,
        selected: Option<usize>,
        text: &str,
    ) -> String;
    /// A row was selected (double click means "press the first button").
    fn selected(&mut self, section: usize, index: Option<usize>) {
        let _ = (section, index);
    }
    /// The text field changed without a button press.
    fn text_changed(&mut self, section: usize, text: &str) {
        let _ = (section, text);
    }
    /// A different section became active; reload anything that section shows.
    fn section_changed(&mut self, section: usize) {
        let _ = section;
    }
}

pub const MAX_BUTTONS: usize = 4;

const ID_SECTION: i32 = 100;
const ID_LIST: i32 = 200;
const ID_TEXT: i32 = 201;
const ID_BUTTON: i32 = 300;
const ID_STATUS: i32 = 400;

const SECTION_HEIGHT: i32 = 28;
const STATUS_HEIGHT: i32 = 20;
const ROW_HEIGHT: i32 = 30;
const BUTTON_WIDTH: i32 = 96;

// A control sends WM_COMMAND synchronously, so it arrives inside
// DispatchMessage rather than through GetMessage. The window proc queues it and
// the loop drains the queue between messages; the panel state stays owned by
// `run`, and the proc stays stateless.
thread_local! {
    static COMMANDS: std::cell::RefCell<Vec<(i32, u32)>> = const { std::cell::RefCell::new(Vec::new()) };
    static RESIZE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Posted right after a command is queued: a sent message is handled inside
/// `GetMessage`, so the loop needs one queued message to return and drain.
const WAKE: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 1;

const BN_CLICKED: u32 = 0;
const EN_CHANGE: u32 = 0x0300;
const LBN_SELCHANGE: u32 = 1;
const LBN_DBLCLK: u32 = 2;

struct Panel {
    hwnd: HWND,
    sections: Vec<(&'static str, HWND)>,
    list: HWND,
    text: HWND,
    buttons: Vec<HWND>,
    status: HWND,
    section: usize,
}

/// Run the panel on this thread until the window closes.
pub fn run(model: &mut impl PanelModel) -> Result<()> {
    let mut panel = Panel::create(model)?;
    // The opening section gets the same reload hook a switch would get.
    model.section_changed(panel.section);
    panel.layout();
    panel.refresh(model, true);
    // SAFETY: showing our own window.
    unsafe {
        let _ = ShowWindow(panel.hwnd, SW_SHOW);
    }
    panel.message_loop(model);
    Ok(())
}

/// Bring an already-open panel forward instead of stacking a second one.
pub fn focus_existing() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, SetForegroundWindow};

    // SAFETY: pure lookup by our own class name.
    let Ok(hwnd) = (unsafe { FindWindowW(w!("ZedPanelWindow"), PCWSTR::null()) }) else {
        return false;
    };
    // SAFETY: activating our own window.
    unsafe { SetForegroundWindow(hwnd).as_bool() }
}

impl Panel {
    fn create(model: &mut impl PanelModel) -> Result<Self> {
        // SAFETY: returns this process's module handle.
        let instance = unsafe { GetModuleHandleW(None) }.map_err(Error::Win)?;
        let instance = windows::Win32::Foundation::HINSTANCE(instance.0);

        let class = w!("ZedPanelWindow");
        let window_class = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: instance,
            lpszClassName: class,
            ..Default::default()
        };
        // SAFETY: a well-formed class; re-registration is harmless.
        unsafe { RegisterClassW(&window_class) };

        let title = wide(&model.title());

        // SAFETY: pointers valid for the call; no parent, no menu.
        let hwnd = unsafe {
            CreateWindowExW(
                Default::default(),
                class,
                PCWSTR(title.as_ptr()),
                WS_OVERLAPPEDWINDOW,
                120,
                90,
                720,
                560,
                None,
                None,
                instance,
                None,
            )
        }
        .map_err(Error::Win)?;

        let font = unsafe { GetStockObject(DEFAULT_GUI_FONT) };
        let create = |class: PCWSTR, text: &str, style: u32, id: i32| -> Result<HWND> {
            let text = wide(text);
            // SAFETY: standard controls parented to our window.
            let control = unsafe {
                CreateWindowExW(
                    Default::default(),
                    class,
                    PCWSTR(text.as_ptr()),
                    windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(style),
                    0,
                    0,
                    100,
                    24,
                    hwnd,
                    HMENU(id as isize as *mut std::ffi::c_void),
                    instance,
                    None,
                )
            }
            .map_err(Error::Win)?;
            // SAFETY: sending a font to a control we created.
            unsafe {
                SendMessageW(control, WM_SETFONT, WPARAM(font.0 as usize), LPARAM(1));
            }
            Ok(control)
        };

        let sections_len = model.sections().len().max(1);
        let sections = model
            .sections()
            .iter()
            .enumerate()
            .map(|(index, label)| {
                create(
                    w!("BUTTON"),
                    label,
                    WS_CHILD.0 | WS_VISIBLE.0 | WS_TABSTOP.0 | BS_PUSHBUTTON as u32,
                    ID_SECTION + index as i32,
                )
                .map(|control| (*label, control))
            })
            .collect::<Result<Vec<_>>>()?;

        let list = create(
            w!("LISTBOX"),
            "",
            WS_CHILD.0
                | WS_VISIBLE.0
                | WS_VSCROLL.0
                | LBS_NOTIFY as u32
                | LBS_NOINTEGRALHEIGHT as u32,
            ID_LIST,
        )?;
        let text = create(
            w!("EDIT"),
            "",
            WS_CHILD.0 | ES_AUTOHSCROLL as u32 | WS_TABSTOP.0,
            ID_TEXT,
        )?;
        let buttons = (0..MAX_BUTTONS)
            .map(|index| {
                create(
                    w!("BUTTON"),
                    "",
                    WS_CHILD.0 | WS_VISIBLE.0 | WS_TABSTOP.0 | BS_PUSHBUTTON as u32,
                    ID_BUTTON + index as i32,
                )
            })
            .collect::<Result<Vec<_>>>()?;
        let status = create(w!("STATIC"), "ready", WS_CHILD.0 | WS_VISIBLE.0, ID_STATUS)?;

        Ok(Self {
            hwnd,
            sections,
            list,
            text,
            buttons,
            status,
            section: model.initial_section().min(sections_len - 1),
        })
    }

    /// Place every control for the current window size.
    fn layout(&self) {
        let mut client = windows::Win32::Foundation::RECT::default();
        // SAFETY: `client` is a live local.
        unsafe {
            let _ = GetClientRect(self.hwnd, &raw mut client);
        }
        let width = client.right - client.left;
        let height = client.bottom - client.top;

        let section_width = width / self.sections.len().max(1) as i32;
        // SAFETY: moving our own child controls.
        unsafe {
            for (index, (_, control)) in self.sections.iter().enumerate() {
                let _ = MoveWindow(
                    *control,
                    index as i32 * section_width,
                    0,
                    section_width,
                    SECTION_HEIGHT,
                    true,
                );
            }

            let footer = STATUS_HEIGHT + ROW_HEIGHT + 6;
            let _ = MoveWindow(
                self.list,
                0,
                SECTION_HEIGHT,
                width,
                height - SECTION_HEIGHT - footer,
                true,
            );

            let row = height - footer + 2;
            let mut x = 8;
            for button in &self.buttons {
                if !is_visible(*button) {
                    continue;
                }
                let _ = MoveWindow(*button, x, row, BUTTON_WIDTH, ROW_HEIGHT - 8, true);
                x += BUTTON_WIDTH + 8;
            }
            if is_visible(self.text) {
                let _ = MoveWindow(
                    self.text,
                    x,
                    row,
                    (width - x - 8).max(80),
                    ROW_HEIGHT - 8,
                    true,
                );
            }
            let _ = MoveWindow(
                self.status,
                8,
                height - STATUS_HEIGHT,
                width - 16,
                STATUS_HEIGHT,
                true,
            );
        }
    }

    /// Rebuild the list, buttons and (optionally) the text field.
    fn refresh(&mut self, model: &mut impl PanelModel, reset_text: bool) {
        self.refresh_rows(model);

        let labels = model.buttons(self.section);
        for (index, button) in self.buttons.iter().enumerate() {
            match labels.get(index) {
                Some(label) => {
                    set_text(*button, label);
                    show(*button, true);
                }
                None => show(*button, false),
            }
        }

        let wants_text = model.needs_text(self.section);
        show(self.text, wants_text);
        if wants_text {
            if reset_text {
                set_text(self.text, "");
            }
            let hint = wide(model.text_hint(self.section));
            // SAFETY: EM_SETCUEBANNER on our own edit control.
            unsafe {
                SendMessageW(self.text, 0x1501, WPARAM(1), LPARAM(hint.as_ptr() as isize));
            }
        }
        self.layout();
    }

    fn refresh_rows(&mut self, model: &mut impl PanelModel) {
        // SAFETY: standard control messages on controls we own.
        unsafe {
            SendMessageW(self.list, LB_RESETCONTENT, WPARAM(0), LPARAM(0));
            for row in model.rows(self.section) {
                let row = wide(&row);
                SendMessageW(
                    self.list,
                    LB_ADDSTRING,
                    WPARAM(0),
                    LPARAM(row.as_ptr() as isize),
                );
            }
        }
    }

    fn message_loop(&mut self, model: &mut impl PanelModel) {
        let mut message = MSG::default();
        loop {
            // SAFETY: standard pump for our own thread.
            let ret = unsafe { GetMessageW(&mut message, None, 0, 0) };
            if ret.0 == 0 || ret.0 == -1 {
                break;
            }
            if message.message == windows::Win32::UI::WindowsAndMessaging::WM_QUIT {
                break;
            }
            // SAFETY: as above.
            unsafe {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }

            if RESIZE.replace(false) {
                self.layout();
            }
            let commands: Vec<(i32, u32)> =
                COMMANDS.with(|queue| queue.borrow_mut().drain(..).collect());
            for (id, event) in commands {
                self.handle_command(model, id, event);
            }
        }
    }

    fn handle_command(&mut self, model: &mut impl PanelModel, id: i32, event: u32) {
        if std::env::var_os("ZED_PANEL_DEBUG").is_some() {
            eprintln!(
                "panel: command id={id} event=0x{event:04x} section={}",
                self.section
            );
        }
        if let Some(index) = id
            .checked_sub(ID_SECTION)
            .filter(|index| (*index as usize) < self.sections.len())
        {
            self.section = index as usize;
            model.selected(self.section, None);
            model.section_changed(self.section);
            self.refresh(model, true);
        } else if let Some(button) = id
            .checked_sub(ID_BUTTON)
            .filter(|index| event == BN_CLICKED && (*index as usize) < MAX_BUTTONS)
        {
            let selected = self.selected_index();
            let text = get_text(self.text);
            let status = model.activate(self.section, button as usize, selected, &text);
            set_text(self.status, &status);
            self.refresh(model, false);
        } else if id == ID_TEXT && event == EN_CHANGE {
            let text = get_text(self.text);
            if std::env::var_os("ZED_PANEL_DEBUG").is_some() {
                eprintln!("panel: text changed to {text:?}");
            }
            model.text_changed(self.section, &text);
            self.refresh_rows(model);
        } else if id == ID_LIST && event == LBN_DBLCLK {
            let selected = self.selected_index();
            let status = model.activate(self.section, 0, selected, "");
            set_text(self.status, &status);
            self.refresh(model, false);
        } else if id == ID_LIST && event == LBN_SELCHANGE {
            model.selected(self.section, self.selected_index());
        }
    }

    fn selected_index(&self) -> Option<usize> {
        // SAFETY: querying our own list box.
        let index = unsafe { SendMessageW(self.list, LB_GETCURSEL, WPARAM(0), LPARAM(0)) }.0;
        (index >= 0).then_some(index as usize)
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    use windows::Win32::UI::WindowsAndMessaging::{WM_COMMAND, WM_DESTROY, WM_SIZE};

    match msg {
        WM_COMMAND => {
            let id = (wparam.0 & 0xFFFF) as i32;
            let event = ((wparam.0 >> 16) & 0xFFFF) as u32;
            COMMANDS.with(|queue| queue.borrow_mut().push((id, event)));
            // SAFETY: a wake-up for our own loop; ignoring the result is fine.
            unsafe {
                let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                    hwnd,
                    WAKE,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
            return LRESULT(0);
        }
        WM_SIZE => {
            RESIZE.set(true);
            // SAFETY: as above; the loop lays out when it wakes.
            unsafe {
                let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                    hwnd,
                    WAKE,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
            return LRESULT(0);
        }
        WM_DESTROY => {
            // SAFETY: ends the panel's message loop.
            unsafe { PostQuitMessage(0) };
            return LRESULT(0);
        }
        _ => {}
    }

    // SAFETY: default handling for everything we do not own. The panel keeps no
    // state in the window, so this proc stays stateless.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn is_visible(control: HWND) -> bool {
    // SAFETY: pure query on our own control.
    unsafe { windows::Win32::UI::WindowsAndMessaging::IsWindowVisible(control).as_bool() }
}

fn show(control: HWND, visible: bool) {
    // SAFETY: showing/hiding our own control.
    unsafe {
        let _ = ShowWindow(control, if visible { SW_SHOW } else { SW_HIDE });
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn set_text(control: HWND, text: &str) {
    let text = wide(text);
    // SAFETY: our own control, null-terminated string.
    unsafe {
        let _ = SetWindowTextW(control, PCWSTR(text.as_ptr()));
    }
}

fn get_text(control: HWND) -> String {
    let mut buffer = [0u16; 512];
    // SAFETY: our own control and a buffer we own.
    let length = unsafe { GetWindowTextW(control, &mut buffer) };
    String::from_utf16_lossy(&buffer[..length.max(0) as usize])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wide_strings_are_null_terminated() {
        let text = wide("abd");
        assert_eq!(text, [97, 98, 100, 0]);
    }
}
