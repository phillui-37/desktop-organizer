use std::fs;
use std::path::PathBuf;

use desktop_organizer_core::catalog::{
    discover_apps, item_from_dropped_path, item_from_url, parse_desktop_entry,
    parse_macos_app_bundle,
};
use desktop_organizer_core::groups::{LaunchTarget, TargetHealth, evaluate_target_health_with_home};
use desktop_organizer_core::launcher::{
    LaunchError, build_launch_plan, build_launch_plan_with_home,
};
use desktop_organizer_core::paths::HostOs;
use tempfile::tempdir;

#[test]
fn parse_desktop_entry_extracts_id_name_icon_and_skips_nodisplay() {
    let valid = "\
[Desktop Entry]
Type=Application
Name=Neovim
Icon=nvim
Categories=Development;Utility;
Exec=nvim %F
";
    let entry = parse_desktop_entry(PathBuf::from("/usr/share/applications/nvim.desktop").as_path(), valid)
        .expect("should parse valid desktop entry");
    assert_eq!(entry.app_id, "nvim.desktop");
    assert_eq!(entry.name, "Neovim");
    assert_eq!(entry.icon.as_deref(), Some("nvim"));
    assert_eq!(entry.categories, vec!["Development", "Utility"]);

    let hidden = "\
[Desktop Entry]
Type=Application
Name=Helper
NoDisplay=true
";
    assert!(
        parse_desktop_entry(
            PathBuf::from("/usr/share/applications/helper.desktop").as_path(),
            hidden
        )
        .is_none()
    );
}

#[test]
fn parse_macos_app_bundle_reads_info_plist_fields() {
    let dir = tempdir().unwrap();
    let app_dir = dir.path().join("Demo.app");
    let contents = app_dir.join("Contents");
    fs::create_dir_all(&contents).unwrap();
    let plist_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleIdentifier</key>
    <string>com.example.demo</string>
    <key>CFBundleDisplayName</key>
    <string>Demo App</string>
    <key>CFBundleIconFile</key>
    <string>AppIcon</string>
</dict>
</plist>"#;
    fs::write(contents.join("Info.plist"), plist_xml).unwrap();

    let entry = parse_macos_app_bundle(&app_dir).expect("should parse .app bundle");
    assert_eq!(entry.app_id, "com.example.demo");
    assert_eq!(entry.name, "Demo App");
    assert_eq!(entry.icon.as_deref(), Some("AppIcon"));

    let discovered = discover_apps(&[dir.path().to_path_buf()], HostOs::MacOs);
    assert_eq!(discovered.len(), 1);
    assert_eq!(discovered[0].app_id, "com.example.demo");
}

#[test]
fn item_from_dropped_path_classifies_without_moving_or_symlinking() {
    let dir = tempdir().unwrap();

    let app_dir = dir.path().join("Cool.app");
    fs::create_dir_all(app_dir.join("Contents")).unwrap();
    let portable = dir.path().join("Tool.AppImage");
    fs::write(&portable, b"binary").unwrap();
    let desktop_file = dir.path().join("foo.desktop");
    fs::write(
        &desktop_file,
        "[Desktop Entry]\nType=Application\nName=Foo\n",
    )
    .unwrap();
    let folder = dir.path().join("Projects");
    fs::create_dir_all(&folder).unwrap();

    let i_app = item_from_dropped_path(&app_dir);
    assert!(matches!(i_app.target, LaunchTarget::App { .. }));

    let i_desktop = item_from_dropped_path(&desktop_file);
    assert_eq!(
        i_desktop.target,
        LaunchTarget::App {
            app_id: "foo.desktop".into()
        }
    );
    assert_eq!(i_desktop.name, "Foo");

    let i_portable = item_from_dropped_path(&portable);
    assert!(matches!(i_portable.target, LaunchTarget::Portable { ref path, .. } if path == &portable));

    let i_folder = item_from_dropped_path(&folder);
    assert_eq!(i_folder.target, LaunchTarget::Folder { path: folder.clone() });

    let i_url = item_from_url("https://zed.dev", None);
    assert_eq!(
        i_url.target,
        LaunchTarget::Url {
            url: "https://zed.dev".into()
        }
    );

    // Ensure no source files were moved or modified.
    assert!(app_dir.exists());
    assert!(portable.is_file());
    assert!(desktop_file.is_file());
    assert!(folder.is_dir());
}

#[test]
fn build_launch_plan_returns_target_not_found_for_missing_portable_binary() {
    let dir = tempdir().unwrap();
    let missing = dir.path().join("missing.AppImage");
    let err = build_launch_plan(
        &LaunchTarget::Portable {
            path: missing.clone(),
            args: vec![],
            cwd: None,
            terminal: false,
        },
        HostOs::Linux,
    )
    .unwrap_err();
    assert_eq!(err, LaunchError::TargetNotFound(missing));

    let existing = dir.path().join("run.sh");
    fs::write(&existing, "#!/bin/sh\n").unwrap();
    let plan = build_launch_plan(
        &LaunchTarget::Portable {
            path: existing.clone(),
            args: vec!["--verbose".into()],
            cwd: Some(dir.path().to_path_buf()),
            terminal: false,
        },
        HostOs::Linux,
    )
    .unwrap();
    assert_eq!(plan.program, existing.to_string_lossy());
    assert_eq!(plan.args, vec!["--verbose"]);
    assert_eq!(plan.cwd, Some(dir.path().to_path_buf()));

    let bad_url = build_launch_plan(
        &LaunchTarget::Url {
            url: "javascript:alert(1)".into(),
        },
        HostOs::MacOs,
    )
    .unwrap_err();
    assert!(matches!(bad_url, LaunchError::InvalidUrl(_)));
}

#[test]
fn tilde_paths_terminal_portable_and_empty_cwd_are_handled_cleanly() {
    let fake_home = tempdir().unwrap();
    let proj = fake_home.path().join("Projects");
    fs::create_dir_all(&proj).unwrap();
    let script = fake_home.path().join("tool.sh");
    fs::write(&script, "#!/bin/sh\n").unwrap();

    let known = std::collections::HashSet::new();
    let folder_target = LaunchTarget::Folder {
        path: PathBuf::from("~/Projects"),
    };
    assert_eq!(
        evaluate_target_health_with_home(&folder_target, &known, fake_home.path()),
        TargetHealth::Available
    );
    let folder_plan =
        build_launch_plan_with_home(&folder_target, HostOs::Linux, fake_home.path()).unwrap();
    assert_eq!(folder_plan.program, "xdg-open");
    assert_eq!(folder_plan.args, vec![proj.to_string_lossy().into_owned()]);

    let term_target = LaunchTarget::Portable {
        path: PathBuf::from("~/tool.sh"),
        args: vec!["--run".into()],
        cwd: Some(PathBuf::from("")),
        terminal: true,
    };
    let term_plan =
        build_launch_plan_with_home(&term_target, HostOs::MacOs, fake_home.path()).unwrap();
    assert_eq!(term_plan.program, "/usr/bin/open");
    assert_eq!(term_plan.args[0], "-a");
    assert_eq!(term_plan.args[1], "Terminal");
    assert!(term_plan.cwd.is_none());
}
