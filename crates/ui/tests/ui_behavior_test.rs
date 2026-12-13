use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use desktop_organizer_core::config::{AppConfig, load_toml, save_toml_atomic};
use desktop_organizer_core::groups::{
    FenceGroup, GroupItem, GroupVisibility, GroupsFile, LaunchTarget,
};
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
fn overlay_board_renders_only_requested_hidden_group_and_dismisses_on_esc(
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
            HashSet::new(),
            None,
            Some(Arc::new(move || {
                *dismissed_clone.lock().unwrap() = true;
            })),
            cx,
        )
    });

    win.update(cx, |board, _window, cx| {
        assert_eq!(board.rendered_group_ids(), vec!["vault"]);
        board.trigger_escape(cx);
    })
    .unwrap();

    assert!(*dismissed.lock().unwrap());
}

#[test]
fn first_run_empty_groups_opens_manager_view_and_gnome_degraded_shows_banner() {
    let dir = tempdir().unwrap();
    let paths = ConfigPaths::resolve(
        &PathEnv {
            config_dir_override: Some(dir.path().to_path_buf()),
            xdg_config_home: None,
            home_dir: dir.path().to_path_buf(),
            device_env: None,
            runtime_dir: Some(dir.path().to_path_buf()),
        },
        HostOs::Linux,
        None,
    );

    let ctrl = DaemonController::new(
        paths,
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
