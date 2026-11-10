// SPDX-License-Identifier: GPL-3.0-or-later
//! The island's Workspace as plain data: notes in several pads, tasks with
//! due times, and calendar events. No OS calls; the caller passes the time
//! and the local UTC offset, and owns where the files live.

pub mod calendar;
pub mod clock;
pub mod drops;
pub mod links;
pub mod markdown;
pub mod notes;
pub mod search;
pub mod store;
pub mod tasks;
pub mod when;
