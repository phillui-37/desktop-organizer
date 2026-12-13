use crate::schema::RgbaColor;

/// Perceptual Oklab color (`l` in 0..=1, `a`/`b` chromaticity axes).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Oklab {
    pub l: f32,
    pub a: f32,
    pub b: f32,
}

impl Oklab {
    pub fn chroma(self) -> f32 {
        (self.a * self.a + self.b * self.b).sqrt()
    }
}

fn srgb_channel_to_linear(c: u8) -> f32 {
    let x = c as f32 / 255.0;
    if x <= 0.04045 {
        x / 12.92
    } else {
        ((x + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_to_srgb_channel(x: f32) -> u8 {
    let clamped = x.clamp(0.0, 1.0);
    let s = if clamped <= 0.0031308 {
        12.92 * clamped
    } else {
        1.055 * clamped.powf(1.0 / 2.4) - 0.055
    };
    (s.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// Convert sRGB `RgbaColor` into Björn Ottosson's perceptual Oklab color space.
pub fn srgb_to_oklab(color: RgbaColor) -> Oklab {
    let r = srgb_channel_to_linear(color.r);
    let g = srgb_channel_to_linear(color.g);
    let b = srgb_channel_to_linear(color.b);

    let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
    let m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
    let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();

    Oklab {
        l: 0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s,
        a: 1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s,
        b: 0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s,
    }
}

/// Convert perceptual Oklab back to clamped sRGB.
pub fn oklab_to_srgb(lab: Oklab, alpha: u8) -> RgbaColor {
    let l_ = lab.l + 0.3963377774 * lab.a + 0.2158037573 * lab.b;
    let m_ = lab.l - 0.1055613458 * lab.a - 0.0638541728 * lab.b;
    let s_ = lab.l - 0.0894841775 * lab.a - 1.2914855480 * lab.b;

    let l = l_ * l_ * l_;
    let m = m_ * m_ * m_;
    let s = s_ * s_ * s_;

    let r = 4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s;
    let g = -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s;
    let b = -0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s;

    RgbaColor {
        r: linear_to_srgb_channel(r),
        g: linear_to_srgb_channel(g),
        b: linear_to_srgb_channel(b),
        a: alpha,
    }
}

/// WCAG 2.1 relative luminance (`0.0..=1.0`).
pub fn relative_luminance(c: RgbaColor) -> f32 {
    0.2126 * srgb_channel_to_linear(c.r)
        + 0.7152 * srgb_channel_to_linear(c.g)
        + 0.0722 * srgb_channel_to_linear(c.b)
}

/// WCAG 2.1 contrast ratio (`1.0..=21.0`).
pub fn contrast_ratio(fg: RgbaColor, bg: RgbaColor) -> f32 {
    let l1 = relative_luminance(fg);
    let l2 = relative_luminance(bg);
    let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
    (hi + 0.05) / (lo + 0.05)
}

/// Adjust foreground lightness in Oklab space until `contrast_ratio(fg, bg) >= min_ratio`.
pub fn clamp_contrast_oklab(fg: RgbaColor, bg: RgbaColor, min_ratio: f32) -> RgbaColor {
    if contrast_ratio(fg, bg) >= min_ratio {
        return fg;
    }

    let base_lab = srgb_to_oklab(fg);
    let white = RgbaColor {
        r: 255,
        g: 255,
        b: 255,
        a: fg.a,
    };
    let black = RgbaColor {
        r: 0,
        g: 0,
        b: 0,
        a: fg.a,
    };
    // Compare achievable contrast against pure white vs pure black (exact WCAG crossover L ≈ 0.1791)
    // so mid-luminance backgrounds (e.g. #808080) always achieve >= 4.5:1.
    let go_lighter = contrast_ratio(white, bg) >= contrast_ratio(black, bg);

    // Binary search lightness toward white (1.0) or black (0.0) while gently attenuating
    // chroma near extremes so sRGB gamut clipping stays smooth.
    let mut lo_t = 0.0f32;
    let mut hi_t = 1.0f32;
    let mut best = if go_lighter { white } else { black };

    for _ in 0..18 {
        let mid = 0.5 * (lo_t + hi_t);
        let target_l = if go_lighter {
            base_lab.l + (1.0 - base_lab.l) * mid
        } else {
            base_lab.l * (1.0 - mid)
        };
        let chroma_scale = (1.0 - mid * 0.75).max(0.0);
        let candidate = oklab_to_srgb(
            Oklab {
                l: target_l,
                a: base_lab.a * chroma_scale,
                b: base_lab.b * chroma_scale,
            },
            fg.a,
        );
        if contrast_ratio(candidate, bg) >= min_ratio {
            best = candidate;
            hi_t = mid;
        } else {
            lo_t = mid;
        }
    }

    best
}

/// Linearly blend two sRGB colors by `t` (`0.0` = `a`, `1.0` = `b`).
pub fn mix_srgb(a: RgbaColor, b: RgbaColor, t: f32) -> RgbaColor {
    let t = t.clamp(0.0, 1.0);
    let inv = 1.0 - t;
    RgbaColor {
        r: (a.r as f32 * inv + b.r as f32 * t).round() as u8,
        g: (a.g as f32 * inv + b.g as f32 * t).round() as u8,
        b: (a.b as f32 * inv + b.b as f32 * t).round() as u8,
        a: (a.a as f32 * inv + b.a as f32 * t).round() as u8,
    }
}
