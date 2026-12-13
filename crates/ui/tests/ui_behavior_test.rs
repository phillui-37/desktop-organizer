use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use desktop_organizer_core::config::{AppConfig, load_toml, save_toml_atomic};
use desktop_organizer_core::groups::{
    FenceGroup, GroupItem, GroupVisibility, GroupsFile, LaunchTarget,
};
use desktop_organizer_core::ipc::{IpcCommand, IpcResponse};
use desktop_organizer_core::monitors::MonitorsFile;
use desktop_organizer_core::paths::{ConfigPaths, HostOs, PathEnv};
use desktop_organizer_core::state::{
    ConnectedMonitor, LayerShellCapability, OverlayBoardPlan, OverlayKind,
};
use desktop_organizer_theme::resolve::resolve_theme;
use desktop_organizer_theme::schema::{builtin_dark_theme, load_theme_packs};
use desktop_organizer_ui::app::DaemonController;
use desktop_organizer_ui::fence_view::FenceView;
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
