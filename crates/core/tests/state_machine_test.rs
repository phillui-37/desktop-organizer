use std::collections::BTreeMap;

use desktop_organizer_core::config::AppConfig;
use desktop_organizer_core::groups::{FenceGroup, GroupVisibility, GroupsFile};
use desktop_organizer_core::monitors::{GroupGeometry, MonitorsFile};
use desktop_organizer_core::state::{
    ConnectedMonitor, DesktopStateMachine, LayerShellCapability, OverlayKind, StateEvent,
};

fn group(id: &str, visibility: GroupVisibility, dismiss_on_launch: Option<bool>) -> FenceGroup {
    FenceGroup {
        id: id.into(),
        title: id.to_uppercase(),
        visibility,
        hotkey: None,
        dismiss_on_launch,
        theme_override: None,
        items: vec![],
    }
}

fn geom(x: i32, y: i32) -> GroupGeometry {
    GroupGeometry {
        x,
        y,
        width: 320,
        height: 240,
        rolled_up: false,
        z_order: 0,
        page: 0,
    }
}

fn monitor(id: &str, active: bool, primary: bool) -> ConnectedMonitor {
    ConnectedMonitor {
        id: id.into(),
        width: 1920,
        height: 1080,
        is_active: active,
        is_primary: primary,
    }
}

#[test]
fn hidden_groups_never_appear_in_normal_surfaces_or_peek_across_lifecycle() {
    let groups = GroupsFile {
        groups: vec![
            group("dev", GroupVisibility::Normal, None),
            group("media", GroupVisibility::Normal, None),
            group("vault", GroupVisibility::Hidden, None),
            group("ops", GroupVisibility::Hidden, None),
        ],
    };
    let mut mon_map = BTreeMap::new();
    let mut dp1 = BTreeMap::new();
    dp1.insert("dev".into(), geom(40, 40));
    dp1.insert("media".into(), geom(400, 40));
    // Even if monitors.toml accidentally mentions a hidden group, it must never render on desktop.
    dp1.insert("vault".into(), geom(800, 40));
    mon_map.insert("DP-1".into(), dp1);

    let mut sm = DesktopStateMachine::new(
        AppConfig::default(),
        groups,
        MonitorsFile { monitors: mon_map },
        vec![monitor("DP-1", true, true)],
        LayerShellCapability::Supported,
    );

    let startup = sm.plan();
    let normal_ids: Vec<&str> = startup
        .normal_surfaces
        .iter()
        .map(|s| s.group_id.as_str())
        .collect();
    assert_eq!(normal_ids, vec!["dev", "media"]);
    assert!(startup.overlay_board.is_none());

    let peek = sm.apply(StateEvent::TogglePeek);
    let board = peek.overlay_board.expect("peek board should open");
    assert_eq!(board.monitor_id, "DP-1");
    assert_eq!(
        board.kind,
        OverlayKind::Peek {
            group_ids: vec!["dev".into(), "media".into()],
            focused_group_id: None,
        }
    );

    // Monitor churn + ToggleDesktop twice must never leak Hidden groups.
    let _ = sm.apply(StateEvent::MonitorsChanged(vec![monitor("DP-1", true, true)]));
    let hidden_desktop = sm.apply(StateEvent::ToggleDesktop);
    assert!(hidden_desktop.normal_surfaces.is_empty());
    let restored_desktop = sm.apply(StateEvent::ToggleDesktop);
    let restored_ids: Vec<&str> = restored_desktop
        .normal_surfaces
        .iter()
        .map(|s| s.group_id.as_str())
        .collect();
    assert_eq!(restored_ids, vec!["dev", "media"]);
}

#[test]
fn hidden_group_hotkey_reveals_only_that_group_on_active_monitor_and_dismisses_on_launch() {
    let groups = GroupsFile {
        groups: vec![
            group("dev", GroupVisibility::Normal, None),
            group("vault", GroupVisibility::Hidden, Some(true)),
            group("ops", GroupVisibility::Hidden, Some(false)),
        ],
    };
    let mut sm = DesktopStateMachine::new(
        AppConfig::default(),
        groups,
        MonitorsFile::default(),
        vec![monitor("DP-1", false, true), monitor("DP-2", true, false)],
        LayerShellCapability::Supported,
    );

    let shown = sm.apply(StateEvent::ToggleGroup("vault".into()));
    let board = shown.overlay_board.expect("hidden group board should open");
    assert_eq!(board.monitor_id, "DP-2");
    assert_eq!(
        board.kind,
        OverlayKind::HiddenGroup {
            group_id: "vault".into()
        }
    );

    // Launching item dismisses vault because dismiss_on_launch == Some(true).
    let after_launch = sm.apply(StateEvent::ItemLaunched {
        group_id: "vault".into(),
    });
    assert!(after_launch.overlay_board.is_none());

    // Group with dismiss_on_launch == Some(false) stays open after launch.
    let shown_ops = sm.apply(StateEvent::ToggleGroup("ops".into()));
    assert!(shown_ops.overlay_board.is_some());
    let still_open = sm.apply(StateEvent::ItemLaunched {
        group_id: "ops".into(),
    });
    assert!(still_open.overlay_board.is_some());

    // Toggling the same group hotkey again dismisses it.
    let toggled_off = sm.apply(StateEvent::ToggleGroup("ops".into()));
    assert!(toggled_off.overlay_board.is_none());
}

#[test]
fn disconnected_monitor_normal_group_stays_reachable_in_peek() {
    let groups = GroupsFile {
        groups: vec![
            group("dev", GroupVisibility::Normal, None),
            group("notes", GroupVisibility::Normal, None),
        ],
    };
    let mut mon_map = BTreeMap::new();
    let mut edp = BTreeMap::new();
    edp.insert("dev".into(), geom(40, 40));
    let mut dp2 = BTreeMap::new();
    dp2.insert("notes".into(), geom(100, 100));
    mon_map.insert("eDP-1".into(), edp);
    mon_map.insert("DP-2".into(), dp2);

    let mut sm = DesktopStateMachine::new(
        AppConfig::default(),
        groups,
        MonitorsFile { monitors: mon_map },
        vec![monitor("eDP-1", true, true)],
        LayerShellCapability::Supported,
    );

    let plan = sm.plan();
    let normal_ids: Vec<&str> = plan
        .normal_surfaces
        .iter()
        .map(|s| s.group_id.as_str())
        .collect();
    assert_eq!(normal_ids, vec!["dev"]);

    let peek = sm.apply(StateEvent::TogglePeek);
    let board = peek.overlay_board.expect("peek board");
    assert_eq!(board.monitor_id, "eDP-1");
    assert_eq!(
        board.kind,
        OverlayKind::Peek {
            group_ids: vec!["dev".into(), "notes".into()],
            focused_group_id: None,
        }
    );
}

#[test]
fn gnome_wayland_unsupported_layer_shell_degrades_cleanly_while_peek_and_hidden_work() {
    let groups = GroupsFile {
        groups: vec![
            group("dev", GroupVisibility::Normal, None),
            group("vault", GroupVisibility::Hidden, None),
        ],
    };
    let mut sm = DesktopStateMachine::new(
        AppConfig::default(),
        groups,
        MonitorsFile::default(),
        vec![monitor("DP-1", true, true)],
        LayerShellCapability::UnsupportedGnomeFallback,
    );

    let startup = sm.plan();
    assert!(startup.normal_surfaces.is_empty());
    assert!(startup.desktop_pinning_degraded);
    assert!(startup.overlay_board.is_none());

    let peek = sm.apply(StateEvent::TogglePeek);
    assert!(peek.normal_surfaces.is_empty());
    assert!(peek.desktop_pinning_degraded);
    assert_eq!(
        peek.overlay_board.unwrap().kind,
        OverlayKind::Peek {
            group_ids: vec!["dev".into()],
            focused_group_id: None,
        }
    );

    let hidden_all = sm.apply(StateEvent::ToggleHiddenAll);
    assert_eq!(
        hidden_all.overlay_board.unwrap().kind,
        OverlayKind::HiddenAll {
            group_ids: vec!["vault".into()],
        }
    );
}

#[test]
fn config_reload_prunes_peek_focused_group_id_if_changed_to_hidden() {
    let groups = GroupsFile {
        groups: vec![
            group("dev", GroupVisibility::Normal, None),
            group("notes", GroupVisibility::Normal, None),
        ],
    };
    let mut sm = DesktopStateMachine::new(
        AppConfig::default(),
        groups,
        MonitorsFile::default(),
        vec![monitor("DP-1", true, true)],
        LayerShellCapability::Supported,
    );

    let focused = sm.apply(StateEvent::ToggleGroup("notes".into()));
    assert_eq!(
        focused.overlay_board.unwrap().kind,
        OverlayKind::Peek {
            group_ids: vec!["dev".into(), "notes".into()],
            focused_group_id: Some("notes".into()),
        }
    );

    // Reload where `notes` becomes Hidden: must not leak into Peek.focused_group_id.
    let reloaded = sm.apply(StateEvent::ConfigReloaded {
        config: AppConfig::default(),
        groups: GroupsFile {
            groups: vec![
                group("dev", GroupVisibility::Normal, None),
                group("notes", GroupVisibility::Hidden, None),
            ],
        },
        monitors: MonitorsFile::default(),
    });
    assert_eq!(
        reloaded.overlay_board.unwrap().kind,
        OverlayKind::Peek {
            group_ids: vec!["dev".into()],
            focused_group_id: None,
        }
    );

    // Runtime LayerShellDegraded event switches capability cleanly.
    let degraded = sm.apply(StateEvent::LayerShellDegraded);
    assert!(degraded.desktop_pinning_degraded);
    assert!(degraded.normal_surfaces.is_empty());
}

#[test]
fn toggle_rollup_collapses_effective_height_and_preserves_original_height() {
    let groups = GroupsFile {
        groups: vec![
            group("dev", GroupVisibility::Normal, None),
            group("vault", GroupVisibility::Hidden, None),
        ],
    };
    let mut mon_map = BTreeMap::new();
    let mut dp1 = BTreeMap::new();
    let mut dev_geom = geom(80, 90);
    dev_geom.height = 360;
    dp1.insert("dev".into(), dev_geom);
    mon_map.insert("DP-1".into(), dp1);

    let mut sm = DesktopStateMachine::new(
        AppConfig::default(),
        groups,
        MonitorsFile { monitors: mon_map },
        vec![monitor("DP-1", true, true)],
        LayerShellCapability::Supported,
    );

    let initial = sm.plan();
    assert_eq!(initial.normal_surfaces[0].effective_height(), 360);
    assert!(!initial.normal_surfaces[0].geometry.rolled_up);

    // Roll up: effective height collapses to titlebar while stored height stays 360.
    let rolled = sm.apply(StateEvent::ToggleRollUp {
        group_id: "dev".into(),
    });
    assert!(rolled.normal_surfaces[0].geometry.rolled_up);
    assert_eq!(rolled.normal_surfaces[0].geometry.height, 360);
    assert_eq!(
        rolled.normal_surfaces[0].effective_height(),
        desktop_organizer_core::state::ROLL_UP_TITLEBAR_HEIGHT
    );

    // Un-roll: exact previous height (360) is restored.
    let restored = sm.apply(StateEvent::ToggleRollUp {
        group_id: "dev".into(),
    });
    assert!(!restored.normal_surfaces[0].geometry.rolled_up);
    assert_eq!(restored.normal_surfaces[0].effective_height(), 360);

    // Hidden groups ignore ToggleRollUp cleanly.
    let after_hidden = sm.apply(StateEvent::ToggleRollUp {
        group_id: "vault".into(),
    });
    assert_eq!(after_hidden.normal_surfaces.len(), 1);
    assert!(!after_hidden.normal_surfaces[0].geometry.rolled_up);

    // Regression: rolling up one unplaced fallback fence preserves sibling fallback x positions.
    let mut unplaced = DesktopStateMachine::new(
        AppConfig::default(),
        GroupsFile {
            groups: vec![
                group("a", GroupVisibility::Normal, None),
                group("b", GroupVisibility::Normal, None),
            ],
        },
        MonitorsFile::default(),
        vec![monitor("DP-1", true, true)],
        LayerShellCapability::Supported,
    );
    let before_b_x = unplaced.plan().normal_surfaces[1].geometry.x;
    let after_roll = unplaced.apply(StateEvent::ToggleRollUp {
        group_id: "a".into(),
    });
    assert!(after_roll.normal_surfaces[0].geometry.rolled_up);
    assert_eq!(
        after_roll.normal_surfaces[1].geometry.x, before_b_x,
        "sibling unplaced fence must keep its x position when another fence rolls up"
    );

    // UpdateGeometry snaps to 10px grid, clamps minimum size, and preserves sibling positions.
    let moved = unplaced.apply(StateEvent::UpdateGeometry {
        group_id: "a".into(),
        x: 123,
        y: 87,
        width: 150,
        height: 95,
    });
    assert_eq!(moved.normal_surfaces[0].geometry.x, 120);
    assert_eq!(moved.normal_surfaces[0].geometry.y, 90);
    assert_eq!(
        moved.normal_surfaces[0].geometry.width,
        desktop_organizer_core::state::MIN_FENCE_WIDTH
    );
    assert_eq!(
        moved.normal_surfaces[0].geometry.height,
        desktop_organizer_core::state::MIN_FENCE_HEIGHT
    );
    assert_eq!(moved.normal_surfaces[1].geometry.x, before_b_x);
}

#[test]
fn multi_page_pagination_filters_normal_surfaces_while_peek_keeps_all_pages_reachable() {
    let groups = GroupsFile {
        groups: vec![
            group("dev", GroupVisibility::Normal, None),
            group("media", GroupVisibility::Normal, None),
            group("vault", GroupVisibility::Hidden, None),
        ],
    };
    let mut cfg = AppConfig::default();
    cfg.page_count = 2;
    let mut sm = DesktopStateMachine::new(
        cfg,
        groups,
        MonitorsFile::default(),
        vec![monitor("DP-1", true, true)],
        LayerShellCapability::Supported,
    );

    // Move `media` to page 1; page 0 now renders only `dev`.
    let p0 = sm.apply(StateEvent::MoveGroupToPage {
        group_id: "media".into(),
        page: 1,
    });
    assert_eq!(p0.active_page, 0);
    assert_eq!(p0.page_count, 2);
    assert_eq!(
        p0.normal_surfaces.iter().map(|s| s.group_id.as_str()).collect::<Vec<_>>(),
        vec!["dev"]
    );

    // NextPage switches to page 1 -> renders only `media`.
    let p1 = sm.apply(StateEvent::NextPage);
    assert_eq!(p1.active_page, 1);
    assert_eq!(
        p1.normal_surfaces.iter().map(|s| s.group_id.as_str()).collect::<Vec<_>>(),
        vec!["media"]
    );

    // Peek still displays ALL Normal groups across pages (never Hidden).
    let peek = sm.apply(StateEvent::TogglePeek);
    assert_eq!(
        peek.overlay_board.unwrap().kind,
        OverlayKind::Peek {
            group_ids: vec!["dev".into(), "media".into()],
            focused_group_id: None,
        }
    );

    // PrevPage wraps back to page 0.
    let back = sm.apply(StateEvent::PrevPage);
    assert_eq!(back.active_page, 0);
}
