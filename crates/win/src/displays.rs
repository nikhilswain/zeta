// SPDX-License-Identifier: GPL-3.0-or-later
//! Monitor settings from software: brightness, contrast, picture mode,
//! colour temperature, volume and input over DDC/CI (the control channel in
//! the video cable), and brightness of a laptop's own panel. A monitor only
//! gets the controls its capabilities string lists.

use std::collections::HashMap;
use std::sync::Mutex;

use windows::Win32::Devices::Display::{
    CapabilitiesRequestAndCapabilitiesReply, DestroyPhysicalMonitors, GetCapabilitiesStringLength,
    GetNumberOfPhysicalMonitorsFromHMONITOR, GetPhysicalMonitorsFromHMONITOR,
    GetVCPFeatureAndVCPFeatureReply, PHYSICAL_MONITOR, SetVCPFeature,
};
use windows::Win32::Foundation::{BOOL, CloseHandle, HANDLE, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, HDC, HMONITOR};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::IO::DeviceIoControl;
use windows::core::w;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Control {
    Brightness,
    Contrast,
    Volume,
    Mute,
    /// Picture mode (standard, movie, ...).
    Mode,
    /// Colour temperature preset.
    Color,
    Input,
}

impl Control {
    fn code(self) -> u8 {
        match self {
            Control::Brightness => 0x10,
            Control::Contrast => 0x12,
            Control::Color => 0x14,
            Control::Input => 0x60,
            Control::Volume => 0x62,
            Control::Mute => 0x8D,
            Control::Mode => 0xDC,
        }
    }
}

/// A slider: where it is and its top value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Level {
    pub now: u32,
    pub max: u32,
}

/// A list of choices: the monitor's values, and the current one if it says.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Choice {
    pub values: Vec<u32>,
    pub now: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Display {
    pub name: String,
    /// A laptop's own panel: brightness only, set through Windows.
    pub built_in: bool,
    pub brightness: Option<Level>,
    pub contrast: Option<Level>,
    pub volume: Option<Level>,
    pub muted: Option<bool>,
    pub mode: Choice,
    pub color: Choice,
    pub input: Choice,
}

/// The `vcp(...)` part of a capabilities string: each code, with the values
/// it lists (none for a plain range).
pub fn parse_caps(caps: &str) -> HashMap<u8, Vec<u32>> {
    let mut out = HashMap::new();
    let Some(start) = caps.find("vcp(") else {
        return out;
    };
    let mut depth = 1;
    let mut token = String::new();
    let mut last: Option<u8> = None;
    let mut flush = |token: &mut String, depth: i32, last: &mut Option<u8>| {
        for pair in token.as_bytes().chunks(2) {
            let Some(n) = std::str::from_utf8(pair)
                .ok()
                .and_then(|p| u32::from_str_radix(p, 16).ok())
            else {
                continue;
            };
            if depth == 1 {
                *last = Some(n as u8);
                out.entry(n as u8).or_insert_with(Vec::new);
            } else if let Some(code) = last {
                out.entry(*code).or_insert_with(Vec::new).push(n);
            }
        }
        token.clear();
    };
    for c in caps[start + 4..].chars() {
        match c {
            '(' => {
                flush(&mut token, depth, &mut last);
                depth += 1;
            }
            ')' => {
                flush(&mut token, depth, &mut last);
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            c if c.is_ascii_hexdigit() => token.push(c),
            _ => flush(&mut token, depth, &mut last),
        }
    }
    out
}

/// The `model(...)` part of a capabilities string.
pub fn model_of(caps: &str) -> Option<String> {
    let rest = &caps[caps.find("model(")? + 6..];
    let name = rest[..rest.find(')')?].trim();
    (!name.is_empty()).then(|| name.to_string())
}

/// A plain name for a value of a list control; `None` for one only the
/// maker knows (shown as a numbered choice).
pub fn value_name(control: Control, value: u32) -> Option<&'static str> {
    Some(match (control, value) {
        (Control::Mode, 0x00) => "Standard",
        (Control::Mode, 0x01) => "Productivity",
        (Control::Mode, 0x02) => "Mixed",
        (Control::Mode, 0x03) => "Movie",
        (Control::Mode, 0x04) => "User",
        (Control::Mode, 0x05) => "Game",
        (Control::Mode, 0x06) => "Sports",
        (Control::Mode, 0x07) => "Professional",
        (Control::Mode, 0x08) => "Low power",
        (Control::Mode, 0xF0) => "Dynamic contrast",
        (Control::Color, 0x01) => "sRGB",
        (Control::Color, 0x02) => "Native",
        (Control::Color, 0x03) => "4000 K",
        (Control::Color, 0x04) => "5000 K (warm)",
        (Control::Color, 0x05) => "6500 K (normal)",
        (Control::Color, 0x06) => "7500 K",
        (Control::Color, 0x07) => "8200 K",
        (Control::Color, 0x08) => "9300 K (cool)",
        (Control::Color, 0x09) => "10000 K",
        (Control::Color, 0x0A) => "11500 K",
        (Control::Color, 0x0B) => "User",
        (Control::Color, 0x0C) => "User 2",
        (Control::Color, 0x0D) => "User 3",
        (Control::Input, 0x01) => "VGA",
        (Control::Input, 0x02) => "VGA 2",
        (Control::Input, 0x03) => "DVI",
        (Control::Input, 0x04) => "DVI 2",
        (Control::Input, 0x0F) => "DisplayPort",
        (Control::Input, 0x10) => "DisplayPort 2",
        (Control::Input, 0x11) => "HDMI",
        (Control::Input, 0x12) => "HDMI 2",
        (Control::Input, 0x1B) => "USB-C",
        _ => return None,
    })
}

struct Handles(Vec<(PHYSICAL_MONITOR, RECT)>);

impl Handles {
    fn open() -> Self {
        unsafe extern "system" fn each(
            monitor: HMONITOR,
            _: HDC,
            rect: *mut RECT,
            out: LPARAM,
        ) -> BOOL {
            // SAFETY: `out` is the Vec passed below, alive for the whole call;
            // `rect` is valid for the callback.
            unsafe {
                let out = &mut *(out.0 as *mut Vec<(PHYSICAL_MONITOR, RECT)>);
                let mut count = 0u32;
                if GetNumberOfPhysicalMonitorsFromHMONITOR(monitor, &mut count).is_ok() && count > 0
                {
                    let mut found = vec![PHYSICAL_MONITOR::default(); count as usize];
                    if GetPhysicalMonitorsFromHMONITOR(monitor, &mut found).is_ok() {
                        out.extend(found.into_iter().map(|m| (m, *rect)));
                    }
                }
            }
            BOOL(1)
        }
        let mut list: Vec<(PHYSICAL_MONITOR, RECT)> = Vec::new();
        // SAFETY: the callback only runs during this call.
        unsafe {
            let _ = EnumDisplayMonitors(
                HDC::default(),
                None,
                Some(each),
                LPARAM(&raw mut list as isize),
            );
        }
        // Left to right, so the order is steady between reads.
        list.sort_by_key(|(_, r)| (r.left, r.top));
        Handles(list)
    }
}

impl Drop for Handles {
    fn drop(&mut self) {
        let all: Vec<PHYSICAL_MONITOR> = self.0.iter().map(|(m, _)| *m).collect();
        if !all.is_empty() {
            // SAFETY: handles this struct opened.
            unsafe {
                let _ = DestroyPhysicalMonitors(&all);
            }
        }
    }
}

/// Capabilities strings by monitor position; asking takes a second or two.
type CapsByPlace = HashMap<(i32, i32, i32), String>;
static CAPS: Mutex<Option<CapsByPlace>> = Mutex::new(None);

fn caps_of(monitor: &PHYSICAL_MONITOR, rect: &RECT) -> String {
    let key = (rect.left, rect.top, rect.right);
    if let Some(known) = CAPS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .and_then(|m| m.get(&key))
    {
        return known.clone();
    }
    let mut text = String::new();
    // SAFETY: the buffer is the length the monitor reported.
    unsafe {
        let mut len = 0u32;
        if GetCapabilitiesStringLength(monitor.hPhysicalMonitor, &mut len) != 0 && len > 0 {
            let mut buf = vec![0u8; len as usize];
            if CapabilitiesRequestAndCapabilitiesReply(monitor.hPhysicalMonitor, &mut buf) != 0 {
                let end = buf.iter().position(|b| *b == 0).unwrap_or(buf.len());
                text = String::from_utf8_lossy(&buf[..end]).into_owned();
            }
        }
    }
    CAPS.lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(HashMap::new)
        .insert(key, text.clone());
    text
}

fn vcp(handle: HANDLE, control: Control) -> Option<(u32, u32)> {
    let (mut now, mut max) = (0u32, 0u32);
    // SAFETY: plain out-parameters.
    let ok = unsafe {
        GetVCPFeatureAndVCPFeatureReply(handle, control.code(), None, &mut now, Some(&mut max))
    };
    (ok != 0).then_some((now & 0xFFFF, max))
}

const LCD_QUERY: u32 = 0x0023_0498;
const LCD_SET: u32 = 0x0023_049C;

fn lcd<T>(work: impl FnOnce(HANDLE) -> Option<T>) -> Option<T> {
    // SAFETY: opening the display class device; closed below.
    let handle = unsafe {
        CreateFileW(
            w!("\\\\.\\LCD"),
            0xC000_0000,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            Default::default(),
            None,
        )
    }
    .ok()?;
    let out = work(handle);
    // SAFETY: the handle opened above.
    unsafe {
        let _ = CloseHandle(handle);
    }
    out
}

fn panel_brightness() -> Option<u32> {
    lcd(|handle| {
        // DISPLAY_BRIGHTNESS: policy, on mains, on battery.
        let mut reply = [0u8; 3];
        let mut got = 0u32;
        // SAFETY: a three-byte reply buffer, as the call documents.
        unsafe {
            DeviceIoControl(
                handle,
                LCD_QUERY,
                None,
                0,
                Some(reply.as_mut_ptr().cast()),
                3,
                Some(&mut got),
                None,
            )
        }
        .ok()?;
        Some(u32::from(if crate::battery_discharging().is_some() {
            reply[2]
        } else {
            reply[1]
        }))
    })
}

fn set_panel_brightness(percent: u32) -> bool {
    let level = percent.min(100) as u8;
    lcd(|handle| {
        let request = [3u8, level, level];
        let mut got = 0u32;
        // SAFETY: a three-byte request buffer, as the call documents.
        unsafe {
            DeviceIoControl(
                handle,
                LCD_SET,
                Some(request.as_ptr().cast()),
                3,
                None,
                0,
                Some(&mut got),
                None,
            )
        }
        .ok()
    })
    .is_some()
}

/// Every screen and what can be changed on it, left to right.
pub fn read() -> Vec<Display> {
    let handles = Handles::open();
    let mut panel = panel_brightness();
    let mut out = Vec::new();
    for (monitor, rect) in &handles.0 {
        let caps = caps_of(monitor, rect);
        let codes = parse_caps(&caps);
        let handle = monitor.hPhysicalMonitor;
        if codes.is_empty() {
            // No DDC/CI: the laptop's own panel, if Windows can dim one.
            let brightness = panel.take().map(|now| Level { now, max: 100 });
            out.push(Display {
                name: if brightness.is_some() {
                    "Built-in display".into()
                } else {
                    "Display".into()
                },
                built_in: brightness.is_some(),
                brightness,
                ..Display::default()
            });
            continue;
        }
        let level = |control: Control| {
            codes
                .contains_key(&control.code())
                .then(|| vcp(handle, control))
                .flatten()
                .filter(|(_, max)| *max > 0)
                .map(|(now, max)| Level { now, max })
        };
        let choice = |control: Control| {
            let values = codes.get(&control.code()).cloned().unwrap_or_default();
            if values.len() < 2 {
                return Choice::default();
            }
            let read = vcp(handle, control);
            // Some monitors list picture modes, will not say which is set,
            // and ignore a change: leave the control out.
            if read.is_none() && control == Control::Mode {
                return Choice::default();
            }
            let now = read
                .map(|(now, _)| now & 0xFF)
                .filter(|now| values.contains(now));
            Choice { values, now }
        };
        out.push(Display {
            name: model_of(&caps).unwrap_or_else(|| "Monitor".into()),
            built_in: false,
            brightness: level(Control::Brightness),
            contrast: level(Control::Contrast),
            volume: level(Control::Volume),
            // 1 is muted, 2 is not.
            muted: codes
                .contains_key(&Control::Mute.code())
                .then(|| vcp(handle, Control::Mute))
                .flatten()
                .map(|(now, _)| now & 0xFF == 1),
            mode: choice(Control::Mode),
            color: choice(Control::Color),
            input: choice(Control::Input),
        });
    }
    out
}

/// Change one control on the screen at `index` in [`read`]'s order. For
/// `Mute`, 1 mutes and 0 unmutes.
pub fn set(index: usize, control: Control, value: u32) -> Result<(), String> {
    let handles = Handles::open();
    let (monitor, rect) = handles.0.get(index).ok_or("That screen is gone.")?;
    if parse_caps(&caps_of(monitor, rect)).is_empty() {
        return if control == Control::Brightness && set_panel_brightness(value) {
            Ok(())
        } else {
            Err("This screen can't be changed from here.".into())
        };
    }
    let value = match control {
        Control::Mute => {
            if value == 1 {
                1
            } else {
                2
            }
        }
        _ => value,
    };
    // SAFETY: a handle from the list above.
    if unsafe { SetVCPFeature(monitor.hPhysicalMonitor, control.code(), value) } != 0 {
        Ok(())
    } else {
        Err("The monitor did not accept the change.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ACER: &str = "(vcp(04 10 12 14(05 06 08 0B) 16 18 1A 52  59 5A 5B 5C 5D 5E60( 0F 11) 62 9B 9C 9D 9E 9F A08D(01 02) C8 C9 CC(01 02 03  04 05 06 07 08 09 0A 0C 0D 0E 14 16 1E 24) C6 DC(00 0B 0C 0D 0E 0F 10) D6(01 02 04 05) ED E7(00 01 02) E8(00 01 02) E0(00 04 05 06) E1(00 01 02) F8)prot(ACER)type(LCD)cmds(01 02 03 07 0C F3)mccs_ver(2.2)asset_eep(64)mpu_ver(V001)model(SA272U P1)mswhql(1))";

    #[test]
    fn reads_a_real_capabilities_string() {
        let codes = parse_caps(ACER);
        assert_eq!(codes[&0x10], Vec::<u32>::new());
        assert_eq!(codes[&0x14], [0x05, 0x06, 0x08, 0x0B]);
        // Codes run together with no space: "5E60(" and "A08D(".
        assert_eq!(codes[&0x60], [0x0F, 0x11]);
        assert!(codes.contains_key(&0x5E) && codes.contains_key(&0xA0));
        assert_eq!(codes[&0x8D], [1, 2]);
        assert_eq!(codes[&0xDC], [0x00, 0x0B, 0x0C, 0x0D, 0x0E, 0x0F, 0x10]);
        assert!(codes.contains_key(&0xF8) && !codes.contains_key(&0x01));
        assert_eq!(model_of(ACER).as_deref(), Some("SA272U P1"));
        assert!(parse_caps("").is_empty() && parse_caps("(prot(monitor))").is_empty());
    }

    #[test]
    fn names_the_values_it_knows() {
        assert_eq!(value_name(Control::Input, 0x11), Some("HDMI"));
        assert_eq!(value_name(Control::Color, 0x05), Some("6500 K (normal)"));
        assert_eq!(value_name(Control::Mode, 0x0B), None);
    }

    #[test]
    fn reading_the_screens_does_not_fail() {
        for d in read() {
            assert!(!d.name.is_empty());
        }
    }
}
