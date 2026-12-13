use std::path::PathBuf;

/// Target operating system for config path and launcher resolution.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum HostOs {
    MacOs,
    Linux,
}

impl HostOs {
    pub fn current() -> Self {
        #[cfg(target_os = "macos")]
        {
            Self::MacOs
        }
        #[cfg(not(target_os = "macos"))]
        {
            Self::Linux
        }
    }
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

        let home_dir = env_non_empty("HOME")
            .or_else(|| env_non_empty("USERPROFILE"))
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);

        Self {
            config_dir_override: env_non_empty("DESKTOP_ORGANIZER_CONFIG_DIR").map(PathBuf::from),
            xdg_config_home: env_non_empty("XDG_CONFIG_HOME").map(PathBuf::from),
            home_dir,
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
    pub socket_path: PathBuf,
}

impl ConfigPaths {
    /// Resolve all config and per-device paths.
    ///
    /// Root precedence:
    /// 1. `$DESKTOP_ORGANIZER_CONFIG_DIR`
    /// 2. `$XDG_CONFIG_HOME/desktop-organizer`
    /// 3. OS default (`~/Library/Application Support/desktop-organizer` on macOS,
    ///    `~/.config/desktop-organizer` on Linux)
    ///
    /// Device directory precedence:
    /// 1. `$DESKTOP_ORGANIZER_DEVICE`
    /// 2. `config_device_profile` from `config.toml`
    /// 3. `root` directly (single-device layout)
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

        let runtime_base = env
            .runtime_dir
            .clone()
            .unwrap_or_else(std::env::temp_dir);

        Self {
            config_file: root.join("config.toml"),
            themes_dir: root.join("themes"),
            groups_file: device_dir.join("groups.toml"),
            monitors_file: device_dir.join("monitors.toml"),
            socket_path: runtime_base.join("desktop-organizer.sock"),
            root,
            device_dir,
        }
    }

    pub fn from_current_env(config_device_profile: Option<&str>) -> Self {
        Self::resolve(&PathEnv::from_process(), HostOs::current(), config_device_profile)
    }
}
