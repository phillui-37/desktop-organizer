use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use desktop_organizer_core::config::BlurMode;
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct RgbaColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl RgbaColor {
    pub fn to_u32_rgba(self) -> u32 {
        ((self.r as u32) << 24)
            | ((self.g as u32) << 16)
            | ((self.b as u32) << 8)
            | (self.a as u32)
    }

    pub fn with_alpha_f32(mut self, alpha: f32) -> Self {
        let clamped = alpha.clamp(0.0, 1.0);
        self.a = (clamped * 255.0).round() as u8;
        self
    }
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum ThemeError {
    #[error("invalid hex color '{0}' (expected #RRGGBB or #RRGGBBAA)")]
    InvalidColor(String),
}

pub fn parse_hex_color(input: &str) -> Result<RgbaColor, ThemeError> {
    let hex = input
        .trim()
        .strip_prefix('#')
        .ok_or_else(|| ThemeError::InvalidColor(input.to_string()))?;

    if !hex.is_ascii() {
        return Err(ThemeError::InvalidColor(input.to_string()));
    }

    let parse_byte = |slice: &str| {
        u8::from_str_radix(slice, 16).map_err(|_| ThemeError::InvalidColor(input.to_string()))
    };

    match hex.len() {
        6 => Ok(RgbaColor {
            r: parse_byte(&hex[0..2])?,
            g: parse_byte(&hex[2..4])?,
            b: parse_byte(&hex[4..6])?,
            a: 0xff,
        }),
        8 => Ok(RgbaColor {
            r: parse_byte(&hex[0..2])?,
            g: parse_byte(&hex[2..4])?,
            b: parse_byte(&hex[4..6])?,
            a: parse_byte(&hex[6..8])?,
        }),
        _ => Err(ThemeError::InvalidColor(input.to_string())),
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ThemePack {
    pub name: String,
    pub surface_bg: String,
    pub header_bg: String,
    pub border_color: String,
    pub text_primary: String,
    pub text_muted: String,
    pub accent: String,
    pub tag_chip_bg: String,
    pub corner_radius: f32,
    pub border_width: f32,
    pub opacity: f32,
    pub blur_mode: BlurMode,
    pub font_family: String,
    pub icon_size: f32,
    pub grid_gap: f32,
}

pub fn builtin_dark_theme() -> ThemePack {
    ThemePack {
        name: "dark".into(),
        surface_bg: "#141820".into(),
        header_bg: "#1b212c".into(),
        border_color: "#ffffff24".into(),
        text_primary: "#f3f5f8".into(),
        text_muted: "#9aa5b4".into(),
        accent: "#5aa9ff".into(),
        tag_chip_bg: "#263142".into(),
        corner_radius: 12.0,
        border_width: 1.0,
        opacity: 0.80,
        blur_mode: BlurMode::NativeBlur,
        font_family: "sans-serif".into(),
        icon_size: 40.0,
        grid_gap: 10.0,
    }
}

pub fn builtin_light_theme() -> ThemePack {
    ThemePack {
        name: "light".into(),
        surface_bg: "#f6f8fb".into(),
        header_bg: "#e9eef5".into(),
        border_color: "#0f172a1f".into(),
        text_primary: "#111827".into(),
        text_muted: "#4b5563".into(),
        accent: "#2563eb".into(),
        tag_chip_bg: "#dbeafe".into(),
        corner_radius: 12.0,
        border_width: 1.0,
        opacity: 0.84,
        blur_mode: BlurMode::NativeBlur,
        font_family: "sans-serif".into(),
        icon_size: 40.0,
        grid_gap: 10.0,
    }
}

pub fn builtin_frosted_theme() -> ThemePack {
    ThemePack {
        name: "frosted".into(),
        surface_bg: "mix(wallpaper.surface, #ffffff, 0.08)".into(),
        header_bg: "wallpaper.header".into(),
        border_color: "#ffffff33".into(),
        text_primary: "wallpaper.on_surface".into(),
        text_muted: "wallpaper.on_surface_muted".into(),
        accent: "wallpaper.accent".into(),
        tag_chip_bg: "mix(wallpaper.header, wallpaper.accent, 0.20)".into(),
        corner_radius: 14.0,
        border_width: 1.0,
        opacity: 0.72,
        blur_mode: BlurMode::NativeBlur,
        font_family: "sans-serif".into(),
        icon_size: 40.0,
        grid_gap: 10.0,
    }
}

/// Load built-in themes plus any valid user `*.toml` theme packs from `themes_dir`.
/// Broken user theme files are skipped without crashing startup.
pub fn load_theme_packs(themes_dir: &Path) -> BTreeMap<String, ThemePack> {
    let mut map = BTreeMap::new();
    let dark = builtin_dark_theme();
    let light = builtin_light_theme();
    let frosted = builtin_frosted_theme();
    map.insert(dark.name.clone(), dark);
    map.insert(light.name.clone(), light);
    map.insert(frosted.name.clone(), frosted);

    let Ok(entries) = fs::read_dir(themes_dir) else {
        return map;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("toml") {
            continue;
        }
        let Ok(raw) = fs::read_to_string(&path) else {
            continue;
        };
        if let Ok(pack) = toml::from_str::<ThemePack>(&raw) {
            map.insert(pack.name.clone(), pack);
        }
    }
    map
}
