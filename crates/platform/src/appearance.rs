//! Read-only OS & desktop-environment wallpaper and system appearance adapters.
//!
//! - macOS: `NSWorkspace::sharedWorkspace().desktopImageURLForScreen` (main thread only),
//!   `defaults read -g AppleInterfaceStyle` and `AppleAccentColor`.
//! - Linux: `org.freedesktop.portal.Settings` (`color-scheme`, `accent-color`) plus DE-specific
//!   wallpaper readers (GNOME `gsettings`, KDE Plasma `plasma-org.kde.plasma.desktop-appletsrc`
//!   including package dirs, XFCE `xfconf-query`, wlroots `swww` / `hyprpaper.conf`).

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

/// Parse all `Image=` candidates from KDE Plasma `plasma-org.kde.plasma.desktop-appletsrc`
/// under `[Wallpaper][*][General]` sections.
pub fn parse_kde_plasma_appletsrc_all(content: &str) -> Vec<PathBuf> {
    let mut results = Vec::new();
    let mut in_wallpaper_section = false;
    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.starts_with('[') && line.ends_with(']') {
            in_wallpaper_section = line.contains("[Wallpaper]") && line.contains("[General]");
            continue;
        }
        if !in_wallpaper_section {
            continue;
        }
        if let Some(val) = line.strip_prefix("Image=") {
            if let Some(path) = decode_file_uri(val) {
                results.push(path);
            }
        }
    }
    results
}

/// Parse KDE Plasma `plasma-org.kde.plasma.desktop-appletsrc` for the first `Image=` entry.
pub fn parse_kde_plasma_appletsrc(content: &str) -> Option<PathBuf> {
    parse_kde_plasma_appletsrc_all(content).into_iter().next()
}

/// Resolve a KDE Plasma wallpaper path which may be either an image file OR a Plasma
/// wallpaper package directory containing `contents/images[_dark]/`.
pub fn resolve_kde_wallpaper_path(candidate: &Path, is_dark: bool) -> Option<PathBuf> {
    if candidate.is_file() {
        return Some(candidate.to_path_buf());
    }
    if !candidate.is_dir() {
        return None;
    }
    let subdirs: &[&str] = if is_dark {
        &["contents/images_dark", "contents/images"]
    } else {
        &["contents/images", "contents/images_dark"]
    };
    for sub in subdirs {
        let dir = candidate.join(sub);
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut images: Vec<(u64, PathBuf)> = entries
            .flatten()
            .filter_map(|e| {
                let p = e.path();
                let ext = p.extension()?.to_str()?.to_ascii_lowercase();
                if matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp") {
                    let size = e.metadata().map(|m| m.len()).unwrap_or(0);
                    Some((size, p))
                } else {
                    None
                }
            })
            .collect();
        // Prefer the highest-resolution variant (typically largest file size).
        images.sort_by(|a, b| b.0.cmp(&a.0));
        if let Some((_, best)) = images.into_iter().next() {
            return Some(best);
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

/// Parse `hyprpaper.conf` (`wallpaper = DP-1,/path/to/wall.png` or `wallpaper = ,contain:/path.jpg`).
pub fn parse_hyprpaper_conf(content: &str) -> Option<PathBuf> {
    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.starts_with('#') {
            continue;
        }
        let Some((lhs, rhs)) = line.split_once('=') else {
            continue;
        };
        if lhs.trim() != "wallpaper" {
            continue;
        }
        let mut path_part = rhs
            .split_once(',')
            .map(|(_, p)| p.trim())
            .unwrap_or_else(|| rhs.trim());
        for prefix in ["contain:", "tile:", "cover:"] {
            if let Some(stripped) = path_part.strip_prefix(prefix) {
                path_part = stripped.trim();
                break;
            }
        }
        if !path_part.is_empty() {
            return Some(PathBuf::from(path_part));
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

/// Parse raw `gdbus call ... org.freedesktop.appearance accent-color` stdout, handling
/// GLib tuple formatting and scientific notation such as `1.5e-05`.
pub fn parse_gdbus_portal_accent(output: &str) -> Option<RgbaColor> {
    let start = output.rfind('(')?;
    let end = output[start..].find(')')? + start;
    let inner = &output[start + 1..end];
    let nums: Vec<f64> = inner
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .filter_map(|s| s.parse::<f64>().ok())
        .collect();
    if nums.len() >= 3 {
        parse_portal_accent_rgb(nums[0], nums[1], nums[2])
    } else {
        None
    }
}

/// Map macOS `defaults read -g AppleAccentColor` integer code to its standard system accent color.
pub fn parse_macos_accent_code(raw: &str) -> Option<RgbaColor> {
    let code: i32 = raw.trim().parse().ok()?;
    let (r, g, b) = match code {
        -1 => (142, 142, 147), // Graphite
        0 => (255, 59, 48),    // Red
        1 => (255, 149, 0),    // Orange
        2 => (255, 204, 0),    // Yellow
        3 => (52, 199, 89),    // Green
        4 => (0, 122, 255),    // Blue
        5 => (175, 82, 222),   // Purple
        6 => (255, 45, 85),    // Pink
        _ => return None,
    };
    Some(RgbaColor { r, g, b, a: 255 })
}

/// Detect the active desktop wallpaper file path on the current OS/DE (best-effort, read-only).
/// On macOS this MUST be called on the main thread (after `NSApplication` is running).
pub fn detect_current_wallpaper(override_path: Option<&Path>) -> Option<PathBuf> {
    detect_current_wallpaper_for_appearance(override_path, true)
}

/// Detect the active desktop wallpaper respecting dark/light preference (e.g. GNOME `picture-uri`
/// vs `picture-uri-dark` and KDE `contents/images_dark` vs `contents/images`).
pub fn detect_current_wallpaper_for_appearance(
    override_path: Option<&Path>,
    is_dark: bool,
) -> Option<PathBuf> {
    if let Some(p) = override_path {
        if p.is_file() {
            return Some(p.to_path_buf());
        }
    }

    #[cfg(target_os = "macos")]
    {
        let _ = is_dark;
        return detect_macos_wallpaper();
    }

    #[cfg(target_os = "linux")]
    {
        return detect_linux_wallpaper(is_dark);
    }

    #[cfg(target_os = "windows")]
    {
        let _ = is_dark;
        return crate::windows::detect_windows_wallpaper();
    }

    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    {
        let _ = is_dark;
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
            .is_some_and(|o| {
                String::from_utf8_lossy(&o.stdout)
                    .trim()
                    .eq_ignore_ascii_case("Dark")
            });
        let accent = std::process::Command::new("defaults")
            .args(["read", "-g", "AppleAccentColor"])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .and_then(|o| parse_macos_accent_code(&String::from_utf8_lossy(&o.stdout)));
        return SystemColorHints { is_dark, accent };
    }

    #[cfg(target_os = "linux")]
    {
        return detect_linux_appearance();
    }

    #[cfg(target_os = "windows")]
    {
        return crate::windows::detect_windows_appearance();
    }

    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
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
    let screen = NSScreen::mainScreen(mtm).or_else(|| NSScreen::screens(mtm).firstObject())?;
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
fn probe_kde_wallpaper(home: &Path, is_dark: bool) -> Option<PathBuf> {
    let kde_cfg = home.join(".config/plasma-org.kde.plasma.desktop-appletsrc");
    let content = std::fs::read_to_string(&kde_cfg).ok()?;
    for candidate in parse_kde_plasma_appletsrc_all(&content) {
        if let Some(resolved) = resolve_kde_wallpaper_path(&candidate, is_dark) {
            return Some(resolved);
        }
    }
    None
}

#[cfg(target_os = "linux")]
fn probe_gnome_wallpaper(is_dark: bool) -> Option<PathBuf> {
    let keys = if is_dark {
        ["picture-uri-dark", "picture-uri"]
    } else {
        ["picture-uri", "picture-uri-dark"]
    };
    for key in keys {
        if let Some(out) = run_stdout("gsettings", &["get", "org.gnome.desktop.background", key]) {
            if let Some(p) = parse_gnome_gsettings_uri(&out) {
                if p.is_file() {
                    return Some(p);
                }
            }
        }
    }
    None
}

#[cfg(target_os = "linux")]
fn probe_xfce_wallpaper() -> Option<PathBuf> {
    let list = run_stdout("xfconf-query", &["-c", "xfce4-desktop", "-l"])?;
    for prop in list.lines().map(str::trim) {
        if prop.ends_with("/last-image") {
            if let Some(out) = run_stdout("xfconf-query", &["-c", "xfce4-desktop", "-p", prop]) {
                if let Some(p) = decode_file_uri(&out) {
                    if p.is_file() {
                        return Some(p);
                    }
                }
            }
        }
    }
    None
}

#[cfg(target_os = "linux")]
fn probe_wlroots_wallpaper(home: &Path) -> Option<PathBuf> {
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
            let expanded = desktop_organizer_core::paths::expand_tilde(&p, home);
            if expanded.is_file() {
                return Some(expanded);
            }
        }
    }
    None
}

#[cfg(target_os = "linux")]
fn detect_linux_wallpaper(is_dark: bool) -> Option<PathBuf> {
    let home = desktop_organizer_core::paths::current_home_dir();
    let desktop = std::env::var("XDG_CURRENT_DESKTOP")
        .unwrap_or_default()
        .to_ascii_lowercase();

    // Prioritize the active desktop environment first so leftover configs from other DEs don't shadow it.
    if desktop.contains("gnome") {
        if let Some(p) = probe_gnome_wallpaper(is_dark) {
            return Some(p);
        }
    } else if desktop.contains("kde") || desktop.contains("plasma") {
        if let Some(p) = probe_kde_wallpaper(&home, is_dark) {
            return Some(p);
        }
    } else if desktop.contains("xfce") {
        if let Some(p) = probe_xfce_wallpaper() {
            return Some(p);
        }
    } else if desktop.contains("hyprland") || desktop.contains("sway") {
        if let Some(p) = probe_wlroots_wallpaper(&home) {
            return Some(p);
        }
    }

    probe_kde_wallpaper(&home, is_dark)
        .or_else(|| probe_gnome_wallpaper(is_dark))
        .or_else(|| probe_xfce_wallpaper())
        .or_else(|| probe_wlroots_wallpaper(&home))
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
        hints.accent = parse_gdbus_portal_accent(&out);
    }

    hints
}
