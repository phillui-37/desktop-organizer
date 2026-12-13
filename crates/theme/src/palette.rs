use std::path::Path;

use image::imageops::FilterType;
use thiserror::Error;

use crate::oklab::{Oklab, clamp_contrast_oklab, oklab_to_srgb, srgb_to_oklab};
use crate::schema::RgbaColor;

/// System dark/light and OS accent hints (macOS `NSAppearance`/`NSColor`, Linux XDG Portal).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct SystemColorHints {
    pub is_dark: bool,
    pub accent: Option<RgbaColor>,
}

/// Perceptually balanced palette derived from the active desktop wallpaper with WCAG AA
/// contrast guarantees (`>= 4.5:1` primary text, `>= 3.0:1` UI border/chrome).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct WallpaperPalette {
    pub surface: RgbaColor,
    pub header: RgbaColor,
    pub primary: RgbaColor,
    pub accent: RgbaColor,
    pub border: RgbaColor,
    pub on_surface: RgbaColor,
    pub on_surface_muted: RgbaColor,
    pub is_dark: bool,
}

#[derive(Debug, Error)]
pub enum PaletteError {
    #[error("failed to load wallpaper image: {0}")]
    Image(#[from] image::ImageError),
}

/// Extract a wallpaper palette from raw RGBA8 bytes (fast Oklab quantization + WCAG clamping).
pub fn extract_palette_from_rgba(
    width: u32,
    height: u32,
    rgba: &[u8],
    prefer_dark: bool,
) -> WallpaperPalette {
    let pixel_count = (width as usize).saturating_mul(height as usize);
    let mut sum_l = 0.0f64;
    let mut sum_a = 0.0f64;
    let mut sum_b = 0.0f64;
    let mut samples = 0usize;

    // Track the most vibrant Oklab hue bucket (weighted by chroma * non-extreme lightness).
    let mut best_accent_score = -1.0f32;
    let mut best_accent = Oklab {
        l: 0.65,
        a: 0.0,
        b: -0.10,
    };

    let limit = rgba.len().min(pixel_count.saturating_mul(4));
    for chunk in rgba[..limit].chunks_exact(4) {
        if chunk[3] < 32 {
            continue;
        }
        let lab = srgb_to_oklab(RgbaColor {
            r: chunk[0],
            g: chunk[1],
            b: chunk[2],
            a: 255,
        });
        sum_l += lab.l as f64;
        sum_a += lab.a as f64;
        sum_b += lab.b as f64;
        samples += 1;

        let chroma = lab.chroma();
        let mid_lightness_weight = 1.0 - (lab.l - 0.55).abs().min(0.55);
        let score = chroma * (0.4 + mid_lightness_weight);
        if chroma > 0.04 && score > best_accent_score {
            best_accent_score = score;
            best_accent = lab;
        }
    }

    let mean = if samples > 0 {
        Oklab {
            l: (sum_l / samples as f64) as f32,
            a: (sum_a / samples as f64) as f32,
            b: (sum_b / samples as f64) as f32,
        }
    } else {
        Oklab {
            l: if prefer_dark { 0.22 } else { 0.90 },
            a: 0.0,
            b: 0.0,
        }
    };

    let primary = oklab_to_srgb(mean, 255);

    // Derive calm tinted surface & header in Oklab space according to dark/light preference.
    let tint_scale = 0.35f32;
    let (surface_l, header_l, raw_text_l, raw_muted_l, raw_border_l) = if prefer_dark {
        (0.20f32, 0.25f32, 0.95f32, 0.74f32, 0.56f32)
    } else {
        (0.95f32, 0.90f32, 0.18f32, 0.42f32, 0.52f32)
    };

    let surface = oklab_to_srgb(
        Oklab {
            l: surface_l,
            a: mean.a * tint_scale,
            b: mean.b * tint_scale,
        },
        255,
    );
    let header = oklab_to_srgb(
        Oklab {
            l: header_l,
            a: mean.a * tint_scale,
            b: mean.b * tint_scale,
        },
        255,
    );

    let raw_accent = if best_accent_score > 0.0 {
        oklab_to_srgb(
            Oklab {
                l: if prefer_dark {
                    best_accent.l.clamp(0.62, 0.80)
                } else {
                    best_accent.l.clamp(0.40, 0.58)
                },
                a: best_accent.a,
                b: best_accent.b,
            },
            255,
        )
    } else if prefer_dark {
        RgbaColor {
            r: 90,
            g: 169,
            b: 255,
            a: 255,
        }
    } else {
        RgbaColor {
            r: 37,
            g: 99,
            b: 235,
            a: 255,
        }
    };

    let accent = clamp_contrast_oklab(raw_accent, surface, 3.0);
    let on_surface = clamp_contrast_oklab(
        oklab_to_srgb(
            Oklab {
                l: raw_text_l,
                a: mean.a * 0.08,
                b: mean.b * 0.08,
            },
            255,
        ),
        surface,
        4.5,
    );
    let on_surface_muted = clamp_contrast_oklab(
        oklab_to_srgb(
            Oklab {
                l: raw_muted_l,
                a: mean.a * 0.12,
                b: mean.b * 0.12,
            },
            255,
        ),
        surface,
        3.0,
    );
    let border = clamp_contrast_oklab(
        oklab_to_srgb(
            Oklab {
                l: raw_border_l,
                a: mean.a * 0.25,
                b: mean.b * 0.25,
            },
            255,
        ),
        surface,
        3.0,
    );

    WallpaperPalette {
        surface,
        header,
        primary,
        accent,
        border,
        on_surface,
        on_surface_muted,
        is_dark: prefer_dark,
    }
}

/// Load a wallpaper image from disk, downsample to <= 128x128 for fast extraction (<10 ms),
/// and return its perceptual Oklab palette.
pub fn extract_palette_from_image_path(
    path: &Path,
    prefer_dark: bool,
) -> Result<WallpaperPalette, PaletteError> {
    let img = image::open(path)?;
    let thumb = img.resize(128, 128, FilterType::Triangle).to_rgba8();
    Ok(extract_palette_from_rgba(
        thumb.width(),
        thumb.height(),
        thumb.as_raw(),
        prefer_dark,
    ))
}
