//! Read-only OS & desktop-environment wallpaper and system appearance adapters.
//!
//! - macOS: `NSWorkspace::sharedWorkspace().desktopImageURLForScreen`, `defaults read -g AppleInterfaceStyle`.
//! - Linux: `org.freedesktop.portal.Settings` (`color-scheme`, `accent-color`) plus DE-specific
//!   wallpaper readers (GNOME `gsettings`, KDE Plasma `plasma-org.kde.plasma.desktop-appletsrc`,
//!   XFCE `xfconf-query`, wlroots `swww` / `hyprpaper.conf`).

use std::path::{Path, PathBuf};

use desktop_organizer_theme::palette::SystemColorHints;
use desktop_organizer_theme::schema::RgbaColor;

/// Decode a `file://` URI (or quoted path) into a local filesystem `PathBuf`, handling
/// `%XX` UTF-8 percent encoding cleanly.
pub fn decode_file_uri(raw: &str) -> Option<PathBuf> {
    let trimmed = raw.trim().trim_matches('\'').trim_matches('"').trim();
    if trimmed.is_empty() {
        return None;
    }
    let without_scheme = if let Some(rest) = trimmed.strip_prefix("file://localhost") {
        rest
    } else if let Some(rest) = trimmed.strip_prefix("file://") {
        rest
    } else {
        return Some(PathBuf::from(trimmed));
    };

    let mut bytes = Vec::with_capacity(without_scheme.len());
    let raw_bytes = without_scheme.as_bytes();
    let mut i = 0;
    while i < raw_bytes.len() {
        if raw_bytes[i] == b'%' && i + 2 < raw_bytes.len() {
            if let (Ok(hi), Ok(lo)) = (
                std::str::from_utf8(&raw_bytes[i + 1..i + 2])
                    .ok()
                    .and_then(|s| u8::from_str_radix(s, 16).ok())
                    .ok_or(()),
                std::str::from_utf8(&raw_bytes[i + 2..i + 3])
                    .ok()
                    .and_then(|s| u8::from_str_radix(s, 16).ok())
                    .ok_or(()),
            ) {
                bytes.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        }
        bytes.push(raw_bytes[i]);
        i += 1;
    }

    let decoded = String::from_utf8(bytes).ok()?;
    if decoded.is_empty() {
        None
    } else {
        Some(PathBuf::from(decoded))
    }
}

/// Parse `gsettings get org.gnome.desktop.background picture-uri[-dark]` output.
pub fn parse_gnome_gsettings_uri(output: &str) -> Option<PathBuf> {
    decode_file_uri(output)
}

/// Parse KDE Plasma `plasma-org.kde.plasma.desktop-appletsrc` for `Image=` under
/// `[Wallpaper][org.kde.image][General]`.
pub fn parse_kde_plasma_appletsrc(content: &str) -> Option<PathBuf> {
    let mut in_wallpaper_section = false;
    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.starts_with('[') && line.ends_with(']') {
            in_wallpaper_section =
                line.contains("[Wallpaper]") && line.contains("[General]");
            continue;
        }
        if !in_wallpaper_section {
            continue;
        }
        if let Some(val) = line.strip_prefix("Image=") {
            if let Some(path) = decode_file_uri(val) {
                return Some(path);
            }
        }
    }
    None
}

/// Parse `swww query` output (`...: currently displaying: image: /path/to/wall.png`).
pub fn parse_swww_query(output: &str) -> Option<PathBuf> {
    for line in output.lines() {
        if let Some((_, rest)) = line.split_once("image:") {
            let trimmed = rest.trim();
            if !trimmed.is_empty() {
                return Some(PathBuf::from(trimmed));
            }
        }
    }
    None
}

/// Parse `hyprpaper.conf` (`wallpaper = DP-1,/path/to/wall.png`).
pub fn parse_hyprpaper_conf(content: &str) -> Option<PathBuf> {
    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.starts_with('#') {
            continue;
        }
        if let Some(rest) = line.strip_prefix("wallpaper") {
            let Some((_, rhs)) = rest.split_once('=') else {
                continue;
            };
            let path_part = rhs
                .split_once(',')
                .map(|(_, p)| p.trim())
                .unwrap_or_else(|| rhs.trim());
            if !path_part.is_empty() {
                return Some(PathBuf::from(path_part));
            }
        }
    }
    None
}

/// Map XDG Desktop Portal `org.freedesktop.appearance color-scheme` (`1` = dark, `2` = light).
pub fn parse_portal_color_scheme(value: u32) -> Option<bool> {
    match value {
        1 => Some(true),
        2 => Some(false),
        _ => None,
    }
}

/// Map XDG Desktop Portal `org.freedesktop.appearance accent-color` (`(ddd)` in `0.0..=1.0`).
pub fn parse_portal_accent_rgb(r: f64, g: f64, b: f64) -> Option<RgbaColor> {
    if !(r.is_finite() && g.is_finite() && b.is_finite()) {
        return None;
    }
    if !(0.0..=1.0).contains(&r) || !(0.0..=1.0).contains(&g) || !(0.0..=1.0).contains(&b) {
        return None;
    }
    Some(RgbaColor {
        r: (r * 255.0).round() as u8,
        g: (g * 255.0).round() as u8,
        b: (b * 255.0).round() as u8,
        a: 255,
    })
}

/// Detect the active desktop wallpaper file path on the current OS/DE (best-effort, read-only).
pub fn detect_current_wallpaper(override_path: Option<&Path>) -> Option<PathBuf> {
    if let Some(p) = override_path {
        if p.is_file() {
            return Some(p.to_path_buf());
        }
    }

    #[cfg(target_os = "macos")]
    {
        return detect_macos_wallpaper();
    }

    #[cfg(target_os = "linux")]
    {
        return detect_linux_wallpaper();
    }

    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        None
    }
}

/// Detect current system dark/light preference and optional system accent color.
pub fn detect_system_appearance() -> SystemColorHints {
    #[cfg(target_os = "macos")]
    {
        let is_dark = std::process::Command::new("defaults")
            .args(["read", "-g", "AppleInterfaceStyle"])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .is_some_and(|o| String::from_utf8_lossy(&o.stdout).trim().eq_ignore_ascii_case("Dark"));
        return SystemColorHints {
            is_dark,
            accent: None,
        };
    }

    #[cfg(target_os = "linux")]
    {
        return detect_linux_appearance();
    }

    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        SystemColorHints {
            is_dark: true,
            accent: None,
        }
    }
}

#[cfg(target_os = "macos")]
fn detect_macos_wallpaper() -> Option<PathBuf> {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSScreen, NSWorkspace};

    let mtm = MainThreadMarker::new()?;
    let screen = NSScreen::mainScreen(mtm)?;
    let workspace = NSWorkspace::sharedWorkspace();
    let url = workspace.desktopImageURLForScreen(&screen)?;
    let path_str = url.path()?.to_string();
    let path = PathBuf::from(path_str);
    path.is_file().then_some(path)
}

#[cfg(target_os = "linux")]
fn run_stdout(prog: &str, args: &[&str]) -> Option<String> {
    let out = std::process::Command::new(prog).args(args).output().ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

#[cfg(target_os = "linux")]
fn detect_linux_wallpaper() -> Option<PathBuf> {
    let home = desktop_organizer_core::paths::current_home_dir();

    // 1. KDE Plasma 6 / 5
    let kde_cfg = home.join(".config/plasma-org.kde.plasma.desktop-appletsrc");
    if let Ok(content) = std::fs::read_to_string(&kde_cfg) {
        if let Some(p) = parse_kde_plasma_appletsrc(&content) {
            if p.is_file() {
                return Some(p);
            }
        }
    }

    // 2. GNOME (prefer dark URI when dark appearance active)
    for key in ["picture-uri-dark", "picture-uri"] {
        if let Some(out) = run_stdout("gsettings", &["get", "org.gnome.desktop.background", key]) {
            if let Some(p) = parse_gnome_gsettings_uri(&out) {
                if p.is_file() {
                    return Some(p);
                }
            }
        }
    }

    // 3. wlroots swww / hyprpaper
    if let Some(out) = run_stdout("swww", &["query"]) {
        if let Some(p) = parse_swww_query(&out) {
            if p.is_file() {
                return Some(p);
            }
        }
    }
    let hypr_cfg = home.join(".config/hypr/hyprpaper.conf");
    if let Ok(content) = std::fs::read_to_string(&hypr_cfg) {
        if let Some(p) = parse_hyprpaper_conf(&content) {
            let expanded = desktop_organizer_core::paths::expand_tilde(&p, &home);
            if expanded.is_file() {
                return Some(expanded);
            }
        }
    }

    None
}

#[cfg(target_os = "linux")]
fn detect_linux_appearance() -> SystemColorHints {
    let mut hints = SystemColorHints {
        is_dark: true,
        accent: None,
    };

    if let Some(out) = run_stdout(
        "gdbus",
        &[
            "call",
            "--session",
            "--dest",
            "org.freedesktop.portal.Desktop",
            "--object-path",
            "/org/freedesktop/portal/desktop",
            "--method",
            "org.freedesktop.portal.Settings.ReadOne",
            "org.freedesktop.appearance",
            "color-scheme",
        ],
    ) {
        if out.contains("uint32 1") {
            hints.is_dark = true;
        } else if out.contains("uint32 2") {
            hints.is_dark = false;
        }
    }

    if let Some(out) = run_stdout(
        "gdbus",
        &[
            "call",
            "--session",
            "--dest",
            "org.freedesktop.portal.Desktop",
            "--object-path",
            "/org/freedesktop/portal/desktop",
            "--method",
            "org.freedesktop.portal.Settings.ReadOne",
            "org.freedesktop.appearance",
            "accent-color",
        ],
    ) {
        // Parse `(<< (r, g, b) >>,)` tuple values cleanly.
        let nums: Vec<f64> = out
            .split(|c: char| !c.is_ascii_digit() && c != '.' && c != '-')
            .filter(|s| !s.is_empty())
            .filter_map(|s| s.parse::<f64>().ok())
            .collect();
        if nums.len() >= 3 {
            hints.accent = parse_portal_accent_rgb(nums[0], nums[1], nums[2]);
        }
    }

    hints
}
