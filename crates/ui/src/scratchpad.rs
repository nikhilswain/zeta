// SPDX-License-Identifier: GPL-3.0-or-later
//! The Scratchpad page's choices for clearing old notes.

/// How long before old notes are cleared, in days; 0 keeps them.
pub const RETENTION_DAYS: [u32; 3] = [0, 30, 90];
