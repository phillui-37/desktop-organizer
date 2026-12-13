use std::path::PathBuf;

use desktop_organizer_core::paths::{ConfigPaths, HostOs, PathEnv};

#[test]
fn env_override_takes_precedence_over_xdg_and_os_default() {
    let env = PathEnv {
        config_dir_override: Some("/custom/cfg".into()),
        xdg_config_home: Some("/xdg".into()),
        home_dir: "/home/u".into(),
        device_env: None,
        runtime_dir: Some("/run/user/1000".into()),
    };
    let paths = ConfigPaths::resolve(&env, HostOs::MacOs, None);
    assert_eq!(paths.root, PathBuf::from("/custom/cfg"));
    assert_eq!(paths.config_file, PathBuf::from("/custom/cfg/config.toml"));
    assert_eq!(paths.themes_dir, PathBuf::from("/custom/cfg/themes"));
    assert_eq!(paths.device_dir, PathBuf::from("/custom/cfg"));
    assert_eq!(paths.groups_file, PathBuf::from("/custom/cfg/groups.toml"));
    assert_eq!(
        paths.monitors_file,
        PathBuf::from("/custom/cfg/monitors.toml")
    );
    assert_eq!(
        paths.socket_path,
        PathBuf::from("/run/user/1000/desktop-organizer.sock")
    );
}

#[test]
fn xdg_config_home_overrides_macos_application_support_default() {
    let env = PathEnv {
        config_dir_override: None,
        xdg_config_home: Some("/Users/u/.config".into()),
        home_dir: "/Users/u".into(),
        device_env: None,
        runtime_dir: None,
    };
    let paths = ConfigPaths::resolve(&env, HostOs::MacOs, None);
    assert_eq!(
        paths.root,
        PathBuf::from("/Users/u/.config/desktop-organizer")
    );
}

#[test]
fn macos_without_xdg_uses_application_support() {
    let env = PathEnv {
        config_dir_override: None,
        xdg_config_home: None,
        home_dir: "/Users/u".into(),
        device_env: None,
        runtime_dir: None,
    };
    let paths = ConfigPaths::resolve(&env, HostOs::MacOs, None);
    assert_eq!(
        paths.root,
        PathBuf::from("/Users/u/Library/Application Support/desktop-organizer")
    );
}

#[test]
fn linux_without_xdg_uses_dot_config() {
    let env = PathEnv {
        config_dir_override: None,
        xdg_config_home: None,
        home_dir: "/home/u".into(),
        device_env: None,
        runtime_dir: None,
    };
    let paths = ConfigPaths::resolve(&env, HostOs::Linux, None);
    assert_eq!(paths.root, PathBuf::from("/home/u/.config/desktop-organizer"));
}

#[test]
fn device_env_overrides_config_device_profile_for_groups_and_monitors_only() {
    let env = PathEnv {
        config_dir_override: Some("/dotfiles/do".into()),
        xdg_config_home: None,
        home_dir: "/home/u".into(),
        device_env: Some("work-mbp".into()),
        runtime_dir: None,
    };
    let paths = ConfigPaths::resolve(&env, HostOs::Linux, Some("fallback-host"));
    assert_eq!(paths.config_file, PathBuf::from("/dotfiles/do/config.toml"));
    assert_eq!(paths.themes_dir, PathBuf::from("/dotfiles/do/themes"));
    assert_eq!(
        paths.groups_file,
        PathBuf::from("/dotfiles/do/devices/work-mbp/groups.toml")
    );
    assert_eq!(
        paths.monitors_file,
        PathBuf::from("/dotfiles/do/devices/work-mbp/monitors.toml")
    );
}

#[test]
fn config_device_profile_is_used_when_env_unset() {
    let env = PathEnv {
        config_dir_override: Some("/dotfiles/do".into()),
        xdg_config_home: None,
        home_dir: "/home/u".into(),
        device_env: None,
        runtime_dir: None,
    };
    let paths = ConfigPaths::resolve(&env, HostOs::Linux, Some("arch-desktop"));
    assert_eq!(
        paths.groups_file,
        PathBuf::from("/dotfiles/do/devices/arch-desktop/groups.toml")
    );
}
