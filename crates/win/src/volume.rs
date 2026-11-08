// SPDX-License-Identifier: GPL-3.0-or-later
//! The system output's volume and mute, as the taskbar's volume slider sets
//! them. Owned by one thread; COM must be initialised there.

use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{IMMDeviceEnumerator, MMDeviceEnumerator, eMultimedia, eRender};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::core::GUID;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Level {
    /// 0..1, as the volume slider shows it.
    pub volume: f32,
    pub muted: bool,
}

/// The default output's volume control. Reopen it now and then: the default
/// output changes when headphones come and go.
pub struct Output(IAudioEndpointVolume);

impl Output {
    pub fn open() -> windows::core::Result<Output> {
        // SAFETY: plain COM calls on interfaces this thread created.
        unsafe {
            let devices: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let device = devices.GetDefaultAudioEndpoint(eRender, eMultimedia)?;
            Ok(Output(device.Activate(CLSCTX_ALL, None)?))
        }
    }

    pub fn level(&self) -> windows::core::Result<Level> {
        // SAFETY: as above.
        unsafe {
            Ok(Level {
                volume: self.0.GetMasterVolumeLevelScalar()?,
                muted: self.0.GetMute()?.as_bool(),
            })
        }
    }

    pub fn set_volume(&self, volume: f32) -> windows::core::Result<()> {
        let volume = clamp(volume);
        // SAFETY: as above.
        unsafe {
            self.0.SetMasterVolumeLevelScalar(volume, &GUID::zeroed())?;
            // Raising the volume of a muted output means "let me hear it",
            // as the taskbar slider does.
            if volume > 0.0 && self.0.GetMute()?.as_bool() {
                self.0.SetMute(false, &GUID::zeroed())?;
            }
        }
        Ok(())
    }

    pub fn set_muted(&self, muted: bool) -> windows::core::Result<()> {
        // SAFETY: as above.
        unsafe { self.0.SetMute(muted, &GUID::zeroed()) }
    }
}

fn clamp(volume: f32) -> f32 {
    if volume.is_finite() {
        volume.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// The volume after `notches` turns of the mouse wheel (up is positive), in
/// the taskbar slider's steps of 2.
pub fn wheel(volume: f32, notches: f32) -> f32 {
    let steps = (clamp(volume) * 50.0).round() + notches.round();
    clamp(steps / 50.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wheel_moves_in_steps_of_two_and_stops_at_the_ends() {
        assert!((wheel(0.5, 1.0) - 0.52).abs() < 1e-6);
        assert!((wheel(0.5, -3.0) - 0.44).abs() < 1e-6);
        assert!((wheel(0.511, 0.0) - 0.52).abs() < 1e-6, "snaps to a step");
        assert_eq!(wheel(0.99, 4.0), 1.0);
        assert_eq!(wheel(0.01, -4.0), 0.0);
        assert_eq!(wheel(f32::NAN, 1.0), 0.02);
    }

    #[test]
    fn reading_the_volume_changes_nothing() {
        use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
        // SAFETY: initialising COM on this test's own thread.
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        // A machine without an output device has nothing to read.
        let Ok(output) = Output::open() else { return };
        let first = output.level().expect("level");
        assert!((0.0..=1.0).contains(&first.volume));
        assert_eq!(output.level().expect("level"), first);
    }
}
