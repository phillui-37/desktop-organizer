use desktop_organizer_theme::backdrop::crop_and_blur_wallpaper;
use desktop_organizer_theme::schema::RgbaColor;
use image::{Rgba, RgbaImage};

#[test]
fn crop_and_blur_produces_tinted_backdrop_and_clamps_out_of_bounds_rects() {
    let mut wallpaper = RgbaImage::new(200, 100);
    for y in 0..100 {
        for x in 0..200 {
            let color = if x < 100 {
                Rgba([240, 40, 40, 255])
            } else {
                Rgba([40, 40, 240, 255])
            };
            wallpaper.put_pixel(x, y, color);
        }
    }

    let tint = RgbaColor {
        r: 20,
        g: 24,
        b: 32,
        a: 128,
    };

    // Left-half fence should stay predominantly reddish after blur + tint.
    let left = crop_and_blur_wallpaper(&wallpaper, 1920, 1080, (40, 40, 400, 300), 3.0, tint);
    assert!(left.width() >= 1 && left.height() >= 1);
    let mid_px = left.get_pixel(left.width() / 2, left.height() / 2);
    assert!(mid_px[0] > mid_px[2], "expected reddish backdrop, got {:?}", mid_px);

    // Negative and far out-of-bounds multi-monitor rects must clamp safely without panicking.
    let neg = crop_and_blur_wallpaper(&wallpaper, 1920, 1080, (-500, -200, 300, 200), 4.0, tint);
    assert!(neg.width() >= 1 && neg.height() >= 1);

    let oob = crop_and_blur_wallpaper(&wallpaper, 1920, 1080, (5000, 3000, 400, 300), 4.0, tint);
    assert!(oob.width() >= 1 && oob.height() >= 1);

    // Zero-dimension image and NaN blur sigma must never panic.
    let empty = RgbaImage::new(0, 0);
    let safe_empty = crop_and_blur_wallpaper(&empty, 1920, 1080, (0, 0, 200, 200), f32::NAN, tint);
    assert_eq!(safe_empty.dimensions(), (1, 1));
    assert_eq!(safe_empty.get_pixel(0, 0), &Rgba([20, 24, 32, 255]));

    // PNG encoding helper produces valid PNG signature bytes for gpui::Image::from_bytes.
    let png = desktop_organizer_theme::backdrop::crop_and_blur_wallpaper_png(
        &wallpaper,
        1920,
        1080,
        (40, 40, 340, 280),
        4.0,
        tint,
    )
    .expect("png bytes");
    assert_eq!(&png[0..8], b"\x89PNG\r\n\x1a\n");
}
