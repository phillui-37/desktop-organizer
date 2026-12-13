use std::path::{Path, PathBuf};

/// Target operating system for config path and launcher resolution.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum HostOs {
    MacOs,
    Linux,
    Windows,
}

impl HostOs {
    pub fn current() -> Self {
        #[cfg(target_os = "macos")]
        {
            Self::MacOs
        }
        #[cfg(target_os = "windows")]
        {
            Self::Windows
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            Self::Linux
        }
    }
}

/// Expand a leading `~` or `~/` using `home_dir`.
pub fn expand_tilde(path: &Path, home_dir: &Path) -> PathBuf {
    let raw = path.to_string_lossy();
    if raw == "~" {
        return home_dir.to_path_buf();
    }
    if let Some(rest) = raw.strip_prefix("~/").or_else(|| raw.strip_prefix("~\\")) {
        return home_dir.join(rest);
    }
    path.to_path_buf()
}

/// Best-effort current user home directory.
pub fn current_home_dir() -> PathBuf {
    std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
}

/// Environment snapshot used to deterministically resolve config and runtime paths.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PathEnv {
    pub config_dir_override: Option<PathBuf>,
    pub xdg_config_home: Option<PathBuf>,
    pub home_dir: PathBuf,
    pub device_env: Option<String>,
    pub runtime_dir: Option<PathBuf>,
}

impl PathEnv {
    pub fn from_process() -> Self {
        let env_non_empty = |key: &str| {
            std::env::var(key)
                .ok()
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        };

        Self {
            config_dir_override: env_non_empty("DESKTOP_ORGANIZER_CONFIG_DIR").map(PathBuf::from),
            xdg_config_home: env_non_empty("XDG_CONFIG_HOME").map(PathBuf::from),
            home_dir: current_home_dir(),
            device_env: env_non_empty("DESKTOP_ORGANIZER_DEVICE"),
            runtime_dir: env_non_empty("XDG_RUNTIME_DIR").map(PathBuf::from),
        }
    }
}

/// Resolved filesystem layout separating shareable config/themes from per-device state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigPaths {
    pub root: PathBuf,
    pub config_file: PathBuf,
    pub themes_dir: PathBuf,
    pub device_dir: PathBuf,
    pub groups_file: PathBuf,
    pub monitors_file: PathBuf,
    pub desktop_state_file: PathBuf,
    pub socket_path: PathBuf,
}

impl ConfigPaths {
    pub fn resolve(env: &PathEnv, os: HostOs, config_device_profile: Option<&str>) -> Self {
        let root = if let Some(ref override_dir) = env.config_dir_override {
            override_dir.clone()
        } else if let Some(ref xdg) = env.xdg_config_home {
            xdg.join("desktop-organizer")
        } else {
            match os {
                HostOs::MacOs => env
                    .home_dir
                    .join("Library")
                    .join("Application Support")
                    .join("desktop-organizer"),
                HostOs::Linux => env.home_dir.join(".config").join("desktop-organizer"),
                HostOs::Windows => std::env::var("APPDATA")
                    .ok()
                    .filter(|s| !s.trim().is_empty())
                    .map(PathBuf::from)
                    .unwrap_or_else(|| env.home_dir.join("AppData").join("Roaming"))
                    .join("desktop-organizer"),
            }
        };

        let device_id = env
            .device_env
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or_else(|| config_device_profile.map(str::trim).filter(|s| !s.is_empty()));

        let device_dir = match device_id {
            Some(id) => root.join("devices").join(id),
            None => root.clone(),
        };

        let socket_path = if let Some(ref rt) = env.runtime_dir {
            rt.join("desktop-organizer.sock")
        } else {
            let user_tag = std::env::var("USER")
                .or_else(|_| std::env::var("USERNAME"))
                .ok()
                .map(|u| {
                    u.chars()
                        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
                        .collect::<String>()
                })
                .filter(|u| !u.is_empty())
                .unwrap_or_else(|| "default".to_string());
            std::env::temp_dir().join(format!("desktop-organizer-{user_tag}.sock"))
        };

        Self {
            config_file: root.join("config.toml"),
            themes_dir: root.join("themes"),
            groups_file: device_dir.join("groups.toml"),
            monitors_file: device_dir.join("monitors.toml"),
            desktop_state_file: device_dir.join("desktop-state.toml"),
            socket_path,
            root,
            device_dir,
        }
    }

    pub fn from_current_env(config_device_profile: Option<&str>) -> Self {
        Self::resolve(&PathEnv::from_process(), HostOs::current(), config_device_profile)
    }
}
