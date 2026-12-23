use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use super::{Activated, foreground};
use windows::Win32::{
    Foundation::HWND,
    System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
        CoUninitialize,
    },
    UI::{
        Accessibility::*,
        WindowsAndMessaging::{GetLastActivePopup, IsWindowVisible},
    },
};
use windows::core::{Result, VARIANT};

mod choice;
use choice::{Field, choose};

static BUSY: AtomicBool = AtomicBool::new(false);
static GENERATION: AtomicU64 = AtomicU64::new(0);

impl Activated {
    pub fn focus_input(self, enabled: bool) {
        let token = GENERATION.fetch_add(1, Ordering::Relaxed) + 1;
        if !enabled || BUSY.swap(true, Ordering::AcqRel) {
            return;
        }
        let start = Instant::now();
        let spawned = std::thread::Builder::new()
            .name("monitor-input".into())
            .spawn(move || {
                // Windows can report the source briefly after cross-process activation.
                while start.elapsed() < Duration::from_millis(80)
                    && token == GENERATION.load(Ordering::Relaxed)
                    && foreground() == Some(self.source)
                {
                    std::thread::sleep(Duration::from_millis(4));
                }
                let valid = || {
                    token == GENERATION.load(Ordering::Relaxed)
                        && start.elapsed() < Duration::from_millis(500)
                        && foreground() == Some(self.target)
                };
                if valid() && unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok() {
                    let hwnd = HWND(self.target.handle as _);
                    let _ = focus(hwnd, valid);
                    unsafe { CoUninitialize() };
                }
                BUSY.store(false, Ordering::Release);
            });
        if spawned.is_err() {
            BUSY.store(false, Ordering::Release);
        }
    }
}

fn writable(element: &IUIAutomationElement) -> Result<bool> {
    // Query editability without requesting the value or any document text.
    unsafe {
        if let Ok(value) =
            element.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
        {
            return Ok(!value.CurrentIsReadOnly()?.as_bool());
        }
        if let Ok(text) = element.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId)
        {
            let flag = text
                .DocumentRange()?
                .GetAttributeValue(UIA_IsReadOnlyAttributeId)?;
            return Ok(matches!(bool::try_from(&flag), Ok(false)));
        }
        Ok(false)
    }
}

fn candidate(
    automation: &IUIAutomation,
    root: &IUIAutomationElement,
    valid: &impl Fn() -> bool,
) -> Result<Option<IUIAutomationElement>> {
    unsafe {
        let kind = |id: UIA_CONTROLTYPE_ID| {
            automation.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(id.0))
        };
        let condition = automation.CreateOrCondition(
            &kind(UIA_EditControlTypeId)?,
            &kind(UIA_DocumentControlTypeId)?,
        )?;
        let fields = root.FindAll(TreeScope_Descendants, &condition)?;
        let count = fields.Length()?;
        if count > 32 {
            return Ok(None);
        }
        let mut candidates = Vec::new();
        for index in 0..count {
            if !valid() {
                return Ok(None);
            }
            let edit = fields.GetElement(index)?;
            if edit.CurrentIsOffscreen()?.as_bool() || !edit.CurrentIsEnabled()?.as_bool() {
                continue;
            }
            if edit.CurrentIsPassword()?.as_bool() {
                return Ok(None);
            }
            if !edit.CurrentIsKeyboardFocusable()?.as_bool() || !writable(&edit)? {
                continue;
            }
            let field = if edit.CurrentControlType()? == UIA_DocumentControlTypeId {
                Field::Editor
            } else {
                let Some(field) = Field::classify(
                    &edit.CurrentName()?.to_string(),
                    &edit.CurrentAutomationId()?.to_string(),
                    &edit.CurrentAriaRole().unwrap_or_default().to_string(),
                ) else {
                    continue;
                };
                field
            };
            candidates.push((field, edit));
        }
        Ok(choose(candidates))
    }
}

fn focus(hwnd: HWND, valid: impl Fn() -> bool) -> Result<()> {
    unsafe {
        let automation: IUIAutomation =
            CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
        let root = automation.ElementFromHandle(hwnd)?;
        if !valid() {
            return Ok(());
        }
        let previous = automation.GetFocusedElement()?;
        let kind = previous.CurrentControlType()?;
        if previous.CurrentIsPassword()?.as_bool()
            || kind == UIA_EditControlTypeId
            || kind == UIA_ComboBoxControlTypeId
            || (kind == UIA_DocumentControlTypeId && writable(&previous)?)
        {
            return Ok(());
        }
        let Some(edit) = candidate(&automation, &root, &valid)? else {
            return Ok(());
        };
        let popup = GetLastActivePopup(hwnd);
        if (popup == hwnd || !IsWindowVisible(popup).as_bool())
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
