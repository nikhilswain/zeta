// SPDX-License-Identifier: GPL-3.0-or-later
//! Each app's own volume on the default output, as the Windows volume mixer
//! shows it. An app may play through several sessions (a browser's tabs);
//! they are one row here, keyed by the program's path. Owned by one
//! thread; COM must be initialised there.

use std::cell::RefCell;
use std::collections::HashMap;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::{
    AudioSessionStateActive, AudioSessionStateExpired, IAudioSessionControl2,
    IAudioSessionManager2, IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator,
    eMultimedia, eRender,
};
use windows::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
};

use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::core::{GUID, HSTRING, Interface, PCWSTR, PWSTR};

/// The row for Windows' own sounds.
pub const SYSTEM: &str = "system";

#[derive(Debug, Clone, PartialEq)]
pub struct AppAudio {
    /// The program's path in lower case, or [`SYSTEM`].
    pub key: String,
    pub name: String,
    /// 0..1, the app's own level under the system volume.
    pub volume: f32,
    pub muted: bool,
    /// Playing something right now.
    pub active: bool,
    /// How loud it is this moment, 0..1.
    pub peak: f32,
}

struct Session {
    key: String,
    pid: u32,
    control: IAudioSessionControl2,
}

fn sessions() -> windows::core::Result<Vec<Session>> {
    // SAFETY: plain COM calls on interfaces this thread created.
    unsafe {
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let device = devices.GetDefaultAudioEndpoint(eRender, eMultimedia)?;
        let manager: IAudioSessionManager2 = device.Activate(CLSCTX_ALL, None)?;
        let list = manager.GetSessionEnumerator()?;
        let mut found = Vec::new();
        for i in 0..list.GetCount()? {
            let Ok(control) = list
                .GetSession(i)
                .and_then(|s| s.cast::<IAudioSessionControl2>())
            else {
                continue;
            };
            if control
                .GetState()
                .is_ok_and(|s| s == AudioSessionStateExpired)
            {
                continue;
            }
            // S_OK means it is; S_FALSE that it is not.
            let system = control.IsSystemSoundsSession().0 == 0;
            let pid = control.GetProcessId().unwrap_or(0);
            let key = if system {
                SYSTEM.to_string()
            } else {
                match session_path(&control, pid) {
                    Some(path) => path,
                    None => continue,
                }
            };
            found.push(Session { key, pid, control });
        }
        Ok(found)
    }
}

thread_local! {
    /// A session's program, by the session's own id (unique, unlike a pid
    /// that Windows hands out again).
    static PATHS: RefCell<HashMap<String, String>> = RefCell::new(HashMap::new());
    /// A program's name, by its path.
    static NAMES: RefCell<HashMap<String, String>> = RefCell::new(HashMap::new());
}

/// The lower-cased program path behind a session, looked up once.
fn session_path(control: &IAudioSessionControl2, pid: u32) -> Option<String> {
    // SAFETY: the id string is copied, then freed with the allocator that
    // made it.
    let instance = unsafe {
        let raw = control.GetSessionInstanceIdentifier().ok()?;
        let text = raw.to_string().unwrap_or_default();
        CoTaskMemFree(Some(raw.0 as *const _));
        text
    };
    if let Some(path) = PATHS.with(|paths| paths.borrow().get(&instance).cloned()) {
        return Some(path);
    }
    let path = image_path(pid)?.to_lowercase();
    PATHS.with(|paths| {
        let mut paths = paths.borrow_mut();
        if paths.len() > 512 {
            paths.clear();
        }
        paths.insert(instance, path.clone());
    });
    Some(path)
}

/// How loud the default output is this moment. Read-only; made and used on
/// one thread.
pub struct Meter(IAudioMeterInformation);

impl Meter {
    pub fn open() -> windows::core::Result<Self> {
        // SAFETY: plain COM calls on interfaces this thread created.
        unsafe {
            let devices: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let device = devices.GetDefaultAudioEndpoint(eRender, eMultimedia)?;
            Ok(Self(device.Activate(CLSCTX_ALL, None)?))
        }
    }

    /// 0..1, the loudest sample of the last few milliseconds.
    pub fn peak(&self) -> f32 {
        // SAFETY: as above.
        unsafe { self.0.GetPeakValue() }.unwrap_or(0.0)
    }
}

/// Every app with sound on the default output, one row each, by name (a
/// steady order, so rows do not jump as apps start and stop); Windows' own
/// sounds last.
pub fn list() -> windows::core::Result<Vec<AppAudio>> {
    let mut apps: Vec<AppAudio> = Vec::new();
    for session in sessions()? {
        // SAFETY: as above.
        let (volume, muted, active, peak) = unsafe {
            let level: ISimpleAudioVolume = match session.control.cast() {
                Ok(level) => level,
                Err(_) => continue,
            };
            let peak = session
                .control
                .cast::<IAudioMeterInformation>()
                .and_then(|meter| meter.GetPeakValue())
                .unwrap_or(0.0);
            (
                level.GetMasterVolume().unwrap_or(1.0),
                level.GetMute().is_ok_and(|m| m.as_bool()),
                session
                    .control
                    .GetState()
                    .is_ok_and(|s| s == AudioSessionStateActive),
                peak,
            )
        };
        match apps.iter_mut().find(|app| app.key == session.key) {
            // One row per program; it is as loud as its loudest session.
            Some(app) => {
                app.active |= active;
                app.peak = app.peak.max(peak);
                if active {
                    app.volume = volume;
                    app.muted = muted;
                }
            }
            None => apps.push(AppAudio {
                name: if session.key == SYSTEM {
                    "System sounds".into()
                } else {
                    app_name(&session.key, session.pid)
                },
                key: session.key,
                volume,
                muted,
                active,
                peak,
            }),
        }
    }
    apps.sort_by(|a, b| {
        (a.key == SYSTEM, a.name.to_lowercase(), &a.key).cmp(&(
            b.key == SYSTEM,
            b.name.to_lowercase(),
            &b.key,
        ))
    });
    Ok(apps)
}

/// Set one app's volume, every session of it.
pub fn set_volume(key: &str, volume: f32) -> windows::core::Result<()> {
    let volume = if volume.is_finite() {
        volume.clamp(0.0, 1.0)
    } else {
        return Ok(());
    };
    each(key, |level| {
        // SAFETY: as above.
        unsafe {
            level.SetMasterVolume(volume, &GUID::zeroed())?;
            // Raising a muted app means "let me hear it".
            if volume > 0.0 && level.GetMute()?.as_bool() {
                level.SetMute(false, &GUID::zeroed())?;
            }
        }
        Ok(())
    })
}

pub fn set_muted(key: &str, muted: bool) -> windows::core::Result<()> {
    // SAFETY: as above.
    each(key, |level| unsafe {
        level.SetMute(muted, &GUID::zeroed())
    })
}

/// Flip one app's mute, by how its first session is now.
pub fn toggle_muted(key: &str) -> windows::core::Result<()> {
    let now = sessions()?
        .iter()
        .filter(|s| s.key == key)
        .find_map(|s| s.control.cast::<ISimpleAudioVolume>().ok())
        // SAFETY: as above.
        .map(|level| unsafe { level.GetMute() }.is_ok_and(|m| m.as_bool()));
    match now {
        Some(muted) => set_muted(key, !muted),
        None => Ok(()),
    }
}

fn each(
    key: &str,
    change: impl Fn(&ISimpleAudioVolume) -> windows::core::Result<()>,
) -> windows::core::Result<()> {
    // Every session gets it, even past one that refuses.
    let mut first = Ok(());
    for session in sessions()?.iter().filter(|s| s.key == key) {
        if let Ok(level) = session.control.cast::<ISimpleAudioVolume>()
            && let Err(err) = change(&level)
            && first.is_ok()
        {
            first = Err(err);
        }
    }
    first
}

pub(crate) fn image_path(pid: u32) -> Option<String> {
    if pid == 0 {
        return None;
    }
    // SAFETY: a query-only handle, closed below.
    let handle: HANDLE =
        unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let mut buffer = [0u16; 1024];
    let mut length = buffer.len() as u32;
    // SAFETY: `buffer` is a live local of the size we pass.
    let query = unsafe {
        QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &raw mut length,
        )
    };
    // SAFETY: closing the handle we opened.
    unsafe {
        let _ = CloseHandle(handle);
    }
    query.ok()?;
    Some(String::from_utf16_lossy(&buffer[..length as usize]))
}

/// The program's own name ("Google Chrome"), else its file name.
pub(crate) fn app_name(path: &str, _pid: u32) -> String {
    if let Some(name) = NAMES.with(|names| names.borrow().get(path).cloned()) {
        return name;
    }
    let name = description(path)
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| crate::media::app_label(path));
    NAMES.with(|names| names.borrow_mut().insert(path.to_string(), name.clone()));
    name
}

/// The FileDescription in the program's version resource.
fn description(path: &str) -> Option<String> {
    let path = HSTRING::from(path);
    // SAFETY: reads the version resource into a buffer of the size Windows
    // asked for; the strings read point into that buffer while it lives.
    unsafe {
        let size = GetFileVersionInfoSizeW(PCWSTR(path.as_ptr()), None);
        if size == 0 {
            return None;
        }
        // u32s, so the u16 text read out of it is aligned.
        let mut data = vec![0u32; (size as usize).div_ceil(4)];
        GetFileVersionInfoW(PCWSTR(path.as_ptr()), 0, size, data.as_mut_ptr().cast()).ok()?;
        // The first language the file lists.
        let mut table: *mut core::ffi::c_void = std::ptr::null_mut();
        let mut length = 0u32;
        let query = HSTRING::from("\\VarFileInfo\\Translation");
        if !VerQueryValueW(
            data.as_ptr().cast(),
            PCWSTR(query.as_ptr()),
            &mut table,
            &mut length,
        )
        .as_bool()
            || length < 4
        {
            return None;
        }
        let words = std::slice::from_raw_parts(table as *const u16, 2);
        let query = HSTRING::from(format!(
            "\\StringFileInfo\\{:04x}{:04x}\\FileDescription",
            words[0], words[1]
        ));
        let mut text: *mut core::ffi::c_void = std::ptr::null_mut();
        if !VerQueryValueW(
            data.as_ptr().cast(),
            PCWSTR(query.as_ptr()),
            &mut text,
            &mut length,
        )
        .as_bool()
            || length == 0
        {
            return None;
        }
        let chars = std::slice::from_raw_parts(text as *const u16, length as usize);
        let end = chars.iter().position(|&c| c == 0).unwrap_or(chars.len());
        Some(String::from_utf16_lossy(&chars[..end]).trim().to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Read-only: lists what has sound now and changes nothing.
    #[test]
    fn apps_with_sound_can_be_listed() {
        use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
        // SAFETY: this test thread's own apartment.
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if let Ok(apps) = list() {
            for app in &apps {
                assert!(!app.name.is_empty());
                assert!((0.0..=1.0).contains(&app.volume));
            }
        }
    }

    #[test]
    fn programs_are_named_from_their_version_resource() {
        let windir = std::env::var("WINDIR").unwrap_or_default();
        let notepad = format!("{windir}\\notepad.exe");
        if std::path::Path::new(&notepad).exists() {
            assert_ne!(app_name(&notepad, 0), "", "{notepad}");
        }
    }
}
