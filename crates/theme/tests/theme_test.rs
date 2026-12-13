use std::fs;

use desktop_organizer_core::config::BlurMode;
use desktop_organizer_core::groups::GroupThemeOverride;
use desktop_organizer_theme::resolve::resolve_theme;
use desktop_organizer_theme::schema::{
    RgbaColor, ThemeError, ThemePack, builtin_dark_theme, load_theme_packs, parse_hex_color,
};
use tempfile::tempdir;

#[test]
fn parse_hex_color_supports_rgb_and_rgba_and_rejects_malformed() {
    assert_eq!(
        parse_hex_color("#1a2b3c").unwrap(),
        RgbaColor {
            r: 0x1a,
            g: 0x2b,
            b: 0x3c,
            a: 0xff
        }
    );
    assert_eq!(
        parse_hex_color("#1a2b3c80").unwrap(),
        RgbaColor {
            r: 0x1a,
            g: 0x2b,
            b: 0x3c,
            a: 0x80
        }
    );
    assert!(matches!(
        parse_hex_color("not-a-color"),
        Err(ThemeError::InvalidColor(_))
    ));
    assert!(matches!(
        parse_hex_color("#12345"),
        Err(ThemeError::InvalidColor(_))
    ));
    // Regression: multi-byte UTF-8 strings with byte length 6 or 8 must not panic on slicing.
    assert!(matches!(
        parse_hex_color("#中中"),
        Err(ThemeError::InvalidColor(_))
    ));
    assert!(matches!(
        parse_hex_color("#ééé"),
        Err(ThemeError::InvalidColor(_))
    ));
    assert!(matches!(
        parse_hex_color("#🎨🎨"),
        Err(ThemeError::InvalidColor(_))
    ));
}

#[test]
fn resolve_theme_applies_group_opacity_override_and_clamps_to_unit_interval() {
    let dir = tempdir().unwrap();
    let themes = load_theme_packs(dir.path());
    let active = builtin_dark_theme();

    let high = resolve_theme(
        &active,
        &themes,
        Some(&GroupThemeOverride {
            theme: None,
            opacity: Some(1.5),
            tint: None,
        }),
    )
    .unwrap();
    assert!((high.opacity - 1.0).abs() < f32::EPSILON);
    assert_eq!(high.surface_bg.a, 255);

    let low = resolve_theme(
        &active,
        &themes,
        Some(&GroupThemeOverride {
            theme: None,
            opacity: Some(-0.2),
            tint: None,
        }),
    )
    .unwrap();
    assert!((low.opacity - 0.0).abs() < f32::EPSILON);
    assert_eq!(low.surface_bg.a, 0);
}

#[test]
fn resolve_theme_switches_pack_when_group_specifies_theme_override() {
    let dir = tempdir().unwrap();
    let custom = ThemePack {
        name: "nord-glass".into(),
        surface_bg: "#2e3440cc".into(),
        header_bg: "#3b4252e0".into(),
        border_color: "#88c0d066".into(),
        text_primary: "#eceff4".into(),
        text_muted: "#d8dee9".into(),
        accent: "#88c0d0".into(),
        tag_chip_bg: "#4c566a".into(),
        corner_radius: 14.0,
        border_width: 1.0,
        opacity: 0.75,
        blur_mode: BlurMode::SolidAlpha,
        font_family: "Inter".into(),
        icon_size: 40.0,
        grid_gap: 10.0,
    };
    fs::write(
        dir.path().join("nord-glass.toml"),
        toml::to_string_pretty(&custom).unwrap(),
    )
    .unwrap();

    let themes = load_theme_packs(dir.path());
    let resolved = resolve_theme(
        &builtin_dark_theme(),
        &themes,
        Some(&GroupThemeOverride {
            theme: Some("nord-glass".into()),
            opacity: None,
            tint: None,
        }),
    )
    .unwrap();
    assert_eq!(resolved.accent, parse_hex_color("#88c0d0").unwrap());
    assert_eq!(resolved.blur_mode, BlurMode::SolidAlpha);
    assert!((resolved.corner_radius - 14.0).abs() < f32::EPSILON);
}

#[test]
fn load_theme_packs_always_provides_builtins_and_ignores_broken_user_theme_file() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("broken.toml"), "name = [invalid").unwrap();

    let themes = load_theme_packs(dir.path());
    assert!(themes.contains_key("dark"));
    assert!(themes.contains_key("light"));
    assert!(!themes.contains_key("broken"));
}
