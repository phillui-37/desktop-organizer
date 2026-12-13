use std::io::Cursor;
use std::path::Path;

use image::imageops::{FilterType, blur, crop_imm};
use image::{ImageFormat, Rgba, RgbaImage};

use crate::schema::RgbaColor;

/// Load a wallpaper image into RGBA8, downsampling very large (>1920px) images so
/// in-memory backdrop caching stays lightweight.
pub fn load_wallpaper_rgba(path: &Path) -> Option<RgbaImage> {
    let img = image::open(path).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return None;
    }
    if w.max(h) > 1920 {
        let scale = 1920.0 / w.max(h) as f32;
        let nw = ((w as f32) * scale).round().max(1.0) as u32;
        let nh = ((h as f32) * scale).round().max(1.0) as u32;
        Some(image::imageops::resize(&img, nw, nh, FilterType::Triangle))
    } else {
        Some(img)
    }
}

/// Crop, blur, and tint a wallpaper slice and encode it as PNG bytes for `gpui::Image::from_bytes`.
pub fn crop_and_blur_wallpaper_png(
    wallpaper: &RgbaImage,
    monitor_w: u32,
    monitor_h: u32,
    rect: (i32, i32, u32, u32),
    blur_sigma: f32,
    tint: RgbaColor,
) -> Option<Vec<u8>> {
    let blurred = crop_and_blur_wallpaper(wallpaper, monitor_w, monitor_h, rect, blur_sigma, tint);
    let mut buf = Cursor::new(Vec::new());
    blurred.write_to(&mut buf, ImageFormat::Png).ok()?;
    Some(buf.into_inner())
}

/// Generate a portable frosted-glass backdrop by mapping a fence's monitor rectangle
/// `(x, y, width, height)` into the active wallpaper image, safely clamping out-of-bounds
/// or negative coordinates, applying a downsampled Gaussian blur, and blending `tint`.
pub fn crop_and_blur_wallpaper(
    wallpaper: &RgbaImage,
    monitor_w: u32,
    monitor_h: u32,
    rect: (i32, i32, u32, u32),
    blur_sigma: f32,
    tint: RgbaColor,
) -> RgbaImage {
    if wallpaper.width() == 0 || wallpaper.height() == 0 {
        let mut fallback = RgbaImage::new(1, 1);
        fallback.put_pixel(0, 0, Rgba([tint.r, tint.g, tint.b, 255]));
        return fallback;
    }

    let img_w = wallpaper.width();
    let img_h = wallpaper.height();
    let mon_w = monitor_w.max(1) as f32;
    let mon_h = monitor_h.max(1) as f32;

    let (rx, ry, rw, rh) = rect;
    let rw = rw.max(1);
    let rh = rh.max(1);

    let sx = img_w as f32 / mon_w;
    let sy = img_h as f32 / mon_h;

    let x0 = ((rx as f32) * sx).floor().clamp(0.0, (img_w - 1) as f32) as u32;
    let y0 = ((ry as f32) * sy).floor().clamp(0.0, (img_h - 1) as f32) as u32;
    let x1 = (((rx as i64 + rw as i64) as f32) * sx)
        .ceil()
        .clamp((x0 + 1) as f32, img_w as f32) as u32;
    let y1 = (((ry as i64 + rh as i64) as f32) * sy)
        .ceil()
        .clamp((y0 + 1) as f32, img_h as f32) as u32;

    let crop_w = (x1 - x0).max(1);
    let crop_h = (y1 - y0).max(1);
    let cropped = crop_imm(wallpaper, x0, y0, crop_w, crop_h).to_image();

    // Downsample to <= 160px on the longest edge so Gaussian blur stays < 5 ms on CPU.
    let scale = (160.0 / crop_w.max(crop_h) as f32).min(1.0);
    let small_w = ((crop_w as f32) * scale).round().max(1.0) as u32;
    let small_h = ((crop_h as f32) * scale).round().max(1.0) as u32;
    let downsampled = image::imageops::resize(&cropped, small_w, small_h, FilterType::Triangle);

    let sigma = if blur_sigma.is_finite() {
        blur_sigma.clamp(0.5, 24.0)
    } else {
        4.0
    };
    let mut blurred = blur(&downsampled, sigma);

    let alpha = tint.a as f32 / 255.0;
    let inv = 1.0 - alpha;
    for Rgba(px) in blurred.pixels_mut() {
        px[0] = (px[0] as f32 * inv + tint.r as f32 * alpha).round() as u8;
        px[1] = (px[1] as f32 * inv + tint.g as f32 * alpha).round() as u8;
        px[2] = (px[2] as f32 * inv + tint.b as f32 * alpha).round() as u8;
        px[3] = 255;
    }

    blurred
}
