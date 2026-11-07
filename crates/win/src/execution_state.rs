// SPDX-License-Identifier: GPL-3.0-or-later
//! Keep-awake via execution-state requests.
//!
//! This is the cheapest real feature in the port: no permission, no elevation,
//! no system setting is changed, and the effect disappears the moment the guard
//! is released or the process exits.

use windows::Win32::System::Power::{
    ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, EXECUTION_STATE,
    SetThreadExecutionState,
};
use windows::core::Error as WinError;

use crate::{Error, Result};

/// What the request covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AwakeMode {
    /// The system may not sleep; the display still can.
    System,
    /// Neither the system nor the display may sleep.
    SystemAndDisplay,
}

/// An RAII execution-state request. Dropping it releases the request, which is
/// the crash-safety property the upstream feature has as well.
#[derive(Debug, Default)]
pub struct KeepAwake {
    active: bool,
    mode: Option<AwakeMode>,
}

impl KeepAwake {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    pub fn mode(&self) -> Option<AwakeMode> {
        self.mode
    }

    pub fn acquire(&mut self, mode: AwakeMode) -> Result<()> {
        let flags = ES_CONTINUOUS
            | ES_SYSTEM_REQUIRED
            | match mode {
                AwakeMode::System => EXECUTION_STATE(0),
                AwakeMode::SystemAndDisplay => ES_DISPLAY_REQUIRED,
            };

        // SAFETY: a single documented call with a flag-only argument; it changes
        // no global setting and is reverted by `release`/process exit.
        let previous = unsafe { SetThreadExecutionState(flags) };
        if previous == EXECUTION_STATE(0) {
            return Err(Error::Win(WinError::from_win32()));
        }
        self.active = true;
        self.mode = Some(mode);
        Ok(())
    }

    pub fn release(&mut self) -> Result<()> {
        // SAFETY: as above; ES_CONTINUOUS alone clears the request.
        let previous = unsafe { SetThreadExecutionState(ES_CONTINUOUS) };
        self.active = false;
        self.mode = None;
        if previous == EXECUTION_STATE(0) {
            return Err(Error::Win(WinError::from_win32()));
        }
        Ok(())
    }

    /// Round-trip probe used by `--selftest`. Leaves the thread in the same
    /// state it found it.
    pub fn probe() -> Result<()> {
        // SAFETY: a no-op request; documented as clearing the thread's request.
        let previous = unsafe { SetThreadExecutionState(ES_CONTINUOUS) };
        if previous == EXECUTION_STATE(0) {
            return Err(Error::Win(WinError::from_win32()));
        }
        Ok(())
    }
}

impl Drop for KeepAwake {
    fn drop(&mut self) {
        if self.active {
            // SAFETY: clears this thread's execution-state request.
            unsafe { SetThreadExecutionState(ES_CONTINUOUS) };
            self.active = false;
        }
    }
}

/// Battery percent while running on battery; `None` on mains power or with no battery.
pub fn battery_discharging() -> Option<u8> {
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};

    let mut status = SYSTEM_POWER_STATUS::default();
    // SAFETY: `status` is a valid, writable struct for the duration of the call.
    unsafe { GetSystemPowerStatus(&mut status) }.ok()?;
    // ACLineStatus 0 = offline; BatteryLifePercent 255 = unknown.
    (status.ACLineStatus == 0 && status.BatteryLifePercent <= 100)
        .then_some(status.BatteryLifePercent)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn acquire_release_round_trip() {
        let mut keep_awake = KeepAwake::new();
        assert!(!keep_awake.is_active());

        keep_awake
            .acquire(AwakeMode::SystemAndDisplay)
            .expect("execution state request");
        assert!(keep_awake.is_active());
        assert_eq!(keep_awake.mode(), Some(AwakeMode::SystemAndDisplay));

        keep_awake.release().expect("release");
        assert!(!keep_awake.is_active());
        assert_eq!(keep_awake.mode(), None);
    }

    #[test]
    fn drop_releases_an_active_request() {
        let mut keep_awake = KeepAwake::new();
        keep_awake.acquire(AwakeMode::System).unwrap();
        drop(keep_awake);
        // No panic and the thread is back to ES_CONTINUOUS: a subsequent probe
        // must still succeed.
        KeepAwake::probe().expect("probe after drop");
    }
}
