use std::path::PathBuf;

use desktop_organizer_platform::appearance::{
    decode_file_uri, parse_gdbus_portal_accent, parse_gnome_gsettings_uri, parse_hyprpaper_conf,
    parse_kde_plasma_appletsrc, parse_macos_accent_code, parse_portal_accent_rgb,
    parse_portal_color_scheme, parse_swww_query, resolve_kde_wallpaper_path,
};
use desktop_organizer_theme::schema::RgbaColor;
use tempfile::tempdir;

#[test]
fn gnome_uri_decodes_quotes_and_percent_encoded_spaces() {
    let raw = "'file:///home/user/Pictures/My%20Sunset%20Wall.png'\n";
    assert_eq!(
        parse_gnome_gsettings_uri(raw),
        Some(PathBuf::from("/home/user/Pictures/My Sunset Wall.png"))
    );
    assert_eq!(decode_file_uri("   "), None);
}

#[test]
fn kde_plasma_appletsrc_extracts_wallpaper_image_path() {
    let cfg = r#"
[Containments][1]
activityId=abc
wallpaperplugin=org.kde.image

[Containments][1][Wallpaper][org.kde.image][General]
Image=file:///usr/share/wallpapers/Next/contents/images/2560x1440.png
SlidePaths=/usr/share/wallpapers
"#;
    assert_eq!(
        parse_kde_plasma_appletsrc(cfg),
        Some(PathBuf::from(
            "/usr/share/wallpapers/Next/contents/images/2560x1440.png"
        ))
    );
}

#[test]
fn wlroots_swww_and_hyprpaper_parsers_extract_paths() {
    let swww = "DP-1: 2560x1440, scale: 1, currently displaying: image: /home/u/walls/night.jpg\n";
    assert_eq!(
        parse_swww_query(swww),
        Some(PathBuf::from("/home/u/walls/night.jpg"))
    );

    let hypr = "# comment\nwallpaper_foo = ignored\npreload = ~/walls/day.png\nwallpaper = DP-1,contain:~/walls/day.png\n";
    assert_eq!(
        parse_hyprpaper_conf(hypr),
        Some(PathBuf::from("~/walls/day.png"))
    );
}

#[test]
fn xdg_portal_color_scheme_and_accent_parsers_validate_bounds() {
    assert_eq!(parse_portal_color_scheme(1), Some(true));
    assert_eq!(parse_portal_color_scheme(2), Some(false));
    assert_eq!(parse_portal_color_scheme(0), None);

    assert_eq!(
        parse_portal_accent_rgb(0.2, 0.5, 1.0),
        Some(RgbaColor {
            r: 51,
            g: 128,
            b: 255,
            a: 255
        })
    );
    assert_eq!(parse_portal_accent_rgb(1.5, 0.0, 0.0), None);
    assert_eq!(parse_portal_accent_rgb(f64::NAN, 0.0, 0.0), None);

    // GLib gdbus tuple with scientific notation must parse cleanly.
    let gdbus_sci = "(<(1.5e-05, 0.5, 1.0)>,)\n";
    assert_eq!(
        parse_gdbus_portal_accent(gdbus_sci),
        Some(RgbaColor {
            r: 0,
            g: 128,
            b: 255,
            a: 255
        })
    );
    assert_eq!(
        parse_macos_accent_code("4\n"),
        Some(RgbaColor {
            r: 0,
            g: 122,
            b: 255,
            a: 255
        })
    );
}

#[test]
fn kde_wallpaper_package_dir_resolves_dark_and_light_images() {
    let dir = tempdir().unwrap();
    let pkg = dir.path().join("Next");
    std::fs::create_dir_all(pkg.join("contents/images")).unwrap();
    std::fs::create_dir_all(pkg.join("contents/images_dark")).unwrap();
    let light_img = pkg.join("contents/images/2560x1440.png");
    let dark_img = pkg.join("contents/images_dark/2560x1440.png");
    std::fs::write(&light_img, b"light-bytes").unwrap();
    std::fs::write(&dark_img, b"dark-bytes").unwrap();

    assert_eq!(resolve_kde_wallpaper_path(&pkg, true), Some(dark_img));
    assert_eq!(resolve_kde_wallpaper_path(&pkg, false), Some(light_img));
}
