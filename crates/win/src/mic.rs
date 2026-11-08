// SPDX-License-Identifier: GPL-3.0-or-later
//! Microphones: mute every one at once, and the default one's level.
//!
//! Zeta remembers which mics it muted (its "claims") so unmuting gives back
//! only those and leaves a mic the user muted alone. A mic plugged in while
//! muted is muted too; a claimed mic that was away is unmuted when it comes
//! back. Owned by one thread; COM must be initialised there.

use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{
    DEVICE_STATE_ACTIVE, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, eCapture, eConsole,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree};
use windows::core::{GUID, PWSTR};

use crate::volume::Level;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Input {
    pub id: String,
    pub muted: bool,
}

/// What to change so the mics agree with `muting`: (id, mute) pairs. Updates
/// `claims` to the mics Zeta holds muted.
pub fn plan(muting: bool, inputs: &[Input], claims: &mut Vec<String>) -> Vec<(String, bool)> {
    let mut changes = Vec::new();
    if muting {
        for input in inputs {
            if !input.muted {
                changes.push((input.id.clone(), true));
                if !claims.contains(&input.id) {
                    claims.push(input.id.clone());
                }
            }
        }
    } else {
        for input in inputs {
            if claims.contains(&input.id) {
                if input.muted {
                    changes.push((input.id.clone(), false));
                }
                claims.retain(|id| *id != input.id);
            }
        }
    }
    changes
}

/// Unmuting with no record of what Zeta muted: everything comes back, since
/// a mic stuck muted is the worse mistake.
pub fn release_all(inputs: &[Input]) -> Vec<(String, bool)> {
    inputs
        .iter()
        .filter(|input| input.muted)
        .map(|input| (input.id.clone(), false))
        .collect()
}

fn devices() -> windows::core::Result<Vec<(String, IMMDevice)>> {
    // SAFETY: plain COM calls on interfaces this thread created; the id
    // string is copied, then freed with the allocator that made it.
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let collection = enumerator.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE)?;
        let mut found = Vec::new();
        for i in 0..collection.GetCount()? {
            let device = collection.Item(i)?;
            let raw: PWSTR = device.GetId()?;
            let id = raw.to_string().unwrap_or_default();
            CoTaskMemFree(Some(raw.0 as *const _));
            found.push((id, device));
        }
        Ok(found)
    }
}

fn endpoint(device: &IMMDevice) -> windows::core::Result<IAudioEndpointVolume> {
    // SAFETY: as above.
    unsafe { device.Activate(CLSCTX_ALL, None) }
}

/// Every connected mic and whether it is muted.
pub fn inputs() -> windows::core::Result<Vec<Input>> {
    let mut found = Vec::new();
    for (id, device) in devices()? {
        // SAFETY: as above.
        let muted = endpoint(&device).and_then(|v| unsafe { v.GetMute() });
        if let Ok(muted) = muted {
            found.push(Input {
                id,
                muted: muted.as_bool(),
            });
        }
    }
    Ok(found)
}

/// Apply `changes`; false when a mic did not take it (checked by reading
/// it back, as some drivers say yes and do nothing).
pub fn apply(changes: &[(String, bool)]) -> windows::core::Result<bool> {
    if changes.is_empty() {
        return Ok(true);
    }
    let mut all = true;
    for (id, device) in devices()? {
        let Some((_, mute)) = changes.iter().find(|(wanted, _)| *wanted == id) else {
            continue;
        };
        let Ok(volume) = endpoint(&device) else {
            all = false;
            continue;
        };
        // SAFETY: as above.
        let took = unsafe {
            volume.SetMute(*mute, &GUID::zeroed()).is_ok()
                && volume.GetMute().is_ok_and(|now| now.as_bool() == *mute)
        };
        all &= took;
    }
    Ok(all)
}

/// The default mic's level, as Windows' sound settings show it.
pub fn level() -> windows::core::Result<Level> {
    let volume = default_endpoint()?;
    // SAFETY: as above.
    unsafe {
        Ok(Level {
            volume: volume.GetMasterVolumeLevelScalar()?,
            muted: volume.GetMute()?.as_bool(),
        })
    }
}

pub fn set_level(level: f32) -> windows::core::Result<()> {
    if !level.is_finite() {
        return Ok(());
    }
    let volume = default_endpoint()?;
    // SAFETY: as above.
    unsafe { volume.SetMasterVolumeLevelScalar(level.clamp(0.0, 1.0), &GUID::zeroed()) }
}

/// Mute only the default mic, for the mixer when mic mute is not installed.
pub fn set_default_muted(muted: bool) -> windows::core::Result<()> {
    let volume = default_endpoint()?;
    // SAFETY: as above.
    unsafe { volume.SetMute(muted, &GUID::zeroed()) }
}

fn default_endpoint() -> windows::core::Result<IAudioEndpointVolume> {
    // SAFETY: as above.
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        endpoint(&enumerator.GetDefaultAudioEndpoint(eCapture, eConsole)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mic(id: &str, muted: bool) -> Input {
        Input {
            id: id.into(),
            muted,
        }
    }

    #[test]
    fn only_the_mics_zeta_muted_come_back() {
        let mut claims = Vec::new();
        // The headset was already muted by hand.
        let before = [mic("desk", false), mic("headset", true)];
        assert_eq!(
            plan(true, &before, &mut claims),
            [("desk".to_string(), true)]
        );
        assert_eq!(claims, ["desk"]);
        let after = [mic("desk", true), mic("headset", true)];
        assert_eq!(
            plan(false, &after, &mut claims),
            [("desk".to_string(), false)]
        );
        assert!(claims.is_empty());
    }

    #[test]
    fn mics_that_come_and_go_while_muted_are_looked_after() {
        let mut claims = Vec::new();
        plan(true, &[mic("desk", false)], &mut claims);
        // A webcam mic plugged in while muted is muted as well.
        let plugged = [mic("desk", true), mic("webcam", false)];
        assert_eq!(
            plan(true, &plugged, &mut claims),
            [("webcam".to_string(), true)]
        );
        // Unmuted while the webcam is away: its claim waits for it.
        assert_eq!(
            plan(false, &[mic("desk", true)], &mut claims),
            [("desk".to_string(), false)]
        );
        assert_eq!(claims, ["webcam"]);
        assert_eq!(
            plan(false, &[mic("webcam", true)], &mut claims),
            [("webcam".to_string(), false)]
        );
        assert!(claims.is_empty());
    }

    #[test]
    fn with_no_record_everything_is_unmuted() {
        assert_eq!(
            release_all(&[mic("a", true), mic("b", false)]),
            [("a".to_string(), false)]
        );
    }

    /// Read-only: lists the mics and changes nothing.
    #[test]
    fn mics_can_be_listed() {
        use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
        // SAFETY: this test thread's own apartment.
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if let Ok(found) = inputs() {
            assert!(found.iter().all(|input| !input.id.is_empty()));
        }
    }
}
