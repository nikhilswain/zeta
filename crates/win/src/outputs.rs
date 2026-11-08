// SPDX-License-Identifier: GPL-3.0-or-later
//! The sound outputs (speakers, headphones, monitors) and which one Windows
//! plays to. Choosing one makes it the default, as the taskbar's sound
//! output picker does. Owned by one thread; COM must be initialised there.

use windows::Win32::Media::Audio::{
    DEVICE_STATE_ACTIVE, IMMDeviceEnumerator, MMDeviceEnumerator, eConsole, eMultimedia, eRender,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree, STGM_READ};
use windows::Win32::UI::Shell::PropertiesSystem::PROPERTYKEY;
use windows::core::{BSTR, GUID, HSTRING, PCWSTR};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    /// Windows' endpoint id; opaque.
    pub id: String,
    /// "Speakers (Realtek(R) Audio)".
    pub name: String,
    /// Windows plays to this one now.
    pub current: bool,
}

/// Active outputs, in Windows' order.
pub fn list() -> windows::core::Result<Vec<Device>> {
    // SAFETY: COM calls on interfaces this thread created; the id strings
    // Windows allocates are copied, then freed with CoTaskMemFree.
    unsafe {
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let current = devices
            .GetDefaultAudioEndpoint(eRender, eMultimedia)
            .and_then(|device| take_id(device.GetId()?))
            .ok();
        let all = devices.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        let mut list = Vec::new();
        for index in 0..all.GetCount()? {
            let device = all.Item(index)?;
            let id = take_id(device.GetId()?)?;
            let name = device
                .OpenPropertyStore(STGM_READ)
                .and_then(|store| store.GetValue(&FRIENDLY_NAME))
                .ok()
                .and_then(|value| BSTR::try_from(&value).ok())
                .map(|name| name.to_string())
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| "Sound output".into());
            list.push(Device {
                current: current.as_deref() == Some(id.as_str()),
                id,
                name,
            });
        }
        Ok(list)
    }
}

/// Play to this output from now on, for everything that follows the default.
pub fn choose(id: &str) -> windows::core::Result<()> {
    let id = HSTRING::from(id);
    // SAFETY: the policy object is created and used on this thread; `id`
    // outlives the calls.
    unsafe {
        let policy: IPolicyConfig = CoCreateInstance(&POLICY_CONFIG_CLIENT, None, CLSCTX_ALL)?;
        for role in [eConsole, eMultimedia] {
            policy.SetDefaultEndpoint(PCWSTR(id.as_ptr()), role).ok()?;
        }
    }
    Ok(())
}

/// Headphones and headsets get their own icon; the rest are speakers.
pub fn is_headphones(name: &str) -> bool {
    let name = name.to_lowercase();
    [
        "headphone",
        "headset",
        "earphone",
        "airpods",
        "buds",
        "hands-free",
    ]
    .iter()
    .any(|word| name.contains(word))
}

unsafe fn take_id(raw: windows::core::PWSTR) -> windows::core::Result<String> {
    // SAFETY: `raw` is a CoTaskMem string from GetId, freed exactly once here.
    unsafe {
        let id = raw.to_string();
        CoTaskMemFree(Some(raw.0 as *const _));
        id.map_err(|_| windows::core::Error::from(windows::Win32::Foundation::E_UNEXPECTED))
    }
}

const FRIENDLY_NAME: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0),
    pid: 14,
};

/// The undocumented class behind Windows' own output picker (also used by
/// EarTrumpet and SoundSwitch). Approved in SAFETY.md, 2026-11-08.
const POLICY_CONFIG_CLIENT: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

/// Only the slot we call is typed; the ones before it keep the table's
/// shape and are never called. Its own module, for the names Windows gives.
mod policy {
    #![allow(non_snake_case, dead_code)]
    use windows::Win32::Media::Audio::ERole;
    use windows::core::{HRESULT, IUnknown, IUnknown_Vtbl, PCWSTR};

    #[windows::core::interface("f8679f50-850a-41cf-9c72-430f290290c8")]
    pub unsafe trait IPolicyConfig: IUnknown {
        fn GetMixFormat(&self) -> HRESULT;
        fn GetDeviceFormat(&self) -> HRESULT;
        fn ResetDeviceFormat(&self) -> HRESULT;
        fn SetDeviceFormat(&self) -> HRESULT;
        fn GetProcessingPeriod(&self) -> HRESULT;
        fn SetProcessingPeriod(&self) -> HRESULT;
        fn GetShareMode(&self) -> HRESULT;
        fn SetShareMode(&self) -> HRESULT;
        fn GetPropertyValue(&self) -> HRESULT;
        fn SetPropertyValue(&self) -> HRESULT;
        pub fn SetDefaultEndpoint(&self, id: PCWSTR, role: ERole) -> HRESULT;
        fn SetEndpointVisibility(&self) -> HRESULT;
    }
}
use policy::IPolicyConfig;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headphones_are_told_from_speakers_by_name() {
        assert!(is_headphones("Headphones (WH-1000XM4)"));
        assert!(is_headphones("Galaxy Buds2 Pro"));
        assert!(is_headphones("Headset Earphone (HyperX Cloud)"));
        assert!(!is_headphones("Speakers (Realtek(R) Audio)"));
        assert!(!is_headphones(
            "DELL S2721DGF (NVIDIA High Definition Audio)"
        ));
    }

    #[test]
    fn listing_outputs_changes_nothing() {
        use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
        // SAFETY: initialising COM on this test's own thread.
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let Ok(first) = list() else { return };
        assert!(first.iter().filter(|device| device.current).count() <= 1);
        assert_eq!(list().expect("list"), first);
    }
}
