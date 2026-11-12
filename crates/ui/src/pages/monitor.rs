// SPDX-License-Identifier: GPL-3.0-or-later
//! The Monitor page: the same cards and lists as the island's System tab,
//! so the readings are there with the island turned off.

use crate::island::system::{CardView, RowView};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct MonitorView {
    /// Started, but nothing read yet.
    pub reading: bool,
    pub cards: Vec<CardView>,
    pub drives: Vec<RowView>,
    pub chips: Vec<RowView>,
    /// USB and Bluetooth devices; empty when Connected devices is off.
    pub devices: Vec<RowView>,
}
