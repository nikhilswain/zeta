// SPDX-License-Identifier: GPL-3.0-or-later
//! Zeta's views (Slint) and the OS-neutral models behind them.

slint::include_modules!();

pub use slint;

pub mod color;
#[cfg(test)]
mod esc_tests;
pub mod features;
pub mod flyout;
pub mod home;
pub mod island;
pub mod launcher;
pub mod nav;
pub mod notes;
pub mod pages;
pub mod scratchpad;
pub mod search;
pub mod shortcut;
pub mod status;
pub mod updates;
pub mod window;
