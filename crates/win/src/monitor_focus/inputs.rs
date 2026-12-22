use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use super::{Activated, foreground, program};
use windows::Win32::{
    Foundation::HWND,
    System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
        CoUninitialize,
    },
    UI::{
        Accessibility::*,
        WindowsAndMessaging::{GetLastActivePopup, GetWindowTextW, IsWindowVisible},
    },
};
use windows::core::{Result, VARIANT};

#[derive(Clone, Copy)]
enum Field {
    Message,
    Search,
}

fn target_field(app: &str, title: &str, discord: bool, youtube: bool) -> Option<Field> {
    match app {
        "discord.exe" | "discordptb.exe" | "discordcanary.exe" if discord => Some(Field::Message),
        "chrome.exe" | "msedge.exe" | "firefox.exe" | "brave.exe" | "opera.exe" | "vivaldi.exe"
        | "arc.exe" | "dia.exe"
            if youtube
                && title
                    .replace(" — ", " - ")
                    .split(" - ")
                    .any(|p| p.trim() == "YouTube") =>
        {
            Some(Field::Search)
        }
        _ => None,
    }
}

impl Field {
    fn matches(self, label: &str, id: &str) -> bool {
        let name = label.trim().to_ascii_lowercase();
        match self {
            Self::Message => {
                name.starts_with("message #")
                    || name.starts_with("message @")
                    || name == "send a message"
                    || name == "message"
            }
            Self::Search => name == "search" && matches!(id, "search" | "search-input" | ""),
        }
    }
}

static BUSY: AtomicBool = AtomicBool::new(false);
static GENERATION: AtomicU64 = AtomicU64::new(0);

impl Activated {
    pub fn focus_input(self, discord: bool, youtube: bool) {
        let token = GENERATION.fetch_add(1, Ordering::Relaxed) + 1;
        if !(discord || youtube) || BUSY.swap(true, Ordering::AcqRel) {
            return;
        }
        let start = Instant::now();
        let spawned = std::thread::Builder::new()
            .name("monitor-input".into())
            .spawn(move || {
                let valid = || {
                    token == GENERATION.load(Ordering::Relaxed)
                        && start.elapsed() < Duration::from_millis(500)
                        && foreground() == Some(self.target)
                };
                if valid() {
                    let hwnd = HWND(self.target.handle as _);
                    let mut title = [0u16; 512];
                    let n = unsafe { GetWindowTextW(hwnd, &mut title) };
                    let title = String::from_utf16_lossy(&title[..n.max(0) as usize]);
                    if let Some(field) =
                        target_field(&program(self.target.pid), &title, discord, youtube)
                        && unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok()
                    {
                        let _ = focus(hwnd, field, valid);
                        unsafe { CoUninitialize() };
                    }
                }
                BUSY.store(false, Ordering::Release);
            });
        if spawned.is_err() {
            BUSY.store(false, Ordering::Release);
        }
    }
}

fn focus(hwnd: HWND, field: Field, valid: impl Fn() -> bool) -> Result<()> {
    // Keep COM objects on this worker. Never read field values or type into a window.
    unsafe {
        let automation: IUIAutomation =
            CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
        let root = automation.ElementFromHandle(hwnd)?;
        let previous = automation.GetFocusedElement()?;
        if previous.CurrentIsPassword()?.as_bool()
            || previous.CurrentControlType()? == UIA_EditControlTypeId
        {
            return Ok(());
        }
        let edits = automation.CreatePropertyCondition(
            UIA_ControlTypePropertyId,
            &VARIANT::from(UIA_EditControlTypeId.0),
        )?;
        let fields = root.FindAll(TreeScope_Descendants, &edits)?;
        let mut found = None;
        for index in 0..fields.Length()? {
            if !valid() {
                return Ok(());
            }
            let edit = fields.GetElement(index)?;
            if edit.CurrentIsPassword()?.as_bool()
                || edit.CurrentIsOffscreen()?.as_bool()
                || !edit.CurrentIsEnabled()?.as_bool()
                || !edit.CurrentIsKeyboardFocusable()?.as_bool()
                || !field.matches(
                    &edit.CurrentName()?.to_string(),
                    &edit.CurrentAutomationId()?.to_string(),
                )
            {
                continue;
            }
            if let Ok(value) =
                edit.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
                && value.CurrentIsReadOnly()?.as_bool()
            {
                continue;
            }
            if found.replace(edit).is_some() {
                return Ok(());
            }
        }
        let popup = GetLastActivePopup(hwnd);
        if let Some(edit) = found
            && (popup == hwnd || !IsWindowVisible(popup).as_bool())
            && automation
                .CompareElements(&previous, &automation.GetFocusedElement()?)?
                .as_bool()
            && valid()
        {
            edit.SetFocus()?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_known_fields_in_enabled_apps() {
        assert!(target_field("discord.exe", "", false, true).is_none());
        assert!(target_field("chrome.exe", "YouTube Studio - Google Chrome", true, true).is_none());
        assert!(
            target_field("chrome.exe", "Music - YouTube - Google Chrome", false, true).is_some()
        );
        assert!(target_field("code.exe", "YouTube", true, true).is_none());
        assert!(Field::Message.matches("Message #general", ""));
        assert!(Field::Message.matches("Message @Sam", ""));
        assert!(!Field::Message.matches("Search", ""));
        assert!(!Field::Search.matches("Search", "address-bar"));
    }
}
