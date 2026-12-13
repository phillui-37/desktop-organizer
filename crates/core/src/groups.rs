use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::paths::{current_home_dir, expand_tilde};

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GroupVisibility {
    #[default]
    Normal,
    Hidden,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum TargetHealth {
    Available,
    Missing,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum LaunchTarget {
    App {
        app_id: String,
    },
    Portable {
        path: PathBuf,
        #[serde(default)]
        args: Vec<String>,
        #[serde(default)]
        cwd: Option<PathBuf>,
        #[serde(default)]
        terminal: bool,
    },
    Folder {
        path: PathBuf,
    },
    Url {
        url: String,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GroupThemeOverride {
    pub theme: Option<String>,
    pub opacity: Option<f32>,
    pub tint: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupItem {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub tags: Vec<String>,
    pub target: LaunchTarget,
    #[serde(default)]
    pub icon: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FenceGroup {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub visibility: GroupVisibility,
    #[serde(default)]
    pub hotkey: Option<String>,
    #[serde(default)]
    pub dismiss_on_launch: Option<bool>,
    #[serde(default)]
    pub theme_override: Option<GroupThemeOverride>,
    #[serde(default)]
    pub items: Vec<GroupItem>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GroupsFile {
    pub groups: Vec<FenceGroup>,
}

/// Evaluate whether a configured target is currently reachable on this device.
pub fn evaluate_target_health(
    target: &LaunchTarget,
    known_app_ids: &HashSet<String>,
) -> TargetHealth {
    evaluate_target_health_with_home(target, known_app_ids, &current_home_dir())
}

pub fn evaluate_target_health_with_home(
    target: &LaunchTarget,
    known_app_ids: &HashSet<String>,
    home_dir: &Path,
) -> TargetHealth {
    match target {
        LaunchTarget::App { app_id } => {
            let expanded = expand_tilde(Path::new(app_id), home_dir);
            if known_app_ids.contains(app_id) || expanded.exists() {
                TargetHealth::Available
            } else {
                TargetHealth::Missing
            }
        }
        LaunchTarget::Portable { path, .. } => {
            if expand_tilde(path, home_dir).is_file() {
                TargetHealth::Available
            } else {
                TargetHealth::Missing
            }
        }
        LaunchTarget::Folder { path } => {
            if expand_tilde(path, home_dir).is_dir() {
                TargetHealth::Available
            } else {
                TargetHealth::Missing
            }
        }
        LaunchTarget::Url { url } => {
            let trimmed = url.trim();
            if trimmed.starts_with("http://")
                || trimmed.starts_with("https://")
                || trimmed.starts_with("file://")
            {
                TargetHealth::Available
            } else {
                TargetHealth::Missing
            }
        }
    }
}
