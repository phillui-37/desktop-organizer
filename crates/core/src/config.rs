use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;
use thiserror::Error;

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ColorMode {
    #[default]
    AutoWallpaper,
    SystemAccent,
    Static,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlurMode {
    #[default]
    NativeBlur,
    WallpaperCropBlur,
    SolidAlpha,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HotkeyConfig {
    pub peek: Option<String>,
    pub toggle_hidden_all: Option<String>,
    pub toggle_desktop: Option<String>,
    pub quick_add: Option<String>,
    pub prev_page: Option<String>,
    pub next_page: Option<String>,
}

fn default_theme() -> String {
    "dark".to_string()
}

fn default_opacity() -> f32 {
    0.82
}

fn default_true() -> bool {
    true
}

fn default_page_count() -> u32 {
    1
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    #[serde(default = "default_theme")]
    pub theme: String,
    pub color_mode: ColorMode,
    #[serde(default = "default_opacity")]
    pub default_opacity: f32,
    pub blur_mode: BlurMode,
    pub hotkeys: HotkeyConfig,
    #[serde(default = "default_true")]
    pub peek_dismiss_on_launch: bool,
    #[serde(default = "default_true")]
    pub hidden_dismiss_on_launch: bool,
    pub desktop_inbox_enabled: bool,
    #[serde(default = "default_page_count")]
    pub page_count: u32,
    pub double_click_desktop_hide: bool,
    pub device_profile: Option<String>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            theme: default_theme(),
            color_mode: ColorMode::AutoWallpaper,
            default_opacity: default_opacity(),
            blur_mode: BlurMode::NativeBlur,
            hotkeys: HotkeyConfig::default(),
            peek_dismiss_on_launch: true,
            hidden_dismiss_on_launch: true,
            desktop_inbox_enabled: false,
            page_count: default_page_count(),
            double_click_desktop_hide: false,
            device_profile: None,
        }
    }
}

#[derive(Debug, Error)]
pub enum StorageError {
    #[error("failed to read or write {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("failed to parse TOML in {path}: {source}")]
    Parse {
        path: PathBuf,
        #[source]
        source: toml::de::Error,
    },
    #[error("failed to serialize TOML for {path}: {source}")]
    Serialize {
        path: PathBuf,
        #[source]
        source: toml::ser::Error,
    },
}

/// Load a TOML file strictly. Never modifies the file on disk when parsing fails.
pub fn load_toml<T: DeserializeOwned>(path: &Path) -> Result<T, StorageError> {
    let raw = fs::read_to_string(path).map_err(|source| StorageError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    toml::from_str(&raw).map_err(|source| StorageError::Parse {
        path: path.to_path_buf(),
        source,
    })
}

/// Load a TOML file if present, or return `T::default()` if the file does not exist.
/// Still returns `StorageError::Parse` if an existing file is malformed.
pub fn load_toml_or_default<T: DeserializeOwned + Default>(path: &Path) -> Result<T, StorageError> {
    match fs::read_to_string(path) {
        Ok(raw) => toml::from_str(&raw).map_err(|source| StorageError::Parse {
            path: path.to_path_buf(),
            source,
        }),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(T::default()),
        Err(source) => Err(StorageError::Io {
            path: path.to_path_buf(),
            source,
        }),
    }
}

/// Atomically write a TOML file via a temp file in the same parent directory.
pub fn save_toml_atomic<T: Serialize>(path: &Path, value: &T) -> Result<(), StorageError> {
    let serialized = toml::to_string_pretty(value).map_err(|source| StorageError::Serialize {
        path: path.to_path_buf(),
        source,
    })?;

    let parent = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    fs::create_dir_all(parent).map_err(|source| StorageError::Io {
        path: parent.to_path_buf(),
        source,
    })?;

    let mut tmp = NamedTempFile::new_in(parent).map_err(|source| StorageError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    tmp.write_all(serialized.as_bytes())
        .and_then(|()| tmp.as_file().sync_all())
        .map_err(|source| StorageError::Io {
            path: path.to_path_buf(),
            source,
        })?;
    tmp.persist(path).map_err(|err| StorageError::Io {
        path: path.to_path_buf(),
        source: err.error,
    })?;
    Ok(())
}
