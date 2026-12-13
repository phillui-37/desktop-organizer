use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use desktop_organizer_core::config::{
    AppConfig, BlurMode, ColorMode, load_toml, load_toml_or_default, save_toml_atomic,
};
use desktop_organizer_core::groups::{
    FenceGroup, GroupItem, GroupVisibility, GroupsFile, LaunchTarget,
};
use desktop_organizer_core::inbox::{DESKTOP_INBOX_GROUP_ID, DesktopInboxState};
use desktop_organizer_core::ipc::{IpcCommand, IpcResponse};
use desktop_organizer_core::monitors::{GroupGeometry, MonitorsFile};
use desktop_organizer_core::paths::{ConfigPaths, HostOs, PathEnv};
use desktop_organizer_core::state::{
    ConnectedMonitor, LayerShellCapability, OverlayBoardPlan, OverlayKind, ROLL_UP_TITLEBAR_HEIGHT,
};
use desktop_organizer_theme::oklab::contrast_ratio;
use desktop_organizer_theme::palette::{SystemColorHints, extract_palette_from_rgba};
use desktop_organizer_theme::resolve::resolve_theme;
use desktop_organizer_theme::schema::{builtin_dark_theme, load_theme_packs};
use desktop_organizer_ui::app::DaemonController;
use desktop_organizer_ui::fence_view::FenceView;
use desktop_organizer_ui::manager_view::ManagerView;
use desktop_organizer_ui::overlay_board::OverlayBoardView;
use gpui::TestAppContext;
use tempfile::tempdir;

fn sample_group(id: &str, visibility: GroupVisibility) -> FenceGroup {
    FenceGroup {
        id: id.into(),
        title: id.to_uppercase(),
        visibility,
        hotkey: None,
        dismiss_on_launch: None,
        theme_override: None,
        items: vec![
            GroupItem {
                id: "vscode".into(),
                name: "VS Code".into(),
                tags: vec!["dev".into()],
                target: LaunchTarget::App {
                    app_id: "code.desktop".into(),
                },
                icon: None,
            },
            GroupItem {
                id: "nvim".into(),
                name: "Neovim AppImage".into(),
                tags: vec!["dev".into(), "portable".into()],
                target: LaunchTarget::Portable {
                    path: PathBuf::from("/opt/nvim.AppImage"),
                    args: vec![],
                    cwd: None,
                    terminal: false,
                },
                icon: None,
            },
            GroupItem {
                id: "docs".into(),
                name: "Rust Docs".into(),
                tags: vec!["web".into()],
                target: LaunchTarget::Url {
                    url: "https://doc.rust-lang.org".into(),
                },
                icon: None,
            },
        ],
    }
}

#[gpui::test]
fn fence_view_inline_filter_narrows_by_name_and_hash_tag_and_launches_on_enter(
    cx: &mut TestAppContext,
) {
    let dir = tempdir().unwrap();
    let themes = load_theme_packs(dir.path());
    let theme = resolve_theme(&builtin_dark_theme(), &themes, None).unwrap();
    let launched = Arc::new(Mutex::new(Vec::<String>::new()));
    let launched_clone = Arc::clone(&launched);

    let group = sample_group("dev", GroupVisibility::Normal);
    let win = cx.add_window(|_, cx| {
        FenceView::new(
            group,
            theme,
            HashSet::new(),
            Some(Arc::new(move |item_id: &str| {
                launched_clone.lock().unwrap().push(item_id.to_string());
            })),
            None,
            cx,
        )
    });

    win.update(cx, |view, _window, cx| {
        assert_eq!(view.visible_item_ids(), vec!["vscode", "nvim", "docs"]);
        view.set_filter_query("#portable", cx);
        assert_eq!(view.visible_item_ids(), vec!["nvim"]);
        assert!(view.launch_selected());
    })
    .unwrap();

    assert_eq!(*launched.lock().unwrap(), vec!["nvim".to_string()]);
}

#[gpui::test]
fn fence_view_tag_editor_adds_normalized_tag_and_persists_to_groups_file(
    cx: &mut TestAppContext,
) {
    let dir = tempdir().unwrap();
    let groups_path = dir.path().join("groups.toml");
    let group = sample_group("dev", GroupVisibility::Normal);
    let initial = GroupsFile {
        groups: vec![group.clone()],
    };
    save_toml_atomic(&groups_path, &initial).unwrap();

    let themes = load_theme_packs(dir.path());
    let theme = resolve_theme(&builtin_dark_theme(), &themes, None).unwrap();
    let path_for_cb = groups_path.clone();

    let win = cx.add_window(|_, cx| {
        FenceView::new(
            group,
            theme,
            HashSet::new(),
            None,
            Some(Arc::new(move |updated_group: &FenceGroup| {
                let file = GroupsFile {
                    groups: vec![updated_group.clone()],
                };
                save_toml_atomic(&path_for_cb, &file).unwrap();
            })),
            cx,
        )
    });

    win.update(cx, |view, _window, cx| {
        view.open_tag_editor("docs", cx);
        assert!(view.submit_tag_edit(" #Ref ", cx));
    })
    .unwrap();

    let reloaded: GroupsFile = load_toml(&groups_path).unwrap();
    let docs = reloaded.groups[0]
        .items
        .iter()
        .find(|i| i.id == "docs")
        .unwrap();
    assert_eq!(docs.tags, vec!["web", "ref"]);
}

#[gpui::test]
fn fence_view_disambiguates_colliding_dropped_slugs(cx: &mut TestAppContext) {
    let dir = tempdir().unwrap();
    let dir_a = dir.path().join("a");
    let dir_b = dir.path().join("b");
    fs::create_dir_all(&dir_a).unwrap();
    fs::create_dir_all(&dir_b).unwrap();
    let file_a = dir_a.join("tool.sh");
    let file_b = dir_b.join("tool.sh");
    fs::write(&file_a, "#!/bin/sh\n").unwrap();
    fs::write(&file_b, "#!/bin/sh\n").unwrap();

    let themes = load_theme_packs(dir.path());
    let theme = resolve_theme(&builtin_dark_theme(), &themes, None).unwrap();
    let group = FenceGroup {
        id: "dev".into(),
        title: "DEV".into(),
        visibility: GroupVisibility::Normal,
        hotkey: None,
        dismiss_on_launch: None,
        theme_override: None,
        items: vec![],
    };

    let win = cx.add_window(|_, cx| {
        FenceView::new(group, theme, HashSet::new(), None, None, cx)
    });

    win.update(cx, |view, _window, cx| {
        let added = view.handle_dropped_paths(&[file_a.clone(), file_b.clone(), file_a], cx);
        assert_eq!(added, 2);
        assert_eq!(view.visible_item_ids(), vec!["tool", "tool-2"]);
    })
    .unwrap();
}

#[gpui::test]
fn overlay_board_renders_only_requested_hidden_group_and_esc_clears_filter_before_dismiss(
    cx: &mut TestAppContext,
) {
    let dir = tempdir().unwrap();
    let themes = load_theme_packs(dir.path());
    let theme = resolve_theme(&builtin_dark_theme(), &themes, None).unwrap();
    let dismissed = Arc::new(Mutex::new(false));
    let dismissed_clone = Arc::clone(&dismissed);

    let all_groups = vec![
        sample_group("dev", GroupVisibility::Normal),
        sample_group("vault", GroupVisibility::Hidden),
        sample_group("ops", GroupVisibility::Hidden),
    ];
    let board_plan = OverlayBoardPlan {
        monitor_id: "DP-1".into(),
        kind: OverlayKind::HiddenGroup {
            group_id: "vault".into(),
        },
    };

    let win = cx.add_window(|_, cx| {
        OverlayBoardView::new(
            board_plan,
            &all_groups,
            theme,
            &BTreeMap::new(),
            &BTreeMap::new(),
            HashSet::new(),
            None,
            None,
            Some(Arc::new(move || {
                *dismissed_clone.lock().unwrap() = true;
            })),
            cx,
        )
    });

    win.update(cx, |board, _window, cx| {
        assert_eq!(board.rendered_group_ids(), vec!["vault"]);
        // Type a filter query inside the child fence; first Esc clears filter without dismissing.
        let child = board.fences()[0].clone();
        child.update(cx, |f, cx| f.set_filter_query("#portable", cx));

        board.trigger_escape(cx);
        assert!(!*dismissed.lock().unwrap(), "first Esc should clear filter only");
        assert!(child.read(cx).filter_text().is_empty());

        // Second Esc with empty filter dismisses the overlay.
        board.trigger_escape(cx);
    })
    .unwrap();

    assert!(*dismissed.lock().unwrap());
}

#[test]
fn first_run_empty_groups_opens_manager_view_and_gnome_degraded_shows_banner() {
    let dir = tempdir().unwrap();
    let env = PathEnv {
        config_dir_override: Some(dir.path().to_path_buf()),
        xdg_config_home: None,
        home_dir: dir.path().to_path_buf(),
        device_env: None,
        runtime_dir: Some(dir.path().to_path_buf()),
    };
    let paths = ConfigPaths::resolve(&env, HostOs::Linux, None);

    let ctrl = DaemonController::new_with_env(
        paths,
        env,
        HostOs::Linux,
        AppConfig::default(),
        GroupsFile::default(),
        MonitorsFile::default(),
        BTreeMap::new(),
        vec![ConnectedMonitor {
            id: "DP-1".into(),
            width: 1920,
            height: 1080,
            is_active: true,
            is_primary: true,
        }],
        LayerShellCapability::UnsupportedGnomeFallback,
    );

    assert!(ctrl.manager_open());
    assert!(ctrl.gnome_pinning_banner().is_some());
    assert!(ctrl.current_plan().normal_surfaces.is_empty());
}

#[test]
fn malformed_toml_reload_returns_error_and_preserves_last_known_good_groups() {
    let dir = tempdir().unwrap();
    let env = PathEnv {
        config_dir_override: Some(dir.path().to_path_buf()),
        xdg_config_home: None,
        home_dir: dir.path().to_path_buf(),
        device_env: None,
        runtime_dir: Some(dir.path().to_path_buf()),
    };
    let paths = ConfigPaths::resolve(&env, HostOs::Linux, None);
    let initial_groups = GroupsFile {
        groups: vec![sample_group("dev", GroupVisibility::Normal)],
    };
    save_toml_atomic(&paths.config_file, &AppConfig::default()).unwrap();
    // Write malformed groups.toml on disk.
    fs::write(&paths.groups_file, "[[groups]\nbroken = \"").unwrap();

    let mut ctrl = DaemonController::new_with_env(
        paths,
        env,
        HostOs::Linux,
        AppConfig::default(),
        initial_groups,
        MonitorsFile::default(),
        BTreeMap::new(),
        vec![ConnectedMonitor {
            id: "DP-1".into(),
            width: 1920,
            height: 1080,
            is_active: true,
            is_primary: true,
        }],
        LayerShellCapability::Supported,
    );

    let (resp, plan) = ctrl.handle_ipc_command(IpcCommand::ReloadConfig);
    assert!(matches!(resp, IpcResponse::Error { .. }));
    assert_eq!(ctrl.groups().groups.len(), 1);
    assert_eq!(plan.normal_surfaces.len(), 1);
    assert_eq!(plan.normal_surfaces[0].group_id, "dev");

    // Regression: OpenManager dismisses any active topmost Peek/Hidden overlay so Manager is visible.
    let (_, peek_plan) = ctrl.handle_ipc_command(IpcCommand::TogglePeek);
    assert!(peek_plan.overlay_board.is_some());
    let (_, mgr_plan) = ctrl.handle_ipc_command(IpcCommand::OpenManager);
    assert!(ctrl.manager_open());
    assert!(mgr_plan.overlay_board.is_none());
}

#[gpui::test]
fn fence_view_rollup_toggles_and_persists_monitors_preserving_height(cx: &mut TestAppContext) {
    let dir = tempdir().unwrap();
    let env = PathEnv {
        config_dir_override: Some(dir.path().to_path_buf()),
        xdg_config_home: None,
        home_dir: dir.path().to_path_buf(),
        device_env: None,
        runtime_dir: Some(dir.path().to_path_buf()),
    };
    let paths = ConfigPaths::resolve(&env, HostOs::Linux, None);

    let mut mon_map = BTreeMap::new();
    let mut dp1 = BTreeMap::new();
    dp1.insert(
        "dev".into(),
        GroupGeometry {
            x: 80,
            y: 90,
            width: 340,
            height: 320,
            rolled_up: false,
            z_order: 0,
            page: 0,
        },
    );
    mon_map.insert("DP-1".into(), dp1);

    let ctrl = Arc::new(Mutex::new(DaemonController::new_with_env(
        paths.clone(),
        env,
        HostOs::Linux,
        AppConfig::default(),
        GroupsFile {
            groups: vec![sample_group("dev", GroupVisibility::Normal)],
        },
        MonitorsFile { monitors: mon_map },
        load_theme_packs(dir.path()),
        vec![ConnectedMonitor {
            id: "DP-1".into(),
            width: 1920,
            height: 1080,
            is_active: true,
            is_primary: true,
        }],
        LayerShellCapability::Supported,
    )));

    let theme = ctrl.lock().unwrap().resolved_theme_for_group("dev");
    let ctrl_cb = Arc::clone(&ctrl);
    let win = cx.add_window(|_, cx| {
        FenceView::new(
            sample_group("dev", GroupVisibility::Normal),
            theme,
            HashSet::new(),
            None,
            None,
            cx,
        )
        .with_rollup_callback(Some(Arc::new(move |gid: &str| {
            ctrl_cb.lock().unwrap().toggle_rollup(gid).unwrap();
        })))
    });

    win.update(cx, |view, _window, cx| {
        assert!(!view.is_rolled_up());
        view.toggle_rollup(cx);
        assert!(view.is_rolled_up());
    })
    .unwrap();

    let rolled_plan = ctrl.lock().unwrap().current_plan();
    assert_eq!(rolled_plan.normal_surfaces[0].effective_height(), ROLL_UP_TITLEBAR_HEIGHT);
    assert_eq!(rolled_plan.normal_surfaces[0].geometry.height, 320);

    let persisted: MonitorsFile = load_toml(&paths.monitors_file).unwrap();
    let saved = &persisted.monitors["DP-1"]["dev"];
    assert!(saved.rolled_up);
    assert_eq!(saved.height, 320);

    // Drag-move + resize persist snapped coordinates to monitors.toml while preserving rolled_up.
    let ctrl_geom = Arc::clone(&ctrl);
    let win2 = cx.add_window(|_, cx| {
        FenceView::new(
            sample_group("dev", GroupVisibility::Normal),
            ctrl.lock().unwrap().resolved_theme_for_group("dev"),
            HashSet::new(),
            None,
            None,
            cx,
        )
        .with_geometry(80, 90, 340, 320)
        .with_geometry_callback(Some(Arc::new(move |gid, x, y, w, h| {
            ctrl_geom
                .lock()
                .unwrap()
                .update_geometry(gid, x, y, w, h)
                .unwrap();
        })))
    });
    win2.update(cx, |view, _, cx| {
        view.apply_drag_delta(43, 28, cx);
        view.apply_resize_delta(62, -20, cx);
    })
    .unwrap();
    let after_move: MonitorsFile = load_toml(&paths.monitors_file).unwrap();
    let moved = &after_move.monitors["DP-1"]["dev"];
    assert_eq!((moved.x, moved.y, moved.width, moved.height), (120, 120, 400, 300));
    assert!(moved.rolled_up);
}

#[gpui::test]
fn manager_studio_updates_config_and_desktop_inbox_never_mutates_groups_toml(
    cx: &mut TestAppContext,
) {
    let dir = tempdir().unwrap();
    let desktop = dir.path().join("Desktop");
    fs::create_dir_all(&desktop).unwrap();
    fs::write(desktop.join("notes.md"), b"# Hello").unwrap();
    fs::write(desktop.join(".DS_Store"), b"ignored").unwrap();

    let env = PathEnv {
        config_dir_override: Some(dir.path().to_path_buf()),
        xdg_config_home: None,
        home_dir: dir.path().to_path_buf(),
        device_env: None,
        runtime_dir: Some(dir.path().to_path_buf()),
    };
    let paths = ConfigPaths::resolve(&env, HostOs::Linux, None);
    let initial_groups = GroupsFile {
        groups: vec![sample_group("dev", GroupVisibility::Normal)],
    };
    save_toml_atomic(&paths.groups_file, &initial_groups).unwrap();

    let ctrl = Arc::new(Mutex::new(DaemonController::new_with_env(
        paths.clone(),
        env,
        HostOs::Linux,
        AppConfig::default(),
        initial_groups,
        MonitorsFile::default(),
        load_theme_packs(dir.path()),
        vec![ConnectedMonitor {
            id: "DP-1".into(),
            width: 1920,
            height: 1080,
            is_active: true,
            is_primary: true,
        }],
        LayerShellCapability::Supported,
    )));

    let ctrl_cb = Arc::clone(&ctrl);
    let initial_cfg = ctrl.lock().unwrap().config().clone();
    let avail_themes = ctrl.lock().unwrap().available_theme_names();
    let win = cx.add_window(|_, _| {
        ManagerView::new(
            vec![sample_group("dev", GroupVisibility::Normal)],
            vec![],
            initial_cfg,
            avail_themes,
            None,
            None,
            None,
            Some(Arc::new(move |cfg: &AppConfig| {
                ctrl_cb.lock().unwrap().update_config(cfg.clone()).unwrap();
            })),
        )
    });

    win.update(cx, |mgr, _window, cx| {
        mgr.select_theme("frosted", cx);
        mgr.cycle_color_mode(cx);
        mgr.cycle_blur_mode(cx);
        mgr.adjust_opacity(-0.10, cx);
        mgr.toggle_desktop_inbox(cx);
    })
    .unwrap();

    let saved_cfg: AppConfig = load_toml(&paths.config_file).unwrap();
    assert_eq!(saved_cfg.theme, "frosted");
    assert_eq!(saved_cfg.color_mode, ColorMode::SystemAccent);
    assert_eq!(saved_cfg.blur_mode, BlurMode::WallpaperCropBlur);
    assert!((saved_cfg.default_opacity - 0.72).abs() < 0.01);
    assert!(saved_cfg.desktop_inbox_enabled);

    // Runtime groups now include `desktop-inbox` with `notes.md`, while groups.toml stays clean.
    let mut inbox_group = ctrl
        .lock()
        .unwrap()
        .groups()
        .groups
        .iter()
        .find(|g| g.id == DESKTOP_INBOX_GROUP_ID)
        .cloned()
        .expect("desktop-inbox projected");
    assert_eq!(inbox_group.items.len(), 1);
    assert_eq!(inbox_group.items[0].name, "notes.md");

    // Tagging an item in `desktop-inbox` writes only to `desktop-state.toml`, never `groups.toml`.
    inbox_group.items[0].tags.push("#Daily".into());
    ctrl.lock()
        .unwrap()
        .update_single_group(inbox_group)
        .unwrap();

    let groups_on_disk: GroupsFile = load_toml(&paths.groups_file).unwrap();
    assert!(
        groups_on_disk
            .groups
            .iter()
            .all(|g| g.id != DESKTOP_INBOX_GROUP_ID),
        "desktop-inbox must never be written to groups.toml"
    );
    let inbox_state: DesktopInboxState = load_toml_or_default(&paths.desktop_state_file).unwrap();
    assert_eq!(
        inbox_state.tags.get("notes.md"),
        Some(&vec!["daily".to_string()])
    );
}

#[test]
fn daemon_controller_applies_adaptive_wallpaper_palette_with_wcag_aa_contrast() {
    let dir = tempdir().unwrap();
    let env = PathEnv {
        config_dir_override: Some(dir.path().to_path_buf()),
        xdg_config_home: None,
        home_dir: dir.path().to_path_buf(),
        device_env: None,
        runtime_dir: Some(dir.path().to_path_buf()),
    };
    let paths = ConfigPaths::resolve(&env, HostOs::Linux, None);

    let mut ctrl = DaemonController::new_with_env(
        paths,
        env,
        HostOs::Linux,
        AppConfig {
            color_mode: ColorMode::AutoWallpaper,
            ..AppConfig::default()
        },
        GroupsFile {
            groups: vec![sample_group("dev", GroupVisibility::Normal)],
        },
        MonitorsFile::default(),
        load_theme_packs(dir.path()),
        vec![ConnectedMonitor {
            id: "DP-1".into(),
            width: 1920,
            height: 1080,
            is_active: true,
            is_primary: true,
        }],
        LayerShellCapability::Supported,
    );

    let before = ctrl.resolved_theme_for_group("dev");

    // Extract palette from a bright teal/orange sunset wallpaper buffer.
    let mut rgba = Vec::with_capacity(64 * 64 * 4);
    for y in 0..64 {
        for _ in 0..64 {
            if y < 32 {
                rgba.extend_from_slice(&[20, 140, 165, 255]);
            } else {
                rgba.extend_from_slice(&[240, 120, 40, 255]);
            }
        }
    }
    let palette = extract_palette_from_rgba(64, 64, &rgba, true);
    ctrl.set_adaptive_context(
        Some(palette),
        SystemColorHints {
            is_dark: true,
            accent: None,
        },
    );

    let after = ctrl.resolved_theme_for_group("dev");
    assert_ne!(before.surface_bg, after.surface_bg);
    assert_ne!(before.accent, after.accent);
    assert!(
        contrast_ratio(after.text_primary, after.surface_bg) >= 4.5,
        "adaptive theme must maintain WCAG AA contrast"
    );
}
