use std::fs;

use desktop_organizer_core::config::{load_toml_or_default, save_toml_atomic};
use desktop_organizer_core::groups::{GroupVisibility, LaunchTarget};
use desktop_organizer_core::inbox::{
    DESKTOP_INBOX_GROUP_ID, DesktopInboxState, inbox_entry_key, is_ignored_desktop_entry,
    project_desktop_inbox,
};
use tempfile::tempdir;

#[test]
fn desktop_inbox_projects_non_destructively_and_skips_dotfiles() {
    let dir = tempdir().unwrap();
    let desktop = dir.path().join("Desktop");
    fs::create_dir_all(&desktop).unwrap();

    fs::write(desktop.join(".DS_Store"), b"mac-meta").unwrap();
    fs::write(desktop.join(".localized"), b"").unwrap();
    fs::write(desktop.join(".directory"), b"[Desktop Entry]").unwrap();
    fs::write(desktop.join("desktop.ini"), b"[.ShellClassInfo]").unwrap();
    fs::write(desktop.join("notes.md"), b"# Notes").unwrap();
    fs::write(desktop.join("tool.AppImage"), b"bin").unwrap();
    fs::create_dir_all(desktop.join("Projects")).unwrap();

    let mut state = DesktopInboxState::default();
    state.set_tags("notes.md", &["#Writing".into(), "work".into(), "WORK".into()]);
    state.hide_file("tool.AppImage");

    let projected = project_desktop_inbox(&desktop, &state);
    assert_eq!(projected.id, DESKTOP_INBOX_GROUP_ID);
    assert_eq!(projected.visibility, GroupVisibility::Normal);

    let names: Vec<&str> = projected.items.iter().map(|i| i.name.as_str()).collect();
    assert_eq!(names, vec!["notes.md", "Projects"]);
    assert_eq!(projected.items[0].tags, vec!["writing", "work"]);
    assert!(matches!(
        projected.items[1].target,
        LaunchTarget::Folder { .. }
    ));

    // All real files on disk remain completely untouched (including hidden ones).
    assert!(desktop.join(".DS_Store").is_file());
    assert!(desktop.join("tool.AppImage").is_file());
    assert!(desktop.join("notes.md").is_file());
    assert!(desktop.join("Projects").is_dir());

    assert!(is_ignored_desktop_entry(".DS_Store"));
    assert!(is_ignored_desktop_entry(".directory"));
    assert!(is_ignored_desktop_entry("Thumbs.db"));
    assert!(!is_ignored_desktop_entry("notes.md"));
}

#[test]
fn desktop_state_toml_roundtrips_and_syncs_item_tags() {
    let dir = tempdir().unwrap();
    let desktop = dir.path().join("Desktop");
    fs::create_dir_all(&desktop).unwrap();
    fs::write(desktop.join("report.pdf"), b"%PDF").unwrap();

    let mut state = DesktopInboxState::default();
    let mut group = project_desktop_inbox(&desktop, &state);
    assert_eq!(inbox_entry_key(&group.items[0]).as_deref(), Some("report.pdf"));

    group.items[0].tags.push("#Finance".into());
    state.sync_tags_from_group(&group);

    let state_path = dir.path().join("desktop-state.toml");
    save_toml_atomic(&state_path, &state).unwrap();
    let reloaded: DesktopInboxState = load_toml_or_default(&state_path).unwrap();
    assert_eq!(
        reloaded.tags.get("report.pdf"),
        Some(&vec!["finance".to_string()])
    );

    // Regression: .app bundle tag persistence uses consistent keys across sync and projection.
    let app_bundle = desktop.join("Demo.app");
    fs::create_dir_all(app_bundle.join("Contents")).unwrap();
    fs::write(
        app_bundle.join("Contents/Info.plist"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
  <key>CFBundleIdentifier</key><string>com.example.demo</string>
  <key>CFBundleName</key><string>Demo</string>
</dict></plist>"#,
    )
    .unwrap();
    let mut app_group = project_desktop_inbox(&desktop, &state);
    let demo = app_group
        .items
        .iter_mut()
        .find(|i| i.name == "Demo")
        .expect("Demo.app projected");
    demo.tags.push("#Tool".into());
    state.sync_tags_from_group(&app_group);
    let reprojected = project_desktop_inbox(&desktop, &state);
    let demo_again = reprojected
        .items
        .iter()
        .find(|i| i.name == "Demo")
        .expect("Demo.app re-projected");
    assert_eq!(demo_again.tags, vec!["tool"]);
}
