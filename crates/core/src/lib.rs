// SPDX-License-Identifier: GPL-3.0-or-later
//! Platform-neutral spine: feature identity, groups, permissions and the
//! availability layer.
//!
//! Nothing in this crate touches an OS API. It compiles and tests on any host,
//! which is what makes it the safe place to start a port.

#![forbid(unsafe_code)]
#![allow(clippy::upper_case_acronyms)]

mod availability;
mod feature;
mod group;
mod permission;

pub use availability::{Availability, Preset};
pub use feature::{COUNT, Feature};
pub use group::FeatureGroup;
pub use permission::Permission;

/// Everything the catalog knows about one feature, joined for display code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FeatureInfo {
    pub feature: Feature,
    pub id: &'static str,
    pub group: FeatureGroup,
}

pub fn catalog() -> impl Iterator<Item = FeatureInfo> {
    Feature::ALL.into_iter().map(|feature| FeatureInfo {
        feature,
        id: feature.id(),
        group: feature.group(),
    })
}
