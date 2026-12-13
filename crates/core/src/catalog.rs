use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::groups::{GroupItem, LaunchTarget};
use crate::paths::HostOs;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogEntry {
    pub app_id: String,
    pub name: String,
    pub icon: Option<String>,
    pub categories: Vec<String>,
    pub source_path: PathBuf,
}

/// Parse a Freedesktop `.desktop` file under `[Desktop Entry]`.
/// Skips entries with `NoDisplay=true`, `Hidden=true`, or `Type != Application`.
pub fn parse_desktop_entry(path: &Path, content: &str) -> Option<CatalogEntry> {
    let mut in_desktop_entry = false;
    let mut entry_type: Option<&str> = None;
    let mut name: Option<&str> = None;
    let mut icon: Option<&str> = None;
    let mut categories = Vec::new();
    let mut hidden = false;

    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            in_desktop_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_desktop_entry {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        let value = value.trim();
        match key {
            "Type" => entry_type = Some(value),
            "Name" if name.is_none() => name = Some(value),
            "Icon" if icon.is_none() => icon = Some(value),
            "NoDisplay" | "Hidden" if value.eq_ignore_ascii_case("true") => hidden = true,
            "Categories" => {
                categories = value
                    .split(';')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToString::to_string)
                    .collect();
            }
            _ => {}
        }
    }

    if hidden || entry_type != Some("Application") {
        return None;
    }

    let app_id = path.file_name()?.to_string_lossy().into_owned();
    let name = name?.to_string();
    Some(CatalogEntry {
        app_id,
        name,
        icon: icon.map(ToString::to_string),
        categories,
        source_path: path.to_path_buf(),
    })
}

/// Parse a macOS `.app` bundle's `Contents/Info.plist`.
pub fn parse_macos_app_bundle(bundle_dir: &Path) -> Option<CatalogEntry> {
    if bundle_dir.extension().and_then(|e| e.to_str()) != Some("app") || !bundle_dir.is_dir() {
        return None;
    }
    let plist_path = bundle_dir.join("Contents").join("Info.plist");
    let value = plist::Value::from_file(&plist_path).ok()?;
    let dict = value.as_dictionary()?;

    let fallback_name = bundle_dir
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "App".to_string());

    let app_id = dict
        .get("CFBundleIdentifier")
        .and_then(plist::Value::as_string)
        .map(ToString::to_string)
        .unwrap_or_else(|| bundle_dir.to_string_lossy().into_owned());

    let name = dict
        .get("CFBundleDisplayName")
        .and_then(plist::Value::as_string)
        .or_else(|| dict.get("CFBundleName").and_then(plist::Value::as_string))
        .map(ToString::to_string)
        .unwrap_or(fallback_name);

    let icon = dict
        .get("CFBundleIconFile")
        .and_then(plist::Value::as_string)
        .map(ToString::to_string);

    let categories = dict
        .get("LSApplicationCategoryType")
        .and_then(plist::Value::as_string)
        .map(|c| vec![c.to_string()])
        .unwrap_or_default();

    Some(CatalogEntry {
        app_id,
        name,
        icon,
        categories,
        source_path: bundle_dir.to_path_buf(),
    })
}

/// Default application directories for the current OS.
pub fn default_app_search_dirs(os: HostOs, home_dir: &Path) -> Vec<PathBuf> {
    match os {
        HostOs::MacOs => vec![
            PathBuf::from("/Applications"),
            home_dir.join("Applications"),
            PathBuf::from("/System/Applications"),
        ],
        HostOs::Linux => {
            let mut dirs = vec![
                home_dir.join(".local/share/applications"),
                home_dir.join(".local/share/flatpak/exports/share/applications"),
                PathBuf::from("/var/lib/flatpak/exports/share/applications"),
            ];
            if let Ok(xdg_data) = std::env::var("XDG_DATA_DIRS") {
                for base in xdg_data.split(':').filter(|s| !s.is_empty()) {
                    dirs.push(PathBuf::from(base).join("applications"));
                }
            } else {
                dirs.push(PathBuf::from("/usr/local/share/applications"));
                dirs.push(PathBuf::from("/usr/share/applications"));
            }
            dirs
        }
        HostOs::Windows => {
            let mut dirs = Vec::new();
            if let Ok(appdata) = std::env::var("APPDATA") {
                dirs.push(PathBuf::from(appdata).join(r"Microsoft\Windows\Start Menu\Programs"));
            }
            if let Ok(progdata) = std::env::var("ProgramData") {
                dirs.push(PathBuf::from(progdata).join(r"Microsoft\Windows\Start Menu\Programs"));
            }
            dirs
        }
    }
}

fn scan_apps_recursive(
    dir: &Path,
    os: HostOs,
    depth: usize,
    by_id: &mut BTreeMap<String, CatalogEntry>,
) {
    if depth == 0 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        match os {
            HostOs::MacOs => {
                if let Some(app) = parse_macos_app_bundle(&path) {
                    by_id.entry(app.app_id.clone()).or_insert(app);
                } else if path.is_dir() && path.extension().and_then(|e| e.to_str()) != Some("app")
                {
                    scan_apps_recursive(&path, os, depth - 1, by_id);
                }
            }
            HostOs::Linux => {
                if path.is_dir() {
                    scan_apps_recursive(&path, os, depth - 1, by_id);
                } else if path.extension().and_then(|e| e.to_str()) == Some("desktop") {
                    if let Some(app) = fs::read_to_string(&path)
                        .ok()
                        .and_then(|content| parse_desktop_entry(&path, &content))
                    {
                        by_id.entry(app.app_id.clone()).or_insert(app);
                    }
                }
            }
            HostOs::Windows => {
                if path.is_dir() {
                    scan_apps_recursive(&path, os, depth - 1, by_id);
                } else if path
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
                {
                    if let Some(stem) = path.file_stem().map(|s| s.to_string_lossy().into_owned()) {
                        let app_id = path.to_string_lossy().into_owned();
                        by_id.entry(app_id.clone()).or_insert(CatalogEntry {
                            app_id,
                            name: stem,
                            icon: None,
                            categories: vec![],
                            source_path: path,
                        });
                    }
                }
            }
        }
    }
}

/// Discover installed applications across `search_dirs` (recursively up to depth 3),
/// deduplicating by `app_id`.
pub fn discover_apps(search_dirs: &[PathBuf], os: HostOs) -> Vec<CatalogEntry> {
    let mut by_id: BTreeMap<String, CatalogEntry> = BTreeMap::new();
    for dir in search_dirs {
        scan_apps_recursive(dir, os, 3, &mut by_id);
    }
    let mut list: Vec<CatalogEntry> = by_id.into_values().collect();
    list.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    list
}

fn slugify(input: &str) -> String {
    let mut slug = String::new();
    let mut prev_dash = false;
    for ch in input.chars() {
        if ch.is_alphanumeric() {
            for lc in ch.to_lowercase() {
                slug.push(lc);
            }
            prev_dash = false;
        } else if !prev_dash && !slug.is_empty() {
            slug.push('-');
            prev_dash = true;
        }
    }
    let trimmed = slug.trim_end_matches('-');
    if trimmed.is_empty() {
        "item".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Classify a dropped filesystem path into a non-destructive virtual `GroupItem`.
pub fn item_from_dropped_path(path: &Path) -> GroupItem {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);

    if ext.as_deref() == Some("app") && path.is_dir() {
        if let Some(entry) = parse_macos_app_bundle(path) {
            return GroupItem {
                id: slugify(&entry.name),
                name: entry.name,
                tags: vec![],
                target: LaunchTarget::App {
                    app_id: entry.app_id,
                },
                icon: entry.icon,
            };
        }
        let name = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "App".to_string());
        return GroupItem {
            id: slugify(&name),
            name,
            tags: vec![],
            target: LaunchTarget::App {
                app_id: path.to_string_lossy().into_owned(),
            },
            icon: None,
        };
    }

    if ext.as_deref() == Some("desktop") && path.is_file() {
        if let Ok(content) = fs::read_to_string(path) {
            if let Some(entry) = parse_desktop_entry(path, &content) {
                return GroupItem {
                    id: slugify(&entry.name),
                    name: entry.name,
                    tags: vec![],
                    target: LaunchTarget::App {
                        app_id: entry.app_id,
                    },
                    icon: entry.icon,
                };
            }
        }
    }

    if path.is_dir() {
        let name = path
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Folder".to_string());
        return GroupItem {
            id: slugify(&name),
            name,
            tags: vec![],
            target: LaunchTarget::Folder {
                path: path.to_path_buf(),
            },
            icon: None,
        };
    }

    let name = path
        .file_stem()
        .or_else(|| path.file_name())
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Tool".to_string());
    GroupItem {
        id: slugify(&name),
        name,
        tags: vec![],
        target: LaunchTarget::Portable {
            path: path.to_path_buf(),
            args: vec![],
            cwd: path.parent().map(Path::to_path_buf),
            terminal: false,
        },
        icon: None,
    }
}

/// Create a virtual `GroupItem` pointing to a URL.
pub fn item_from_url(url: &str, name: Option<&str>) -> GroupItem {
    let trimmed = url.trim();
    let label = name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .unwrap_or_else(|| {
            trimmed
                .trim_start_matches("https://")
                .trim_start_matches("http://")
                .trim_end_matches('/')
                .to_string()
        });
    GroupItem {
        id: slugify(&label),
        name: label,
        tags: vec![],
        target: LaunchTarget::Url {
            url: trimmed.to_string(),
        },
        icon: None,
    }
}
