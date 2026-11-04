// SPDX-License-Identifier: GPL-3.0-or-later
//! Pure window-layout geometry, ported 1:1 from
//! `Services/WindowLayout/WindowLayoutSupport.swift`.
//!
//! Coordinates are **bottom-left origin** (the CoreGraphics convention the
//! upstream code uses) so the upstream expectations can be copied into the
//! tests verbatim. The Win32 adapter flips once:
//! `top_down_y = work_area_height - (y + h)`.
//!
//! Nothing here touches an OS; this crate is the behaviour and the tests are
//! the oracle.

#![forbid(unsafe_code)]

mod action;
mod display;
mod geometry;
mod rect;
mod repeat;

pub use action::{Capability, LayoutAction};
pub use display::{
    Direction, FRAME_TOLERANCE, adjacent_display_index, neighbour_index, rect_for_display,
};
pub use geometry::{Margin, Options, anchored, rect, screen_gap_frame};
pub use rect::Rect;
pub use repeat::{display_crossing, effective_action, side_cycle_action};
