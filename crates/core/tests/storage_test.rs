use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::PathBuf;

use desktop_organizer_core::config::{
    AppConfig, BlurMode, ColorMode, HotkeyConfig, StorageError, load_toml, save_toml_atomic,
};
use desktop_organizer_core::groups::{
    FenceGroup, GroupItem, GroupThemeOverride, GroupVisibility, GroupsFile, LaunchTarget,
    TargetHealth, evaluate_target_health,
};
use desktop_organizer_core::monitors::{GroupGeometry, MonitorsFile};
use tempfile::tempdir;

#[test]
fn roundtrip_config_groups_and_monitors_toml() {
    let dir = tempdir().unwrap();

    let cfg = AppConfig {
        theme: "obsidian-glass".into(),
        color_mode: ColorMode::AutoWallpaper,
        default_opacity: 0.78,
        blur_mode: BlurMode::NativeBlur,
        hotkeys: HotkeyConfig {
            peek: Some("Super+Space".into()),
            toggle_hidden_all: Some("Ctrl+Alt+H".into()),
            toggle_desktop: Some("Ctrl+Alt+D".into()),
            quick_add: Some("Ctrl+Alt+N".into()),
            prev_page: Some("Ctrl+Alt+Left".into()),
            next_page: Some("Ctrl+Alt+Right".into()),
        },
        peek_dismiss_on_launch: true,
        hidden_dismiss_on_launch: true,
        desktop_inbox_enabled: false,
        page_count: 3,
        double_click_desktop_hide: true,
        device_profile: Some("work-mbp".into()),
    };
    let cfg_path = dir.path().join("config.toml");
    save_toml_atomic(&cfg_path, &cfg).unwrap();
    let loaded_cfg: AppConfig = load_toml(&cfg_path).unwrap();
    assert_eq!(loaded_cfg, cfg);

    let groups = GroupsFile {
        groups: vec![
            FenceGroup {
                id: "dev".into(),
                title: "Dev Tools".into(),
                visibility: GroupVisibility::Normal,
                hotkey: None,
                dismiss_on_launch: None,
                theme_override: Some(GroupThemeOverride {
                    theme: None,
                    opacity: Some(0.85),
                    tint: Some("#102030".into()),
                }),
                items: vec![
                    GroupItem {
                        id: "vscode".into(),
                        name: "VS Code".into(),
                        tags: vec!["dev".into(), "editor".into()],
                        target: LaunchTarget::App {
                            app_id: "com.microsoft.VSCode".into(),
                        },
                        icon: None,
                    },
                    GroupItem {
                        id: "tool".into(),
                        name: "Portable Tool".into(),
                        tags: vec!["portable".into()],
                        target: LaunchTarget::Portable {
                            path: PathBuf::from("/opt/tools/mytool.AppImage"),
                            args: vec!["--flag".into()],
                            cwd: Some(PathBuf::from("/opt/tools")),
                            terminal: false,
                        },
                        icon: Some("/opt/tools/icon.png".into()),
                    },
                    GroupItem {
                        id: "proj".into(),
                        name: "Projects".into(),
                        tags: vec![],
                        target: LaunchTarget::Folder {
                            path: PathBuf::from("/home/user/Projects"),
                        },
                        icon: None,
                    },
                    GroupItem {
                        id: "docs".into(),
                        name: "Docs".into(),
                        tags: vec!["web".into()],
                        target: LaunchTarget::Url {
                            url: "https://example.com".into(),
                        },
                        icon: None,
                    },
                ],
            },
            FenceGroup {
                id: "vault".into(),
                title: "Private".into(),
                visibility: GroupVisibility::Hidden,
                hotkey: Some("Ctrl+Alt+V".into()),
                dismiss_on_launch: Some(true),
                theme_override: None,
                items: vec![],
            },
        ],
    };
    let groups_path = dir.path().join("groups.toml");
    save_toml_atomic(&groups_path, &groups).unwrap();
    let loaded_groups: GroupsFile = load_toml(&groups_path).unwrap();
    assert_eq!(loaded_groups, groups);

    let mut mon_groups = BTreeMap::new();
    mon_groups.insert(
        "dev".into(),
        GroupGeometry {
            x: 120,
            y: 80,
            width: 360,
            height: 420,
            rolled_up: false,
            z_order: 1,
            page: 2,
        },
    );
    let mut monitors = BTreeMap::new();
    monitors.insert("DP-1-2560x1440".into(), mon_groups);
    let mon_file = MonitorsFile { monitors };
    let mon_path = dir.path().join("monitors.toml");
    save_toml_atomic(&mon_path, &mon_file).unwrap();
    let loaded_mon: MonitorsFile = load_toml(&mon_path).unwrap();
    assert_eq!(loaded_mon, mon_file);
}

#[test]
fn malformed_toml_returns_parse_error_and_preserves_original_file() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("groups.toml");
    let broken = "[[groups]\nid = \"oops\n";
    fs::write(&path, broken).unwrap();

    let err = load_toml::<GroupsFile>(&path).unwrap_err();
    assert!(matches!(err, StorageError::Parse { .. }));
    assert_eq!(fs::read_to_string(&path).unwrap(), broken);
}

#[test]
fn missing_portable_and_folder_paths_load_as_target_health_missing() {
    let dir = tempdir().unwrap();
    let existing_file = dir.path().join("exists.sh");
    fs::write(&existing_file, "#!/bin/sh\n").unwrap();

    let mut known_apps = HashSet::new();
    known_apps.insert("code.desktop".to_string());

    assert_eq!(
        evaluate_target_health(
            &LaunchTarget::Portable {
                path: dir.path().join("missing.AppImage"),
                args: vec![],
                cwd: None,
                terminal: false,
            },
            &known_apps
        ),
        TargetHealth::Missing
    );
    assert_eq!(
        evaluate_target_health(
            &LaunchTarget::Portable {
                path: existing_file,
                args: vec![],
                cwd: None,
                terminal: false,
            },
            &known_apps
        ),
        TargetHealth::Available
    );
    assert_eq!(
        evaluate_target_health(
            &LaunchTarget::Folder {
                path: dir.path().join("no-such-folder"),
            },
            &known_apps
        ),
        TargetHealth::Missing
    );
    assert_eq!(
        evaluate_target_health(
            &LaunchTarget::App {
                app_id: "unknown.desktop".into(),
            },
            &known_apps
        ),
        TargetHealth::Missing
    );
    assert_eq!(
        evaluate_target_health(
            &LaunchTarget::App {
                app_id: "code.desktop".into(),
            },
            &known_apps
        ),
        TargetHealth::Available
    );
    assert_eq!(
        evaluate_target_health(
            &LaunchTarget::Url {
                url: "https://rust-lang.org".into(),
            },
            &known_apps
        ),
        TargetHealth::Available
    );
}

#[test]
fn monitors_schema_defaults_page_to_zero_and_roundtrips_multi_page() {
    let legacy_toml = "x = 10\ny = 20\nwidth = 300\nheight = 200\n";
    let decoded: GroupGeometry = toml::from_str(legacy_toml).unwrap();
    assert_eq!(decoded.page, 0);

    let paged = GroupGeometry {
        x: 10,
        y: 20,
        width: 300,
        height: 200,
        rolled_up: false,
        z_order: 0,
        page: 2,
    };
    let serialized = toml::to_string(&paged).unwrap();
    let roundtrip: GroupGeometry = toml::from_str(&serialized).unwrap();
    assert_eq!(roundtrip.page, 2);
}
