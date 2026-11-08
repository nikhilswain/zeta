// SPDX-License-Identifier: GPL-3.0-or-later
//! Short sounds from the user's own Windows sound scheme.

use windows::Win32::Foundation::HMODULE;
use windows::Win32::Media::Audio::{PlaySoundW, SND_ALIAS, SND_ASYNC, SND_NODEFAULT};
use windows::core::w;

/// The alarm from the user's sound scheme, once; the plain notification
/// sound when the scheme has no alarm. Returns at once.
pub fn alarm() {
    // SAFETY: static names; SND_ASYNC copies nothing we own.
    unsafe {
        let played = PlaySoundW(
            w!("Notification.Looping.Alarm"),
            HMODULE::default(),
            SND_ALIAS | SND_ASYNC | SND_NODEFAULT,
        );
        if !played.as_bool() {
            let _ = PlaySoundW(
                w!("Notification.Default"),
                HMODULE::default(),
                SND_ALIAS | SND_ASYNC,
            );
        }
    }
}
