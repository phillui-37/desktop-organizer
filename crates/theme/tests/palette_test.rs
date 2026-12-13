use std::collections::BTreeMap;

use desktop_organizer_core::config::{AppConfig, ColorMode};
use desktop_organizer_theme::oklab::{
    clamp_contrast_oklab, contrast_ratio, oklab_to_srgb, srgb_to_oklab,
};
use desktop_organizer_theme::palette::{
    SystemColorHints, WallpaperPalette, extract_palette_from_image_path, extract_palette_from_rgba,
};
use desktop_organizer_theme::resolve::{resolve_theme_adaptive};
use desktop_organizer_theme::schema::{RgbaColor, ThemePack, builtin_dark_theme};
use image::{Rgba, RgbaImage};
use tempfile::tempdir;

#[test]
fn oklab_roundtrip_preserves_srgb_colors() {
    for c in [
        RgbaColor { r: 255, g: 255, b: 255, a: 255 },
        RgbaColor { r: 0, g: 0, b: 0, a: 255 },
        RgbaColor { r: 90, g: 169, b: 255, a: 255 },
        RgbaColor { r: 214, g: 76, b: 120, a: 255 },
    ] {
        let lab = srgb_to_oklab(c);
        let back = oklab_to_srgb(lab, c.a);
        assert!((back.r as i16 - c.r as i16).abs() <= 1);
        assert!((back.g as i16 - c.g as i16).abs() <= 1);
        assert!((back.b as i16 - c.b as i16).abs() <= 1);
    }
}

#[test]
fn contrast_clamping_enforces_wcag_aa_on_extreme_white_and_black_backgrounds() {
    let white = RgbaColor { r: 255, g: 255, b: 255, a: 255 };
    let light_gray = RgbaColor { r: 220, g: 220, b: 220, a: 255 };
    let fixed_on_white = clamp_contrast_oklab(light_gray, white, 4.5);
    assert!(
        contrast_ratio(fixed_on_white, white) >= 4.5,
        "expected >= 4.5 contrast on white, got {}",
        contrast_ratio(fixed_on_white, white)
    );

    let black = RgbaColor { r: 0, g: 0, b: 0, a: 255 };
    let dark_gray = RgbaColor { r: 30, g: 30, b: 30, a: 255 };
    let fixed_on_black = clamp_contrast_oklab(dark_gray, black, 4.5);
    assert!(
        contrast_ratio(fixed_on_black, black) >= 4.5,
        "expected >= 4.5 contrast on black, got {}",
        contrast_ratio(fixed_on_black, black)
    );
}

#[test]
fn palette_extraction_from_white_black_and_colorful_wallpapers_meets_wcag_aa() {
    // Pure white 4x4 wallpaper
    let white_rgba = vec![255u8; 4 * 4 * 4];
    let wp_light = extract_palette_from_rgba(4, 4, &white_rgba, false);
    assert!(contrast_ratio(wp_light.on_surface, wp_light.surface) >= 4.5);
    assert!(contrast_ratio(wp_light.border, wp_light.surface) >= 3.0);

    // Pure black 4x4 wallpaper
    let black_rgba = vec![0u8, 0, 0, 255].repeat(16);
    let wp_dark = extract_palette_from_rgba(4, 4, &black_rgba, true);
    assert!(contrast_ratio(wp_dark.on_surface, wp_dark.surface) >= 4.5);

    // Colorful PNG wallpaper on disk (deep blue background + warm orange sunset strip)
    let dir = tempdir().unwrap();
    let img_path = dir.path().join("sunset.png");
    let mut img = RgbaImage::new(32, 32);
    for y in 0..32 {
        for x in 0..32 {
            let px = if y < 22 {
                Rgba([22, 42, 78, 255])
            } else {
                Rgba([235, 118, 48, 255])
            };
            img.put_pixel(x, y, px);
        }
    }
    img.save(&img_path).unwrap();

    let pal = extract_palette_from_image_path(&img_path, true).unwrap();
    assert!(contrast_ratio(pal.on_surface, pal.surface) >= 4.5);
    // Vibrant orange sunset pixels should influence accent (r > b).
    assert!(pal.accent.r > pal.accent.b, "expected warm accent, got {:?}", pal.accent);

    // Corrupt image returns Err cleanly without panicking.
    let bad_path = dir.path().join("corrupt.png");
    std::fs::write(&bad_path, b"not a valid png").unwrap();
    assert!(extract_palette_from_image_path(&bad_path, true).is_err());
}

#[test]
fn dynamic_theme_expressions_resolve_wallpaper_tokens_system_accent_and_mix() {
    let mut pack: ThemePack = builtin_dark_theme();
    pack.name = "chameleon".into();
    pack.surface_bg = "mix(wallpaper.primary, #121212, 0.50)".into();
    pack.accent = "wallpaper.accent".into();
    pack.text_primary = "wallpaper.on_surface".into();

    let mut themes = BTreeMap::new();
    themes.insert(pack.name.clone(), pack.clone());

    let palette = WallpaperPalette {
        surface: RgbaColor { r: 24, g: 30, b: 44, a: 255 },
        header: RgbaColor { r: 32, g: 40, b: 58, a: 255 },
        primary: RgbaColor { r: 60, g: 120, b: 200, a: 255 },
        accent: RgbaColor { r: 240, g: 130, b: 60, a: 255 },
        border: RgbaColor { r: 120, g: 140, b: 170, a: 255 },
        on_surface: RgbaColor { r: 242, g: 245, b: 250, a: 255 },
        on_surface_muted: RgbaColor { r: 170, g: 182, b: 200, a: 255 },
        is_dark: true,
    };
    let sys = SystemColorHints {
        is_dark: true,
        accent: Some(RgbaColor { r: 10, g: 200, b: 140, a: 255 }),
    };

    let mut cfg = AppConfig::default();
    cfg.color_mode = ColorMode::AutoWallpaper;
    let resolved = resolve_theme_adaptive(&pack, &themes, &cfg, None, Some(&palette), Some(&sys)).unwrap();
    assert_eq!(resolved.accent, palette.accent);
    assert_eq!(resolved.text_primary, palette.on_surface);
    // Mix of (60,120,200) and (18,18,18) at 0.5 -> roughly (39, 69, 109)
    assert!((resolved.surface_bg.r as i16 - 39).abs() <= 2);
    assert!((resolved.surface_bg.g as i16 - 69).abs() <= 2);
    assert!((resolved.surface_bg.b as i16 - 109).abs() <= 2);

    // In SystemAccent mode, built-in theme adopts system accent cleanly.
    cfg.color_mode = ColorMode::SystemAccent;
    let builtin = builtin_dark_theme();
    let sys_resolved =
        resolve_theme_adaptive(&builtin, &themes, &cfg, None, None, Some(&sys)).unwrap();
    assert_eq!(sys_resolved.accent, sys.accent.unwrap());

    // Mid-luminance backgrounds (#808080, #3b82f6) must still meet WCAG AA >= 4.5:1.
    for bg in [
        RgbaColor { r: 128, g: 128, b: 128, a: 255 },
        RgbaColor { r: 59, g: 130, b: 246, a: 255 },
    ] {
        let clamped = clamp_contrast_oklab(RgbaColor { r: 140, g: 140, b: 140, a: 255 }, bg, 4.5);
        assert!(
            contrast_ratio(clamped, bg) >= 4.5,
            "mid-luminance bg {bg:?} contrast was {}",
            contrast_ratio(clamped, bg)
        );
    }

    // Nested mix(...) expressions succeed and NaN weights are rejected.
    let mut nested = builtin_dark_theme();
    nested.name = "nested".into();
    nested.surface_bg = "mix(mix(#ff0000, #0000ff, 0.5), #ffffff, 0.5)".into();
    assert!(resolve_theme_adaptive(&nested, &themes, &cfg, None, None, None).is_ok());
    nested.surface_bg = "mix(#ff0000, #0000ff, NaN)".into();
    assert!(resolve_theme_adaptive(&nested, &themes, &cfg, None, None, None).is_err());
}
