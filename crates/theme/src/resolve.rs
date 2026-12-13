use std::collections::BTreeMap;

use desktop_organizer_core::config::{AppConfig, BlurMode};
use desktop_organizer_core::groups::GroupThemeOverride;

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

/// Resolve a `ThemePack` + global `AppConfig` defaults + optional per-group `GroupThemeOverride`.
pub fn resolve_theme_with_config(
    active: &ThemePack,
    themes: &BTreeMap<String, ThemePack>,
    config: &AppConfig,
    override_cfg: Option<&GroupThemeOverride>,
) -> Result<ResolvedTheme, ThemeError> {
    let mut resolved = resolve_theme(active, themes, override_cfg)?;
    if override_cfg.and_then(|o| o.opacity).is_none() && (active.name == "dark" || active.name == "light") {
        let opacity = config.default_opacity.clamp(0.0, 1.0);
        resolved.opacity = opacity;
        resolved.surface_bg = resolved.surface_bg.with_alpha_f32(opacity);
        resolved.header_bg = resolved.header_bg.with_alpha_f32((opacity + 0.08).min(1.0));
        resolved.blur_mode = config.blur_mode;
    }
    Ok(resolved)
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

    let opacity = override_cfg
        .and_then(|o| o.opacity)
        .unwrap_or(pack.opacity)
        .clamp(0.0, 1.0);

    let base_surface = if let Some(tint) = override_cfg.and_then(|o| o.tint.as_deref()) {
        parse_hex_color(tint)?
    } else {
        parse_hex_color(&pack.surface_bg)?
    };
    let surface_bg = base_surface.with_alpha_f32(opacity);
    let header_bg = parse_hex_color(&pack.header_bg)?.with_alpha_f32((opacity + 0.08).min(1.0));

    Ok(ResolvedTheme {
        surface_bg,
        header_bg,
        border_color: parse_hex_color(&pack.border_color)?,
        text_primary: parse_hex_color(&pack.text_primary)?,
        text_muted: parse_hex_color(&pack.text_muted)?,
        accent: parse_hex_color(&pack.accent)?,
        tag_chip_bg: parse_hex_color(&pack.tag_chip_bg)?,
        corner_radius: pack.corner_radius.max(0.0),
        border_width: pack.border_width.max(0.0),
        opacity,
        blur_mode: pack.blur_mode,
        font_family: pack.font_family.clone(),
        icon_size: pack.icon_size.max(16.0),
        grid_gap: pack.grid_gap.max(0.0),
    })
}
