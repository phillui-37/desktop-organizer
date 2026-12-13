use std::fs;
use std::path::PathBuf;

use desktop_organizer_core::catalog::CatalogEntry;
use desktop_organizer_core::groups::LaunchTarget;
use desktop_organizer_core::icons::{
    is_supported_icon_file, item_monogram, resolve_icon_path_with_dirs,
};
use desktop_organizer_core::paths::HostOs;
use tempfile::tempdir;

#[test]
fn linux_icon_resolver_finds_hicolor_and_direct_paths_and_skips_unsupported() {
    let dir = tempdir().unwrap();
    let icon_root = dir.path().join("icons");
    let hicolor = icon_root.join("hicolor/128x128/apps");
    fs::create_dir_all(&hicolor).unwrap();
    let firefox_png = hicolor.join("firefox.png");
    fs::write(&firefox_png, b"fake-png").unwrap();

    let catalog = vec![CatalogEntry {
        app_id: "firefox.desktop".into(),
        name: "Firefox".into(),
        icon: Some("firefox".into()),
        categories: vec![],
        source_path: dir.path().join("firefox.desktop"),
    }];

    let found = resolve_icon_path_with_dirs(
        None,
        &LaunchTarget::App {
            app_id: "firefox.desktop".into(),
        },
        &catalog,
        HostOs::Linux,
        dir.path(),
        &[icon_root],
    );
    assert_eq!(found, Some(firefox_png));

    // Direct tilde-expanded PNG path works.
    let custom = dir.path().join("custom.png");
    fs::write(&custom, b"png").unwrap();
    let direct = resolve_icon_path_with_dirs(
        Some("~/custom.png"),
        &LaunchTarget::Url {
            url: "https://example.com".into(),
        },
        &[],
        HostOs::Linux,
        dir.path(),
        &[],
    );
    assert_eq!(direct, Some(custom));

    assert!(is_supported_icon_file(&PathBuf::from("a.PNG")));
    assert!(!is_supported_icon_file(&PathBuf::from("a.icns")));
}

#[test]
fn macos_icon_resolver_and_unicode_monogram_fallback() {
    let dir = tempdir().unwrap();
    let bundle = dir.path().join("MyApp.app");
    let res = bundle.join("Contents/Resources");
    fs::create_dir_all(&res).unwrap();
    let app_png = res.join("AppIcon.png");
    fs::write(&app_png, b"png").unwrap();

    let catalog = vec![CatalogEntry {
        app_id: "com.example.myapp".into(),
        name: "MyApp".into(),
        icon: Some("AppIcon.icns".into()),
        categories: vec![],
        source_path: bundle,
    }];

    let found = resolve_icon_path_with_dirs(
        None,
        &LaunchTarget::App {
            app_id: "com.example.myapp".into(),
        },
        &catalog,
        HostOs::MacOs,
        dir.path(),
        &[],
    );
    assert_eq!(found, Some(app_png));

    assert_eq!(
        item_monogram("筆記工具", &LaunchTarget::Folder { path: PathBuf::from("/tmp") }),
        ("DIR", "筆".to_string())
    );
    assert_eq!(
        item_monogram("rust docs", &LaunchTarget::Url { url: "https://rust-lang.org".into() }),
        ("WEB", "R".to_string())
    );
}
