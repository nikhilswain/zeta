// SPDX-License-Identifier: GPL-3.0-or-later
//! THESIS: a compact, movable desktop utility panel that refuses the website or
//! dashboard shell. OWN-WORLD: graphite surfaces, a blue active state, dense
//! two-line cards, and a restrained tool strip. STORY: choose a utility, inspect
//! its state, act, then get out of the way. FIRST VIEWPORT: one 500 × 720 panel
//! with identity, navigation, useful content, and actions visible without a
//! second window. FORM: original-inspired Windows utility popover; the user's
//! direction overrides generated concept seed 80b293c3. FINISH: keyboard focus,
//! native text rendering, honest status, and documented design decisions are
//! part of done.
//!
//! Deliberately not a UI framework. The app owns the data and meaning; this
//! module owns the Win32 surface and custom drawing.

use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::{
    CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CreateFontW, CreatePen, CreateSolidBrush,
    DEFAULT_CHARSET, DEFAULT_PITCH, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT, DT_SINGLELINE, DT_VCENTER,
    DeleteObject, DrawTextW, FF_DONTCARE, FW_NORMAL, FW_SEMIBOLD, FillRect, FrameRect,
    GetDeviceCaps, HDC, HFONT, InvalidateRect, LOGPIXELSY, MONITOR_DEFAULTTONULL, MonitorFromPoint,
    OUT_DEFAULT_PRECIS, PS_SOLID, RoundRect, SelectObject, SetBkColor, SetBkMode, SetTextColor,
    TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{
    DRAWITEMSTRUCT, ODS_DISABLED, ODS_FOCUS, ODS_SELECTED, SetWindowTheme,
};
use windows::Win32::UI::HiDpi::{GetDpiForSystem, GetDpiForWindow};
use windows::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, VK_RETURN};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    BS_OWNERDRAW, CreateWindowExW, DefWindowProcW, DispatchMessageW, ES_AUTOHSCROLL, GetClientRect,
    GetDlgItem, GetMessageW, GetParent, GetWindowRect, GetWindowTextW, HMENU, IsDialogMessageW,
    LB_ADDSTRING, LB_GETCURSEL, LB_GETTEXT, LB_GETTEXTLEN, LB_ITEMFROMPOINT, LB_RESETCONTENT,
    LB_SETCURSEL, LB_SETITEMHEIGHT, LBS_HASSTRINGS, LBS_NOINTEGRALHEIGHT, LBS_NOTIFY,
    LBS_OWNERDRAWFIXED, MSG, MoveWindow, PostQuitMessage, RegisterClassW, SW_HIDE, SW_SHOW,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOZORDER, SendMessageW, SetWindowPos, SetWindowTextW,
    ShowWindow, TranslateMessage, WM_SETFONT, WNDCLASSW, WS_BORDER, WS_CHILD, WS_OVERLAPPEDWINDOW,
    WS_TABSTOP, WS_VISIBLE, WS_VSCROLL,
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
    /// Last position of the movable panel, when one has been saved.
    fn initial_position(&self) -> Option<(i32, i32)> {
        None
    }
    /// Called once when the panel closes so the app can persist placement.
    fn window_moved(&mut self, x: i32, y: i32) {
        let _ = (x, y);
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
    /// Visible label above the optional text field.
    fn text_label(&self, section: usize) -> &'static str {
        let _ = section;
        "INPUT"
    }
    /// Whether an action is currently available.
    fn button_enabled(&self, section: usize, button: usize, selected: Option<usize>) -> bool {
        let _ = (section, button, selected);
        true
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
    /// A row was activated in place (Enter or double click).
    fn row_activated(&mut self, section: usize, index: usize, text: &str) -> String {
        self.activate(section, 0, Some(index), text)
    }
    /// Whether a mouse click should activate this row immediately.
    fn direct_activate(&self, section: usize, index: usize) -> bool {
        let _ = (section, index);
        false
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
const ID_HEADING: i32 = 150;
const ID_LIST: i32 = 200;
const ID_TEXT: i32 = 201;
const ID_TEXT_LABEL: i32 = 202;
const ID_BUTTON: i32 = 300;
const ID_STATUS: i32 = 400;

const PANEL_WIDTH: i32 = 500;
const PANEL_HEIGHT: i32 = 720;
const PAD: i32 = 16;
const HEADER_HEIGHT: i32 = 42;
const SECTION_HEIGHT: i32 = 48;
const STATUS_HEIGHT: i32 = 24;
const ROW_HEIGHT: i32 = 64;
const ACTION_HEIGHT: i32 = 34;

const SURFACE: COLORREF = COLORREF(0x001A_1817);
const PANEL: COLORREF = COLORREF(0x0023_211F);
const CARD: COLORREF = COLORREF(0x002E_2B29);
const CARD_ACTIVE: COLORREF = COLORREF(0x0042_342B);
const BLUE: COLORREF = COLORREF(0x00FF_8A3D);
const TEXT: COLORREF = COLORREF(0x00F2_EDEC);
const MUTED: COLORREF = COLORREF(0x00B5_AEAA);

// A control sends WM_COMMAND synchronously, so it arrives inside
// DispatchMessage rather than through GetMessage. The window proc queues it and
// the loop drains the queue between messages; the panel state stays owned by
// `run`, and the proc stays stateless.
thread_local! {
    static COMMANDS: std::cell::RefCell<Vec<(i32, u32)>> = const { std::cell::RefCell::new(Vec::new()) };
    static RESIZE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static ACTIVE_SECTION: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static BACKGROUND_BRUSH: std::cell::Cell<isize> = const { std::cell::Cell::new(0) };
    static PANEL_BRUSH: std::cell::Cell<isize> = const { std::cell::Cell::new(0) };
    static LAST_ORIGIN: std::cell::Cell<Option<(i32, i32)>> = const { std::cell::Cell::new(None) };
    static DIRECT_ROW: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
    static CONTROL_FONT: std::cell::Cell<isize> = const { std::cell::Cell::new(0) };
}

/// Posted right after a command is queued: a sent message is handled inside
/// `GetMessage`, so the loop needs one queued message to return and drain.
const WAKE: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 1;

const BN_CLICKED: u32 = 0;
const EN_CHANGE: u32 = 0x0300;
const LBN_SELCHANGE: u32 = 1;
const LBN_DBLCLK: u32 = 2;
const ROW_ACTIVATE: u32 = 0xFFFF;

struct Panel {
    hwnd: HWND,
    heading: HWND,
    sections: Vec<(&'static str, HWND)>,
    list: HWND,
    text: HWND,
    text_label: HWND,
    buttons: Vec<HWND>,
    status: HWND,
    section: usize,
    row_count: usize,
}

/// Run the panel on this thread until the window closes.
pub fn run(model: &mut impl PanelModel) -> Result<()> {
    LAST_ORIGIN.set(None);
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
    if let Some((x, y)) = LAST_ORIGIN.get() {
        model.window_moved(x, y);
    }
    Ok(())
}

/// Bring an already-open panel forward instead of stacking a second one.
pub fn focus_existing() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, SetForegroundWindow};

    // SAFETY: pure lookup by our own class name.
    let Ok(hwnd) = (unsafe { FindWindowW(w!("ZetaPanelWindow"), PCWSTR::null()) }) else {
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

        let class = w!("ZetaPanelWindow");
        let background = unsafe { windows::Win32::Graphics::Gdi::CreateSolidBrush(SURFACE) };
        BACKGROUND_BRUSH.set(background.0 as isize);
        let panel_brush = unsafe { CreateSolidBrush(PANEL) };
        PANEL_BRUSH.set(panel_brush.0 as isize);
        let window_class = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: instance,
            lpszClassName: class,
            hbrBackground: background,
            ..Default::default()
        };
        // SAFETY: a well-formed class; re-registration is harmless.
        unsafe { RegisterClassW(&window_class) };

        let title = wide(&model.title());
        let dpi = unsafe { GetDpiForSystem() }.max(96) as i32;
        let scale = |value: i32| value * dpi / 96;
        let saved_position = model.initial_position().filter(|(x, y)| {
            let point = POINT {
                x: *x + scale(PANEL_WIDTH) / 2,
                y: *y + scale(PANEL_HEIGHT) / 2,
            };
            !unsafe { MonitorFromPoint(point, MONITOR_DEFAULTTONULL) }
                .0
                .is_null()
        });
        let (x, y) = saved_position.unwrap_or((120, 90));

        // SAFETY: pointers valid for the call; no parent, no menu.
        let hwnd = unsafe {
            CreateWindowExW(
                Default::default(),
                class,
                PCWSTR(title.as_ptr()),
                WS_OVERLAPPEDWINDOW,
                x,
                y,
                scale(PANEL_WIDTH),
                scale(PANEL_HEIGHT),
                None,
                None,
                instance,
                None,
            )
        }
        .map_err(Error::Win)?;

        // Keep the familiar Windows frame and movement behavior, but match the
        // client surface with a dark title bar on supported Windows versions.
        let dark: i32 = 1;
        unsafe {
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                (&raw const dark).cast(),
                std::mem::size_of_val(&dark) as u32,
            );
        }

        let font = unsafe { create_segoe_font(dpi, 9, false) };
        CONTROL_FONT.set(font.0 as isize);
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
                    WS_CHILD.0 | WS_VISIBLE.0 | WS_TABSTOP.0 | BS_OWNERDRAW as u32,
                    ID_SECTION + index as i32,
                )
                .map(|control| (*label, control))
            })
            .collect::<Result<Vec<_>>>()?;

        let heading = create(
            w!("STATIC"),
            "ZETA  /  UTILITIES",
            WS_CHILD.0 | WS_VISIBLE.0,
            ID_HEADING,
        )?;

        let list = create(
            w!("LISTBOX"),
            "",
            WS_CHILD.0
                | WS_VISIBLE.0
                | WS_VSCROLL.0
                | LBS_NOTIFY as u32
                | LBS_NOINTEGRALHEIGHT as u32
                | LBS_OWNERDRAWFIXED as u32
                | LBS_HASSTRINGS as u32
                | WS_TABSTOP.0,
            ID_LIST,
        )?;
        unsafe {
            let _ = SetWindowTheme(list, w!("DarkMode_Explorer"), PCWSTR::null());
            let _ = SetWindowSubclass(list, Some(list_subclass), 1, 0);
            SendMessageW(
                list,
                LB_SETITEMHEIGHT,
                WPARAM(0),
                LPARAM(scale(ROW_HEIGHT) as isize),
            );
        }
        let text = create(
            w!("EDIT"),
            "",
            WS_CHILD.0 | WS_BORDER.0 | ES_AUTOHSCROLL as u32 | WS_TABSTOP.0,
            ID_TEXT,
        )?;
        unsafe {
            let _ = SetWindowTheme(text, w!("DarkMode_Explorer"), PCWSTR::null());
        }
        let text_label = create(w!("STATIC"), "INPUT", WS_CHILD.0, ID_TEXT_LABEL)?;
        let buttons = (0..MAX_BUTTONS)
            .map(|index| {
                create(
                    w!("BUTTON"),
                    "",
                    WS_CHILD.0 | WS_VISIBLE.0 | WS_TABSTOP.0 | BS_OWNERDRAW as u32,
                    ID_BUTTON + index as i32,
                )
            })
            .collect::<Result<Vec<_>>>()?;
        let status = create(w!("STATIC"), "ready", WS_CHILD.0 | WS_VISIBLE.0, ID_STATUS)?;

        Ok(Self {
            hwnd,
            heading,
            sections,
            list,
            text,
            text_label,
            buttons,
            status,
            section: model.initial_section().min(sections_len - 1),
            row_count: 0,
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
        let dpi = unsafe { GetDpiForWindow(self.hwnd) }.max(96) as i32;
        let scale = |value: i32| value * dpi / 96;
        let pad = scale(PAD);
        let header_height = scale(HEADER_HEIGHT);
        let section_height = scale(SECTION_HEIGHT);
        let status_height = scale(STATUS_HEIGHT);
        let action_height = scale(ACTION_HEIGHT);
        let row_height = scale(ROW_HEIGHT);

        let content_width = (width - pad * 2).max(scale(240));
        let section_width = content_width / self.sections.len().max(1) as i32;
        // SAFETY: moving our own child controls.
        unsafe {
            let _ = MoveWindow(
                self.heading,
                pad,
                scale(10),
                content_width,
                header_height - scale(10),
                true,
            );
            for (index, (_, control)) in self.sections.iter().enumerate() {
                let _ = MoveWindow(
                    *control,
                    pad + index as i32 * section_width,
                    header_height,
                    section_width,
                    section_height,
                    true,
                );
            }

            let text_height = if is_visible(self.text) {
                action_height + scale(28)
            } else {
                0
            };
            let footer = status_height + action_height + text_height + pad + scale(8);
            let _ = MoveWindow(
                self.list,
                pad,
                header_height + section_height + scale(10),
                content_width,
                (height - header_height - section_height - footer - scale(10)).max(row_height),
                true,
            );

            let visible_buttons: Vec<_> = self
                .buttons
                .iter()
                .copied()
                .filter(|button| is_visible(*button))
                .collect();
            let button_gap = scale(8);
            let button_width = if visible_buttons.is_empty() {
                content_width
            } else {
                (content_width - button_gap * (visible_buttons.len() as i32 - 1))
                    / visible_buttons.len() as i32
            };
            let action_y = height - status_height - action_height - pad;
            for (index, button) in visible_buttons.iter().enumerate() {
                let _ = MoveWindow(
                    *button,
                    pad + index as i32 * (button_width + button_gap),
                    action_y,
                    button_width,
                    action_height,
                    true,
                );
            }
            if is_visible(self.text) {
                let label_y = action_y - action_height - scale(26);
                let _ = MoveWindow(
                    self.text_label,
                    pad,
                    label_y,
                    content_width,
                    scale(18),
                    true,
                );
                let _ = MoveWindow(
                    self.text,
                    pad,
                    action_y - action_height - scale(8),
                    content_width,
                    action_height,
                    true,
                );
            }
            let _ = MoveWindow(
                self.status,
                pad,
                height - status_height,
                content_width,
                status_height,
                true,
            );
        }
    }

    /// Rebuild the list, buttons and (optionally) the text field.
    fn refresh(&mut self, model: &mut impl PanelModel, reset_text: bool) {
        ACTIVE_SECTION.set(self.section);
        let heading = format!(
            "ZETA  /  {}",
            self.sections[self.section].0.to_ascii_uppercase()
        );
        set_text(self.heading, &heading);
        unsafe {
            for (_, section) in &self.sections {
                let _ = InvalidateRect(*section, None, true);
            }
        }
        self.refresh_rows(model);

        let labels = model.buttons(self.section);
        let selected = self.selected_index();
        for (index, button) in self.buttons.iter().enumerate() {
            match labels.get(index) {
                Some(label) => {
                    set_text(*button, label);
                    show(*button, true);
                    unsafe {
                        let _ = EnableWindow(
                            *button,
                            model.button_enabled(self.section, index, selected),
                        );
                    }
                }
                None => show(*button, false),
            }
        }

        let wants_text = model.needs_text(self.section);
        show(self.text, wants_text);
        show(self.text_label, wants_text);
        if wants_text {
            set_text(self.text_label, model.text_label(self.section));
            if reset_text {
                set_text(self.text, "");
            }
            let hint = wide(model.text_hint(self.section));
            // SAFETY: EM_SETCUEBANNER on our own edit control.
            unsafe {
                SendMessageW(self.text, 0x1501, WPARAM(1), LPARAM(hint.as_ptr() as isize));
            }
        }
        self.fit_height();
        self.layout();
    }

    /// Fit short utilities instead of turning them into fixed dashboard canvases.
    /// Long utilities cap at seven visible cards and use the native scrollbar.
    fn fit_height(&self) {
        let dpi = unsafe { GetDpiForWindow(self.hwnd) }.max(96) as i32;
        let scale = |value: i32| value * dpi / 96;
        let minimum_rows = if self.row_count <= 1 { 2 } else { 4 };
        let visible_rows = self.row_count.clamp(minimum_rows, 7) as i32;
        let text_height = if is_visible(self.text) { scale(62) } else { 0 };
        let desired_client = scale(HEADER_HEIGHT + SECTION_HEIGHT + 10)
            + visible_rows * scale(ROW_HEIGHT)
            + scale(STATUS_HEIGHT + ACTION_HEIGHT + PAD + 8)
            + text_height;
        let mut frame = RECT::default();
        let mut client = RECT::default();
        unsafe {
            if GetWindowRect(self.hwnd, &raw mut frame).is_err() {
                return;
            }
            let _ = GetClientRect(self.hwnd, &raw mut client);
            let frame_height = frame.bottom - frame.top;
            let client_height = client.bottom - client.top;
            let desired_frame = desired_client + (frame_height - client_height);
            let _ = SetWindowPos(
                self.hwnd,
                None,
                0,
                0,
                frame.right - frame.left,
                desired_frame,
                SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }

    fn refresh_rows(&mut self, model: &mut impl PanelModel) {
        let selected = self.selected_index();
        let rows = model.rows(self.section);
        self.row_count = rows.len();
        // SAFETY: standard control messages on controls we own.
        unsafe {
            SendMessageW(self.list, LB_RESETCONTENT, WPARAM(0), LPARAM(0));
            for row in &rows {
                let row = wide(row);
                SendMessageW(
                    self.list,
                    LB_ADDSTRING,
                    WPARAM(0),
                    LPARAM(row.as_ptr() as isize),
                );
            }
            if let Some(index) = selected.filter(|index| *index < rows.len()) {
                SendMessageW(self.list, LB_SETCURSEL, WPARAM(index), LPARAM(0));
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
                if !IsDialogMessageW(self.hwnd, &message).as_bool() {
                    let _ = TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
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
        if std::env::var_os("ZETA_PANEL_DEBUG").is_some() {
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
            unsafe {
                SendMessageW(self.list, LB_SETCURSEL, WPARAM(usize::MAX), LPARAM(0));
            }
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
            if std::env::var_os("ZETA_PANEL_DEBUG").is_some() {
                eprintln!("panel: text changed to {text:?}");
            }
            model.text_changed(self.section, &text);
            self.refresh(model, false);
        } else if id == ID_LIST && event == ROW_ACTIVATE {
            if let Some(index) = self.selected_index() {
                let text = get_text(self.text);
                let status = model.row_activated(self.section, index, &text);
                set_text(self.status, &status);
                self.refresh(model, false);
            }
        } else if id == ID_LIST && event == LBN_DBLCLK {
            let selected = self.selected_index();
            if let Some(index) = selected
                && !model.direct_activate(self.section, index)
            {
                let text = get_text(self.text);
                let status = model.row_activated(self.section, index, &text);
                set_text(self.status, &status);
                self.refresh(model, false);
            }
        } else if id == ID_LIST && event == LBN_SELCHANGE {
            let selected = self.selected_index();
            model.selected(self.section, selected);
            if let Some(index) = selected
                && DIRECT_ROW.take() == Some(index)
                && model.direct_activate(self.section, index)
            {
                let text = get_text(self.text);
                let status = model.row_activated(self.section, index, &text);
                set_text(self.status, &status);
            }
            self.refresh(model, false);
        }
    }

    fn selected_index(&self) -> Option<usize> {
        // SAFETY: querying our own list box.
        let index = unsafe { SendMessageW(self.list, LB_GETCURSEL, WPARAM(0), LPARAM(0)) }.0;
        (index >= 0).then_some(index as usize)
    }
}

unsafe extern "system" fn list_subclass(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _subclass_id: usize,
    _reference: usize,
) -> LRESULT {
    use windows::Win32::UI::WindowsAndMessaging::{WM_KEYDOWN, WM_LBUTTONDOWN};

    let mut repeated = false;
    if msg == WM_LBUTTONDOWN {
        let hit = unsafe { SendMessageW(hwnd, LB_ITEMFROMPOINT, WPARAM(0), lparam) }.0 as usize;
        let outside = (hit >> 16) & 0xFFFF != 0;
        let row = (!outside).then_some(hit & 0xFFFF);
        let current = unsafe { SendMessageW(hwnd, LB_GETCURSEL, WPARAM(0), LPARAM(0)) }.0;
        repeated = row.is_some_and(|index| current == index as isize);
        DIRECT_ROW.set(row);
    }
    if msg == WM_KEYDOWN && wparam.0 == VK_RETURN.0 as usize {
        COMMANDS.with(|queue| queue.borrow_mut().push((ID_LIST, ROW_ACTIVATE)));
        if let Ok(parent) = unsafe { GetParent(hwnd) } {
            unsafe {
                let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                    parent,
                    WAKE,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
        return LRESULT(0);
    }
    let result = unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
    if repeated {
        COMMANDS.with(|queue| queue.borrow_mut().push((ID_LIST, LBN_SELCHANGE)));
        if let Ok(parent) = unsafe { GetParent(hwnd) } {
            unsafe {
                let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                    parent,
                    WAKE,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
    }
    result
}

unsafe fn fill(hdc: HDC, rect: &RECT, color: COLORREF) {
    let brush = unsafe { CreateSolidBrush(color) };
    unsafe {
        FillRect(hdc, rect, brush);
        let _ = DeleteObject(brush);
    }
}

unsafe fn round_fill(hdc: HDC, rect: &RECT, color: COLORREF, radius: i32) {
    let brush = unsafe { CreateSolidBrush(color) };
    let pen = unsafe { CreatePen(PS_SOLID, 1, color) };
    unsafe {
        let old_brush = SelectObject(hdc, brush);
        let old_pen = SelectObject(hdc, pen);
        let _ = RoundRect(
            hdc,
            rect.left,
            rect.top,
            rect.right,
            rect.bottom,
            radius,
            radius,
        );
        SelectObject(hdc, old_brush);
        SelectObject(hdc, old_pen);
        let _ = DeleteObject(brush);
        let _ = DeleteObject(pen);
    }
}

unsafe fn label(hdc: HDC, text: &str, mut rect: RECT, color: COLORREF, centered: bool) {
    let mut value = wide(text);
    value.pop();
    unsafe {
        SetBkMode(hdc, TRANSPARENT);
        SetTextColor(hdc, color);
        let align = if centered { DT_CENTER } else { DT_LEFT };
        DrawTextW(
            hdc,
            &mut value,
            &raw mut rect,
            align | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS,
        );
    }
}

unsafe fn create_segoe_font(dpi: i32, point_size: i32, semibold: bool) -> HFONT {
    let height = -(point_size * dpi.max(96) / 72);
    let weight = if semibold { FW_SEMIBOLD } else { FW_NORMAL };
    unsafe {
        CreateFontW(
            height,
            0,
            0,
            0,
            weight.0 as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET.0 as u32,
            OUT_DEFAULT_PRECIS.0 as u32,
            CLIP_DEFAULT_PRECIS.0 as u32,
            CLEARTYPE_QUALITY.0 as u32,
            DEFAULT_PITCH.0 as u32 | FF_DONTCARE.0 as u32,
            w!("Segoe UI"),
        )
    }
}

unsafe fn apply_control_font(parent: HWND, dpi: i32) {
    let font = unsafe { create_segoe_font(dpi, 9, false) };
    let old = CONTROL_FONT.replace(font.0 as isize);
    for id in (ID_SECTION..ID_SECTION + 32)
        .chain([ID_HEADING, ID_LIST, ID_TEXT, ID_TEXT_LABEL, ID_STATUS])
        .chain(ID_BUTTON..ID_BUTTON + MAX_BUTTONS as i32)
    {
        if let Ok(control) = unsafe { GetDlgItem(parent, id) } {
            unsafe {
                SendMessageW(control, WM_SETFONT, WPARAM(font.0 as usize), LPARAM(1));
            }
        }
    }
    if old != 0 {
        unsafe {
            let _ = DeleteObject(HFONT(old as *mut std::ffi::c_void));
        }
    }
}

unsafe fn styled_label(
    hdc: HDC,
    text: &str,
    rect: RECT,
    color: COLORREF,
    point_size: i32,
    semibold: bool,
) {
    let dpi = unsafe { GetDeviceCaps(hdc, LOGPIXELSY) }.max(96);
    let font = unsafe { create_segoe_font(dpi, point_size, semibold) };
    unsafe {
        let old_font = SelectObject(hdc, font);
        label(hdc, text, rect, color, false);
        SelectObject(hdc, old_font);
        let _ = DeleteObject(font);
    }
}

unsafe fn draw_section_icon(hdc: HDC, index: usize, left: i32, top: i32, color: COLORREF) {
    let dpi = unsafe { GetDeviceCaps(hdc, LOGPIXELSY) }.max(96);
    let scale = |value: i32| value * dpi / 96;
    let rect = |x1, y1, x2, y2| RECT {
        left: left + scale(x1),
        top: top + scale(y1),
        right: left + scale(x2),
        bottom: top + scale(y2),
    };
    let brush = unsafe { CreateSolidBrush(color) };
    unsafe {
        match index {
            0 => {
                // Two overlapping sheets: clipboard history.
                FrameRect(hdc, &rect(0, 3, 11, 14), brush);
                FrameRect(hdc, &rect(4, 0, 15, 11), brush);
            }
            1 => {
                // Two linked loops with a shared diagonal bridge.
                FrameRect(hdc, &rect(0, 1, 10, 8), brush);
                FrameRect(hdc, &rect(6, 7, 16, 14), brush);
                fill(hdc, &rect(6, 5, 10, 10), color);
            }
            2 => {
                // A four-zone window layout.
                for zone in [
                    rect(0, 0, 7, 6),
                    rect(9, 0, 16, 6),
                    rect(0, 8, 7, 14),
                    rect(9, 8, 16, 14),
                ] {
                    FrameRect(hdc, &zone, brush);
                }
            }
            _ => {
                // Wheel motion: three offset travel tracks.
                fill(hdc, &rect(1, 1, 3, 14), color);
                fill(hdc, &rect(7, 4, 9, 14), color);
                fill(hdc, &rect(13, 0, 15, 14), color);
                fill(hdc, &rect(0, 1, 4, 3), color);
                fill(hdc, &rect(12, 11, 16, 14), color);
            }
        }
        let _ = DeleteObject(brush);
    }
}

unsafe fn draw_item(item: &DRAWITEMSTRUCT) {
    if item.itemID == u32::MAX && item.CtlID == ID_LIST as u32 {
        return;
    }
    let selected = item.itemState.0 & ODS_SELECTED.0 != 0;
    let focused = item.itemState.0 & ODS_FOCUS.0 != 0;
    let disabled = item.itemState.0 & ODS_DISABLED.0 != 0;
    let dpi = unsafe { GetDeviceCaps(item.hDC, LOGPIXELSY) }.max(96);
    let scale = |value: i32| value * dpi / 96;

    if item.CtlID == ID_LIST as u32 {
        unsafe { fill(item.hDC, &item.rcItem, SURFACE) };
        let card = RECT {
            left: item.rcItem.left + scale(2),
            top: item.rcItem.top + scale(4),
            right: item.rcItem.right - scale(2),
            bottom: item.rcItem.bottom - scale(4),
        };
        unsafe {
            round_fill(
                item.hDC,
                &card,
                if selected { CARD_ACTIVE } else { CARD },
                scale(8),
            )
        };

        let length = unsafe {
            SendMessageW(
                item.hwndItem,
                LB_GETTEXTLEN,
                WPARAM(item.itemID as usize),
                LPARAM(0),
            )
            .0
        };
        if length >= 0 {
            let mut buffer = vec![0u16; length as usize + 1];
            unsafe {
                SendMessageW(
                    item.hwndItem,
                    LB_GETTEXT,
                    WPARAM(item.itemID as usize),
                    LPARAM(buffer.as_mut_ptr() as isize),
                );
            }
            let value = String::from_utf16_lossy(&buffer[..length as usize]);
            let (title, detail) = value.split_once('\t').unwrap_or((&value, ""));
            let switch_state = if title.contains(" · On") {
                Some(true)
            } else if title.contains(" · Off") {
                Some(false)
            } else {
                None
            };
            let title_rect = RECT {
                left: card.left + scale(14),
                top: card.top + scale(4),
                right: card.right - scale(if switch_state.is_some() { 66 } else { 12 }),
                bottom: card.top + scale(29),
            };
            let detail_rect = RECT {
                left: card.left + scale(14),
                top: card.top + scale(27),
                right: card.right - scale(12),
                bottom: card.bottom - scale(3),
            };
            unsafe {
                styled_label(item.hDC, title, title_rect, TEXT, 10, true);
                styled_label(item.hDC, detail, detail_rect, MUTED, 9, false);
            }
            if let Some(on) = switch_state {
                let track = RECT {
                    left: card.right - scale(52),
                    top: card.top + scale(12),
                    right: card.right - scale(14),
                    bottom: card.top + scale(30),
                };
                unsafe {
                    round_fill(item.hDC, &track, if on { BLUE } else { PANEL }, scale(18));
                    let knob_left = if on {
                        track.right - scale(16)
                    } else {
                        track.left + scale(3)
                    };
                    let knob = RECT {
                        left: knob_left,
                        top: track.top + scale(3),
                        right: knob_left + scale(12),
                        bottom: track.bottom - scale(3),
                    };
                    round_fill(item.hDC, &knob, TEXT, scale(12));
                }
            }
        }
        if focused {
            let brush = unsafe { CreateSolidBrush(BLUE) };
            unsafe {
                FrameRect(item.hDC, &card, brush);
                let _ = DeleteObject(brush);
            }
        }
        return;
    }

    let is_section = item.CtlID >= ID_SECTION as u32 && item.CtlID < (ID_SECTION + 32) as u32;
    let active = is_section && ACTIVE_SECTION.get() == (item.CtlID as i32 - ID_SECTION) as usize;
    let first_action = item.CtlID == ID_BUTTON as u32;
    let accented = !disabled && (active || first_action);
    let background = if disabled {
        PANEL
    } else if active || first_action {
        BLUE
    } else if selected {
        CARD_ACTIVE
    } else {
        PANEL
    };
    unsafe { round_fill(item.hDC, &item.rcItem, background, scale(8)) };

    let control_text = get_text(item.hwndItem);
    if is_section {
        let index = (item.CtlID as i32 - ID_SECTION) as usize;
        let icon_color = if disabled {
            MUTED
        } else if active {
            SURFACE
        } else {
            BLUE
        };
        unsafe {
            draw_section_icon(
                item.hDC,
                index,
                item.rcItem.left + scale(10),
                item.rcItem.top + scale(16),
                icon_color,
            );
        }
        let text_rect = RECT {
            left: item.rcItem.left + scale(32),
            right: item.rcItem.right - scale(4),
            ..item.rcItem
        };
        unsafe {
            label(
                item.hDC,
                &control_text,
                text_rect,
                if disabled {
                    MUTED
                } else if accented {
                    SURFACE
                } else {
                    TEXT
                },
                false,
            )
        };
    } else {
        unsafe {
            label(
                item.hDC,
                &control_text,
                item.rcItem,
                if disabled {
                    MUTED
                } else if accented {
                    SURFACE
                } else {
                    TEXT
                },
                true,
            )
        };
    }
    if focused {
        let inset = RECT {
            left: item.rcItem.left + scale(2),
            top: item.rcItem.top + scale(2),
            right: item.rcItem.right - scale(2),
            bottom: item.rcItem.bottom - scale(2),
        };
        let brush = unsafe { CreateSolidBrush(if accented { SURFACE } else { BLUE }) };
        unsafe {
            FrameRect(item.hDC, &inset, brush);
            let _ = DeleteObject(brush);
        }
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    use windows::Win32::UI::WindowsAndMessaging::{
        WM_COMMAND, WM_CTLCOLORBTN, WM_CTLCOLOREDIT, WM_CTLCOLORLISTBOX, WM_CTLCOLORSTATIC,
        WM_DESTROY, WM_DPICHANGED, WM_DRAWITEM, WM_ERASEBKGND, WM_MOVE, WM_SIZE,
    };

    match msg {
        WM_DRAWITEM => {
            let item = unsafe { &*(lparam.0 as *const DRAWITEMSTRUCT) };
            unsafe { draw_item(item) };
            return LRESULT(1);
        }
        WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX | WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
            let hdc = HDC(wparam.0 as *mut std::ffi::c_void);
            let background = if msg == WM_CTLCOLOREDIT {
                PANEL
            } else {
                SURFACE
            };
            unsafe {
                SetBkColor(hdc, background);
                SetTextColor(
                    hdc,
                    if msg == WM_CTLCOLORSTATIC {
                        MUTED
                    } else {
                        TEXT
                    },
                );
            }
            return LRESULT(if msg == WM_CTLCOLOREDIT {
                PANEL_BRUSH.get()
            } else {
                BACKGROUND_BRUSH.get()
            });
        }
        WM_ERASEBKGND => {
            let hdc = HDC(wparam.0 as *mut std::ffi::c_void);
            let mut client = RECT::default();
            unsafe {
                let _ = GetClientRect(hwnd, &raw mut client);
                fill(hdc, &client, SURFACE);
            }
            return LRESULT(1);
        }
        WM_MOVE => {
            let mut frame = RECT::default();
            unsafe {
                if GetWindowRect(hwnd, &raw mut frame).is_ok() {
                    LAST_ORIGIN.set(Some((frame.left, frame.top)));
                }
            }
        }
        WM_DPICHANGED => {
            let dpi = ((wparam.0 >> 16) & 0xFFFF) as i32;
            let suggested = unsafe { &*(lparam.0 as *const RECT) };
            unsafe {
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    suggested.left,
                    suggested.top,
                    suggested.right - suggested.left,
                    suggested.bottom - suggested.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                if let Ok(list) = GetDlgItem(hwnd, ID_LIST) {
                    SendMessageW(
                        list,
                        LB_SETITEMHEIGHT,
                        WPARAM(0),
                        LPARAM((ROW_HEIGHT * dpi.max(96) / 96) as isize),
                    );
                }
                apply_control_font(hwnd, dpi);
            }
            RESIZE.set(true);
            return LRESULT(0);
        }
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
