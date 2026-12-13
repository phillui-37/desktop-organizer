use std::path::{Path, PathBuf};

use crate::catalog::CatalogEntry;
use crate::groups::LaunchTarget;
use crate::paths::{HostOs, expand_tilde};

/// Returns true for image extensions reliably decoded by GPUI's built-in image pipeline.
pub fn is_supported_icon_file(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "png" | "jpg" | "jpeg" | "webp" | "gif"
    )
}

/// Default Freedesktop icon theme roots for Linux icon-name resolution.
pub fn default_linux_icon_dirs(home_dir: &Path) -> Vec<PathBuf> {
    vec![
        home_dir.join(".local/share/icons"),
        home_dir.join(".local/share/flatpak/exports/share/icons"),
        PathBuf::from("/var/lib/flatpak/exports/share/icons"),
        PathBuf::from("/usr/local/share/icons"),
        PathBuf::from("/usr/share/icons"),
        PathBuf::from("/usr/share/pixmaps"),
    ]
}

/// Resolve an icon file path for a shortcut item (best-effort, zero panic).
pub fn resolve_icon_path(
    icon: Option<&str>,
    target: &LaunchTarget,
    catalog: &[CatalogEntry],
    os: HostOs,
    home_dir: &Path,
) -> Option<PathBuf> {
    let linux_dirs = default_linux_icon_dirs(home_dir);
    resolve_icon_path_with_dirs(icon, target, catalog, os, home_dir, &linux_dirs)
}

pub fn resolve_icon_path_with_dirs(
    icon: Option<&str>,
    target: &LaunchTarget,
    catalog: &[CatalogEntry],
    os: HostOs,
    home_dir: &Path,
    linux_icon_dirs: &[PathBuf],
) -> Option<PathBuf> {
    let catalog_entry = match target {
        LaunchTarget::App { app_id } => catalog.iter().find(|c| c.app_id == *app_id),
        _ => None,
    };

    let icon_hint = icon
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| catalog_entry.and_then(|c| c.icon.as_deref()));

    // 1. Direct path (absolute or tilde-expanded) pointing to a supported image file.
    if let Some(hint) = icon_hint {
        let direct = expand_tilde(Path::new(hint), home_dir);
        if direct.is_file() && is_supported_icon_file(&direct) {
            return Some(direct);
        }
    }

    match os {
        HostOs::Linux => {
            let name = icon_hint?;
            let stem = name
                .strip_suffix(".png")
                .or_else(|| name.strip_suffix(".jpg"))
                .unwrap_or(name);

            for base in linux_icon_dirs {
                // Direct pixmaps lookup (e.g. /usr/share/pixmaps/firefox.png).
                let direct_png = base.join(format!("{stem}.png"));
                if direct_png.is_file() {
                    return Some(direct_png);
                }
                // Standard Freedesktop icon theme directories.
                for theme in ["hicolor", "breeze", "Adwaita", "Papirus"] {
                    for size in ["128x128", "64x64", "48x48", "256x256"] {
                        let candidate = base
                            .join(theme)
                            .join(size)
                            .join("apps")
                            .join(format!("{stem}.png"));
                        if candidate.is_file() {
                            return Some(candidate);
                        }
                    }
                }
            }
            None
        }
        HostOs::MacOs => {
            let bundle_dir = catalog_entry
                .map(|c| c.source_path.clone())
                .or_else(|| match target {
                    LaunchTarget::App { app_id } if app_id.ends_with(".app") => {
                        Some(expand_tilde(Path::new(app_id), home_dir))
                    }
                    _ => None,
                })?;
            let res_dir = bundle_dir.join("Contents/Resources");
            if let Some(hint) = icon_hint {
                let stem = hint
                    .strip_suffix(".icns")
                    .or_else(|| hint.strip_suffix(".png"))
                    .unwrap_or(hint);
                for ext in ["png", "jpg", "webp"] {
                    let cand = res_dir.join(format!("{stem}.{ext}"));
                    if cand.is_file() {
                        return Some(cand);
                    }
                }
            }
            let fallback = res_dir.join("AppIcon.png");
            fallback.is_file().then_some(fallback)
        }
        HostOs::Windows => None,
    }
}

/// Deterministic target badge and monogram initial used when no bitmap icon is available.
pub fn item_monogram(name: &str, target: &LaunchTarget) -> (&'static str, String) {
    let badge = match target {
        LaunchTarget::App { .. } => "APP",
        LaunchTarget::Portable { .. } => "BIN",
        LaunchTarget::Folder { .. } => "DIR",
        LaunchTarget::Url { .. } => "WEB",
    };
    let initial = name
        .trim()
        .chars()
        .find(|c| !c.is_whitespace())
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_else(|| "?".to_string());
    (badge, initial)
}
