use std::collections::BTreeMap;

use desktop_organizer_core::config::{AppConfig, BlurMode, ColorMode};
use desktop_organizer_core::groups::GroupThemeOverride;

use crate::oklab::{clamp_contrast_oklab, mix_srgb};
use crate::palette::{SystemColorHints, WallpaperPalette};
use crate::schema::{RgbaColor, ThemeError, ThemePack, parse_hex_color};

#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedTheme {
    pub surface_bg: RgbaColor,
    pub header_bg: RgbaColor,
    pub border_color: RgbaColor,
    pub text_primary: RgbaColor,
    pub text_muted: RgbaColor,
    pub accent: RgbaColor,
    pub tag_chip_bg: RgbaColor,
    pub corner_radius: f32,
    pub border_width: f32,
    pub opacity: f32,
    pub blur_mode: BlurMode,
    pub font_family: String,
    pub icon_size: f32,
    pub grid_gap: f32,
}

fn split_top_level_commas(input: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth = 0usize;
    let mut start = 0usize;
    for (idx, ch) in input.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                parts.push(input[start..idx].trim());
                start = idx + 1;
            }
            _ => {}
        }
    }
    parts.push(input[start..].trim());
    parts
}

fn eval_color_expr(
    expr: &str,
    palette: Option<&WallpaperPalette>,
    sys: Option<&SystemColorHints>,
) -> Result<RgbaColor, ThemeError> {
    let trimmed = expr.trim();
    if trimmed.starts_with('#') {
        return parse_hex_color(trimmed);
    }

    if let Some(inner) = trimmed.strip_prefix("mix(").and_then(|s| s.strip_suffix(')')) {
        let parts = split_top_level_commas(inner);
        if parts.len() == 3 {
            let c1 = eval_color_expr(parts[0], palette, sys)?;
            let c2 = eval_color_expr(parts[1], palette, sys)?;
            let t: f32 = parts[2]
                .parse()
                .map_err(|_| ThemeError::InvalidColor(expr.to_string()))?;
            if !t.is_finite() {
                return Err(ThemeError::InvalidColor(expr.to_string()));
            }
            return Ok(mix_srgb(c1, c2, t));
        }
        return Err(ThemeError::InvalidColor(expr.to_string()));
    }

    match trimmed {
        "wallpaper.surface" => Ok(palette
            .map(|p| p.surface)
            .unwrap_or(RgbaColor { r: 20, g: 24, b: 32, a: 255 })),
        "wallpaper.header" => Ok(palette
            .map(|p| p.header)
            .unwrap_or(RgbaColor { r: 27, g: 33, b: 44, a: 255 })),
        "wallpaper.primary" => Ok(palette
            .map(|p| p.primary)
            .unwrap_or(RgbaColor { r: 44, g: 64, b: 96, a: 255 })),
        "wallpaper.accent" => Ok(palette
            .map(|p| p.accent)
            .unwrap_or(RgbaColor { r: 90, g: 169, b: 255, a: 255 })),
        "wallpaper.border" => Ok(palette
            .map(|p| p.border)
            .unwrap_or(RgbaColor { r: 120, g: 132, b: 150, a: 255 })),
        "wallpaper.on_surface" => Ok(palette
            .map(|p| p.on_surface)
            .unwrap_or(RgbaColor { r: 243, g: 245, b: 248, a: 255 })),
        "wallpaper.on_surface_muted" => Ok(palette
            .map(|p| p.on_surface_muted)
            .unwrap_or(RgbaColor { r: 154, g: 165, b: 180, a: 255 })),
        "system.accent" => Ok(sys
            .and_then(|s| s.accent)
            .unwrap_or(RgbaColor { r: 90, g: 169, b: 255, a: 255 })),
        _ => Err(ThemeError::InvalidColor(expr.to_string())),
    }
}

/// Resolve a `ThemePack` + global `AppConfig` + optional per-group override + live
/// wallpaper palette and OS appearance/accent hints.
pub fn resolve_theme_adaptive(
    active: &ThemePack,
    themes: &BTreeMap<String, ThemePack>,
    config: &AppConfig,
    override_cfg: Option<&GroupThemeOverride>,
    palette: Option<&WallpaperPalette>,
    sys: Option<&SystemColorHints>,
) -> Result<ResolvedTheme, ThemeError> {
    let pack = override_cfg
        .and_then(|o| o.theme.as_deref())
        .and_then(|name| themes.get(name))
        .unwrap_or(active);

    let is_builtin = matches!(pack.name.as_str(), "dark" | "light" | "frosted");
    let opacity = override_cfg
        .and_then(|o| o.opacity)
        .unwrap_or(if is_builtin {
            config.default_opacity
        } else {
            pack.opacity
        })
        .clamp(0.0, 1.0);

    let blur_mode = if is_builtin {
        config.blur_mode
    } else {
        pack.blur_mode
    };

    let mut surface_opaque = if let Some(tint) = override_cfg.and_then(|o| o.tint.as_deref()) {
        eval_color_expr(tint, palette, sys)?
    } else {
        eval_color_expr(&pack.surface_bg, palette, sys)?
    };
    let mut header_opaque = eval_color_expr(&pack.header_bg, palette, sys)?;
    let mut border_color = eval_color_expr(&pack.border_color, palette, sys)?;
    let mut text_primary = eval_color_expr(&pack.text_primary, palette, sys)?;
    let mut text_muted = eval_color_expr(&pack.text_muted, palette, sys)?;
    let mut accent = eval_color_expr(&pack.accent, palette, sys)?;
    let mut tag_chip_bg = eval_color_expr(&pack.tag_chip_bg, palette, sys)?;

    // When using built-in themes, automatically adapt to wallpaper or OS accent per ColorMode.
    if is_builtin {
        match config.color_mode {
            ColorMode::AutoWallpaper => {
                if let Some(pal) = palette {
                    if override_cfg.and_then(|o| o.tint.as_deref()).is_none() {
                        surface_opaque = pal.surface;
                    }
                    header_opaque = pal.header;
                    border_color = pal.border.with_alpha_f32(0.45);
                    text_primary = clamp_contrast_oklab(pal.on_surface, surface_opaque, 4.5);
                    text_muted = clamp_contrast_oklab(pal.on_surface_muted, surface_opaque, 3.0);
                    accent = clamp_contrast_oklab(pal.accent, surface_opaque, 3.0);
                    tag_chip_bg = mix_srgb(pal.header, accent, 0.18);
                }
            }
            ColorMode::SystemAccent => {
                if let Some(sys_accent) = sys.and_then(|s| s.accent) {
                    accent = clamp_contrast_oklab(sys_accent, surface_opaque, 3.0);
                    tag_chip_bg = mix_srgb(header_opaque, accent, 0.22);
                }
            }
            ColorMode::Static => {}
        }
    }

    Ok(ResolvedTheme {
        surface_bg: surface_opaque.with_alpha_f32(opacity),
        header_bg: header_opaque.with_alpha_f32((opacity + 0.08).min(1.0)),
        border_color,
        text_primary,
        text_muted,
        accent,
        tag_chip_bg,
        corner_radius: pack.corner_radius.max(0.0),
        border_width: pack.border_width.max(0.0),
        opacity,
        blur_mode,
        font_family: pack.font_family.clone(),
        icon_size: pack.icon_size.max(16.0),
        grid_gap: pack.grid_gap.max(0.0),
    })
}

/// Resolve a `ThemePack` + global `AppConfig` defaults + optional per-group `GroupThemeOverride`.
pub fn resolve_theme_with_config(
    active: &ThemePack,
    themes: &BTreeMap<String, ThemePack>,
    config: &AppConfig,
    override_cfg: Option<&GroupThemeOverride>,
) -> Result<ResolvedTheme, ThemeError> {
    resolve_theme_adaptive(active, themes, config, override_cfg, None, None)
}

/// Resolve a `ThemePack` + optional per-group `GroupThemeOverride` into concrete RGBA colors.
pub fn resolve_theme(
    active: &ThemePack,
    themes: &BTreeMap<String, ThemePack>,
    override_cfg: Option<&GroupThemeOverride>,
) -> Result<ResolvedTheme, ThemeError> {
    let pack = override_cfg
        .and_then(|o| o.theme.as_deref())
        .and_then(|name| themes.get(name))
        .unwrap_or(active);
    let mut cfg = AppConfig::default();
    cfg.color_mode = ColorMode::Static;
    cfg.default_opacity = pack.opacity;
    cfg.blur_mode = pack.blur_mode;
    resolve_theme_adaptive(active, themes, &cfg, override_cfg, None, None)
}
