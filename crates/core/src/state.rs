use std::collections::HashSet;

use crate::config::AppConfig;
use crate::groups::{FenceGroup, GroupVisibility, GroupsFile};
use crate::monitors::{GroupGeometry, MonitorsFile};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum LayerShellCapability {
    Supported,
    UnsupportedGnomeFallback,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConnectedMonitor {
    pub id: String,
    pub width: u32,
    pub height: u32,
    pub is_active: bool,
    pub is_primary: bool,
}

pub const ROLL_UP_TITLEBAR_HEIGHT: u32 = 42;
pub const MIN_FENCE_WIDTH: u32 = 220;
pub const MIN_FENCE_HEIGHT: u32 = 140;
pub const MAX_FENCE_DIM: u32 = 16_384;
pub const FENCE_GRID_SNAP: i32 = 10;
pub const MAX_DESKTOP_PAGES: u32 = 9;

/// Snap an integer pixel coordinate or size to the nearest multiple of `step`.
pub fn snap_to_grid(val: i32, step: i32) -> i32 {
    if step <= 1 {
        return val;
    }
    let q = ((val as f64) / (step as f64)).round() as i64;
    q.saturating_mul(step as i64)
        .clamp(i32::MIN as i64, i32::MAX as i64) as i32
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NormalFenceSurface {
    pub group_id: String,
    pub monitor_id: String,
    pub geometry: GroupGeometry,
}

impl NormalFenceSurface {
    /// Visible window height taking Roll-up state into account while preserving full `geometry.height`.
    pub fn effective_height(&self) -> u32 {
        if self.geometry.rolled_up {
            ROLL_UP_TITLEBAR_HEIGHT
        } else {
            self.geometry.height
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OverlayKind {
    Peek {
        group_ids: Vec<String>,
        focused_group_id: Option<String>,
    },
    HiddenGroup {
        group_id: String,
    },
    HiddenAll {
        group_ids: Vec<String>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OverlayBoardPlan {
    pub monitor_id: String,
    pub kind: OverlayKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SurfacePlan {
    pub normal_surfaces: Vec<NormalFenceSurface>,
    pub overlay_board: Option<OverlayBoardPlan>,
    pub desktop_pinning_degraded: bool,
    pub active_page: u32,
    pub page_count: u32,
}

#[derive(Clone, Debug)]
pub enum StateEvent {
    TogglePeek,
    ToggleHiddenAll,
    ToggleGroup(String),
    ToggleDesktop,
    NextPage,
    PrevPage,
    SwitchPage(u32),
    MoveGroupToPage {
        group_id: String,
        page: u32,
    },
    ToggleRollUp { group_id: String },
    UpdateGeometry {
        group_id: String,
        x: i32,
        y: i32,
        width: u32,
        height: u32,
    },
    DismissOverlay,
    ItemLaunched { group_id: String },
    MonitorsChanged(Vec<ConnectedMonitor>),
    LayerShellDegraded,
    ConfigReloaded {
        config: AppConfig,
        groups: GroupsFile,
        monitors: MonitorsFile,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum ActiveOverlay {
    None,
    Peek { focused_group_id: Option<String> },
    HiddenGroup { group_id: String },
    HiddenAll,
}

/// Deterministic, UI-independent state machine computing exact mapped surfaces.
pub struct DesktopStateMachine {
    config: AppConfig,
    groups: GroupsFile,
    monitors: MonitorsFile,
    connected_monitors: Vec<ConnectedMonitor>,
    capability: LayerShellCapability,
    desktop_hidden: bool,
    active_page: u32,
    active_overlay: ActiveOverlay,
}

impl DesktopStateMachine {
    pub fn new(
        config: AppConfig,
        groups: GroupsFile,
        monitors: MonitorsFile,
        connected_monitors: Vec<ConnectedMonitor>,
        capability: LayerShellCapability,
    ) -> Self {
        Self {
            config,
            groups,
            monitors,
            connected_monitors,
            capability,
            desktop_hidden: false,
            active_page: 0,
            active_overlay: ActiveOverlay::None,
        }
    }

    pub fn page_count(&self) -> u32 {
        let normal_ids: HashSet<&str> = self
            .groups
            .groups
            .iter()
            .filter(|g| g.visibility == GroupVisibility::Normal)
            .map(|g| g.id.as_str())
            .collect();
        let max_used_page = self
            .monitors
            .monitors
            .values()
            .flat_map(|m| m.iter())
            .filter(|(gid, _)| normal_ids.contains(gid.as_str()))
            .map(|(_, g)| g.page.min(MAX_DESKTOP_PAGES - 1))
            .max()
            .unwrap_or(0);
        self.config
            .page_count
            .max(max_used_page.saturating_add(1))
            .clamp(1, MAX_DESKTOP_PAGES)
    }

    pub fn active_page(&self) -> u32 {
        self.active_page.min(self.page_count().saturating_sub(1))
    }

    pub fn config(&self) -> &AppConfig {
        &self.config
    }

    pub fn groups(&self) -> &GroupsFile {
        &self.groups
    }

    pub fn monitors(&self) -> &MonitorsFile {
        &self.monitors
    }

    pub fn connected_monitors(&self) -> &[ConnectedMonitor] {
        &self.connected_monitors
    }

    pub fn apply(&mut self, event: StateEvent) -> SurfacePlan {
        match event {
            StateEvent::TogglePeek => {
                self.active_overlay = match self.active_overlay {
                    ActiveOverlay::Peek { .. } => ActiveOverlay::None,
                    _ => ActiveOverlay::Peek {
                        focused_group_id: None,
                    },
                };
            }
            StateEvent::ToggleHiddenAll => {
                self.active_overlay = match self.active_overlay {
                    ActiveOverlay::HiddenAll => ActiveOverlay::None,
                    _ => ActiveOverlay::HiddenAll,
                };
            }
            StateEvent::ToggleGroup(group_id) => {
                if let Some(group) = self.find_group(&group_id) {
                    match group.visibility {
                        GroupVisibility::Hidden => {
                            let same = matches!(
                                &self.active_overlay,
                                ActiveOverlay::HiddenGroup { group_id: cur } if cur == &group_id
                            );
                            self.active_overlay = if same {
                                ActiveOverlay::None
                            } else {
                                ActiveOverlay::HiddenGroup { group_id }
                            };
                        }
                        GroupVisibility::Normal => {
                            let same = matches!(
                                &self.active_overlay,
                                ActiveOverlay::Peek { focused_group_id: Some(cur) } if cur == &group_id
                            );
                            self.active_overlay = if same {
                                ActiveOverlay::None
                            } else {
                                ActiveOverlay::Peek {
                                    focused_group_id: Some(group_id),
                                }
                            };
                        }
                    }
                }
            }
            StateEvent::ToggleDesktop => {
                self.desktop_hidden = !self.desktop_hidden;
            }
            StateEvent::NextPage => {
                let count = self.page_count();
                self.active_page = (self.active_page() + 1) % count;
            }
            StateEvent::PrevPage => {
                let count = self.page_count();
                self.active_page = (self.active_page() + count - 1) % count;
            }
            StateEvent::SwitchPage(page) => {
                self.active_page = page.min(self.page_count().saturating_sub(1));
            }
            StateEvent::MoveGroupToPage { group_id, page } => {
                let is_normal = self
                    .find_group(&group_id)
                    .is_some_and(|g| g.visibility == GroupVisibility::Normal);
                if is_normal {
                    let target_page = page.min(MAX_DESKTOP_PAGES - 1);
                    let connected_ids: HashSet<String> = self
                        .connected_monitors
                        .iter()
                        .map(|m| m.id.clone())
                        .collect();
                    let target_monitor = self
                        .monitors
                        .monitors
                        .iter()
                        .find(|(mid, map)| {
                            connected_ids.contains(*mid) && map.contains_key(&group_id)
                        })
                        .or_else(|| {
                            self.monitors
                                .monitors
                                .iter()
                                .find(|(_, map)| map.contains_key(&group_id))
                        })
                        .map(|(mid, _)| mid.clone());

                    if let Some(mid) = target_monitor {
                        if let Some(geom) = self
                            .monitors
                            .monitors
                            .get_mut(&mid)
                            .and_then(|map| map.get_mut(&group_id))
                        {
                            geom.page = target_page;
                        }
                    } else {
                        let fallback_surfaces = self.compute_all_normal_surfaces();
                        for surface in fallback_surfaces {
                            let entry =
                                self.monitors.monitors.entry(surface.monitor_id).or_default();
                            let mut geom = surface.geometry;
                            if surface.group_id == group_id {
                                geom.page = target_page;
                            }
                            entry.entry(surface.group_id).or_insert(geom);
                        }
                    }
                }
            }
            StateEvent::ToggleRollUp { group_id } => {
                let is_normal = self
                    .find_group(&group_id)
                    .is_some_and(|g| g.visibility == GroupVisibility::Normal);
                if is_normal {
                    let connected_ids: HashSet<String> = self
                        .connected_monitors
                        .iter()
                        .map(|m| m.id.clone())
                        .collect();
                    let target_monitor = self
                        .monitors
                        .monitors
                        .iter()
                        .find(|(mid, map)| {
                            connected_ids.contains(*mid) && map.contains_key(&group_id)
                        })
                        .or_else(|| {
                            self.monitors
                                .monitors
                                .iter()
                                .find(|(_, map)| map.contains_key(&group_id))
                        })
                        .map(|(mid, _)| mid.clone());

                    if let Some(mid) = target_monitor {
                        if let Some(geom) = self
                            .monitors
                            .monitors
                            .get_mut(&mid)
                            .and_then(|map| map.get_mut(&group_id))
                        {
                            geom.rolled_up = !geom.rolled_up;
                        }
                    } else {
                        // Materialize all currently unplaced Normal fallback surfaces together so
                        // rolling up one unplaced fence never shifts unplaced siblings to x=48.
                        let fallback_surfaces = self.compute_all_normal_surfaces();
                        for surface in fallback_surfaces {
                            let entry = self.monitors.monitors.entry(surface.monitor_id).or_default();
                            let mut geom = surface.geometry;
                            if surface.group_id == group_id {
                                geom.rolled_up = !geom.rolled_up;
                            }
                            entry.entry(surface.group_id).or_insert(geom);
                        }
                    }
                }
            }
            StateEvent::UpdateGeometry {
                group_id,
                x,
                y,
                width,
                height,
            } => {
                let is_normal = self
                    .find_group(&group_id)
                    .is_some_and(|g| g.visibility == GroupVisibility::Normal);
                if is_normal {
                    let snapped_x = snap_to_grid(x, FENCE_GRID_SNAP);
                    let snapped_y = snap_to_grid(y, FENCE_GRID_SNAP);
                    let snapped_w = snap_to_grid(width.min(MAX_FENCE_DIM) as i32, FENCE_GRID_SNAP)
                        .clamp(MIN_FENCE_WIDTH as i32, MAX_FENCE_DIM as i32)
                        as u32;
                    let snapped_h = snap_to_grid(height.min(MAX_FENCE_DIM) as i32, FENCE_GRID_SNAP)
                        .clamp(MIN_FENCE_HEIGHT as i32, MAX_FENCE_DIM as i32)
                        as u32;

                    let connected_ids: HashSet<String> = self
                        .connected_monitors
                        .iter()
                        .map(|m| m.id.clone())
                        .collect();
                    let target_monitor = self
                        .monitors
                        .monitors
                        .iter()
                        .find(|(mid, map)| {
                            connected_ids.contains(*mid) && map.contains_key(&group_id)
                        })
                        .or_else(|| {
                            self.monitors
                                .monitors
                                .iter()
                                .find(|(_, map)| map.contains_key(&group_id))
                        })
                        .map(|(mid, _)| mid.clone());

                    if let Some(mid) = target_monitor {
                        if let Some(geom) = self
                            .monitors
                            .monitors
                            .get_mut(&mid)
                            .and_then(|map| map.get_mut(&group_id))
                        {
                            geom.x = snapped_x;
                            geom.y = snapped_y;
                            geom.width = snapped_w;
                            geom.height = snapped_h;
                        }
                    } else {
                        let fallback_surfaces = self.compute_all_normal_surfaces();
                        for surface in fallback_surfaces {
                            let entry =
                                self.monitors.monitors.entry(surface.monitor_id).or_default();
                            let mut geom = surface.geometry;
                            if surface.group_id == group_id {
                                geom.x = snapped_x;
                                geom.y = snapped_y;
                                geom.width = snapped_w;
                                geom.height = snapped_h;
                            }
                            entry.entry(surface.group_id).or_insert(geom);
                        }
                    }
                }
            }
            StateEvent::DismissOverlay => {
                self.active_overlay = ActiveOverlay::None;
            }
            StateEvent::ItemLaunched { group_id } => {
                let should_dismiss = match &self.active_overlay {
                    ActiveOverlay::None => false,
                    ActiveOverlay::Peek { .. } => self
                        .find_group(&group_id)
                        .and_then(|g| g.dismiss_on_launch)
                        .unwrap_or(self.config.peek_dismiss_on_launch),
                    ActiveOverlay::HiddenGroup { .. } | ActiveOverlay::HiddenAll => self
                        .find_group(&group_id)
                        .and_then(|g| g.dismiss_on_launch)
                        .unwrap_or(self.config.hidden_dismiss_on_launch),
                };
                if should_dismiss {
                    self.active_overlay = ActiveOverlay::None;
                }
            }
            StateEvent::MonitorsChanged(connected) => {
                self.connected_monitors = connected;
            }
            StateEvent::LayerShellDegraded => {
                self.capability = LayerShellCapability::UnsupportedGnomeFallback;
            }
            StateEvent::ConfigReloaded {
                config,
                groups,
                monitors,
            } => {
                self.config = config;
                self.groups = groups;
                self.monitors = monitors;
                self.active_page = self.active_page.min(self.page_count().saturating_sub(1));
                match &mut self.active_overlay {
                    ActiveOverlay::HiddenGroup { group_id } => {
                        let still_hidden = self
                            .groups
                            .groups
                            .iter()
                            .any(|g| &g.id == group_id && g.visibility == GroupVisibility::Hidden);
                        if !still_hidden {
                            self.active_overlay = ActiveOverlay::None;
                        }
                    }
                    ActiveOverlay::Peek { focused_group_id } => {
                        if let Some(ref fid) = *focused_group_id {
                            let still_normal = self
                                .groups
                                .groups
                                .iter()
                                .any(|g| &g.id == fid && g.visibility == GroupVisibility::Normal);
                            if !still_normal {
                                *focused_group_id = None;
                            }
                        }
                    }
                    ActiveOverlay::None | ActiveOverlay::HiddenAll => {}
                }
            }
        }
        self.plan()
    }

    pub fn plan(&self) -> SurfacePlan {
        let degraded = self.capability == LayerShellCapability::UnsupportedGnomeFallback;
        let normal_surfaces = if degraded || self.desktop_hidden {
            Vec::new()
        } else {
            self.compute_normal_surfaces()
        };
        let overlay_board = self.compute_overlay_board();

        SurfacePlan {
            normal_surfaces,
            overlay_board,
            desktop_pinning_degraded: degraded,
            active_page: self.active_page(),
            page_count: self.page_count(),
        }
    }

    fn find_group(&self, id: &str) -> Option<&FenceGroup> {
        self.groups.groups.iter().find(|g| g.id == id)
    }

    fn active_monitor_id(&self) -> Option<String> {
        self.connected_monitors
            .iter()
            .find(|m| m.is_active)
            .or_else(|| self.connected_monitors.iter().find(|m| m.is_primary))
            .or_else(|| self.connected_monitors.first())
            .map(|m| m.id.clone())
    }

    fn primary_monitor_id(&self) -> Option<String> {
        self.connected_monitors
            .iter()
            .find(|m| m.is_primary)
            .or_else(|| self.connected_monitors.first())
            .map(|m| m.id.clone())
    }

    fn compute_normal_surfaces(&self) -> Vec<NormalFenceSurface> {
        let current_page = self.active_page();
        self.compute_all_normal_surfaces()
            .into_iter()
            .filter(|s| s.geometry.page.min(MAX_DESKTOP_PAGES - 1) == current_page)
            .collect()
    }

    fn compute_all_normal_surfaces(&self) -> Vec<NormalFenceSurface> {
        let connected_ids: HashSet<&str> = self
            .connected_monitors
            .iter()
            .map(|m| m.id.as_str())
            .collect();
        let primary = self.primary_monitor_id();

        let mut surfaces = Vec::new();
        let mut fallback_idx = 0i32;

        for group in &self.groups.groups {
            // Privacy invariant: Hidden groups are NEVER placed on the desktop layer.
            if group.visibility != GroupVisibility::Normal {
                continue;
            }

            let mut placed_on_connected = false;
            let mut has_saved_geometry_anywhere = false;

            for (monitor_id, map) in &self.monitors.monitors {
                if let Some(geom) = map.get(&group.id) {
                    has_saved_geometry_anywhere = true;
                    if connected_ids.contains(monitor_id.as_str()) {
                        surfaces.push(NormalFenceSurface {
                            group_id: group.id.clone(),
                            monitor_id: monitor_id.clone(),
                            geometry: geom.clone(),
                        });
                        placed_on_connected = true;
                        break;
                    }
                }
            }

            // New normal group with no saved monitor yet gets default placement on primary monitor page 0.
            if !placed_on_connected && !has_saved_geometry_anywhere {
                if let Some(ref primary_id) = primary {
                    surfaces.push(NormalFenceSurface {
                        group_id: group.id.clone(),
                        monitor_id: primary_id.clone(),
                        geometry: GroupGeometry {
                            x: 48 + fallback_idx * 360,
                            y: 48,
                            width: 340,
                            height: 280,
                            rolled_up: false,
                            z_order: fallback_idx,
                            page: 0,
                        },
                    });
                    fallback_idx += 1;
                }
            }
        }

        surfaces
    }

    fn compute_overlay_board(&self) -> Option<OverlayBoardPlan> {
        let monitor_id = self.active_monitor_id()?;
        match &self.active_overlay {
            ActiveOverlay::None => None,
            ActiveOverlay::Peek { focused_group_id } => {
                // Privacy invariant: Peek NEVER includes Hidden groups.
                let group_ids: Vec<String> = self
                    .groups
                    .groups
                    .iter()
                    .filter(|g| g.visibility == GroupVisibility::Normal)
                    .map(|g| g.id.clone())
                    .collect();
                Some(OverlayBoardPlan {
                    monitor_id,
                    kind: OverlayKind::Peek {
                        group_ids,
                        focused_group_id: focused_group_id.clone(),
                    },
                })
            }
            ActiveOverlay::HiddenGroup { group_id } => {
                let exists = self
                    .find_group(group_id)
                    .is_some_and(|g| g.visibility == GroupVisibility::Hidden);
                if exists {
                    Some(OverlayBoardPlan {
                        monitor_id,
                        kind: OverlayKind::HiddenGroup {
                            group_id: group_id.clone(),
                        },
                    })
                } else {
                    None
                }
            }
            ActiveOverlay::HiddenAll => {
                let group_ids: Vec<String> = self
                    .groups
                    .groups
                    .iter()
                    .filter(|g| g.visibility == GroupVisibility::Hidden)
                    .map(|g| g.id.clone())
                    .collect();
                Some(OverlayBoardPlan {
                    monitor_id,
                    kind: OverlayKind::HiddenAll { group_ids },
                })
            }
        }
    }
}
