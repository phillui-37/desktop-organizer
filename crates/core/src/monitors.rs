use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Saved screen geometry for a single Normal desktop fence on a specific monitor.
/// Multi-page pagination is intentionally omitted from v1.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupGeometry {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    #[serde(default)]
    pub rolled_up: bool,
    #[serde(default)]
    pub z_order: i32,
}

/// Per-device monitor layout map: `monitor_id -> (group_id -> GroupGeometry)`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MonitorsFile {
    pub monitors: BTreeMap<String, BTreeMap<String, GroupGeometry>>,
}
