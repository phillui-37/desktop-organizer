use std::path::PathBuf;
use std::process::{Command, Stdio};

use thiserror::Error;

use crate::groups::LaunchTarget;
use crate::paths::HostOs;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LaunchPlan {
    pub program: String,
    pub args: Vec<String>,
    pub cwd: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum LaunchError {
    #[error("target not found on disk: {0}")]
    TargetNotFound(PathBuf),
    #[error("unsupported or empty URL: {0}")]
    InvalidUrl(String),
    #[error("failed to spawn process: {0}")]
    SpawnFailed(String),
}

/// Build an OS-appropriate process launch plan without executing it.
pub fn build_launch_plan(target: &LaunchTarget, os: HostOs) -> Result<LaunchPlan, LaunchError> {
    match target {
        LaunchTarget::App { app_id } => match os {
            HostOs::MacOs => {
                if app_id.ends_with(".app") || app_id.contains('/') {
                    let path = PathBuf::from(app_id);
                    if !path.exists() {
                        return Err(LaunchError::TargetNotFound(path));
                    }
                    Ok(LaunchPlan {
                        program: "/usr/bin/open".into(),
                        args: vec![app_id.clone()],
                        cwd: None,
                    })
                } else {
                    Ok(LaunchPlan {
                        program: "/usr/bin/open".into(),
                        args: vec!["-b".into(), app_id.clone()],
                        cwd: None,
                    })
                }
            }
            HostOs::Linux => Ok(LaunchPlan {
                program: "gtk-launch".into(),
                args: vec![app_id.clone()],
                cwd: None,
            }),
        },
        LaunchTarget::Portable {
            path, args, cwd, ..
        } => {
            if !path.is_file() {
                return Err(LaunchError::TargetNotFound(path.clone()));
            }
            Ok(LaunchPlan {
                program: path.to_string_lossy().into_owned(),
                args: args.clone(),
                cwd: cwd.clone(),
            })
        }
        LaunchTarget::Folder { path } => {
            if !path.is_dir() {
                return Err(LaunchError::TargetNotFound(path.clone()));
            }
            let opener = match os {
                HostOs::MacOs => "/usr/bin/open",
                HostOs::Linux => "xdg-open",
            };
            Ok(LaunchPlan {
                program: opener.into(),
                args: vec![path.to_string_lossy().into_owned()],
                cwd: None,
            })
        }
        LaunchTarget::Url { url } => {
            let trimmed = url.trim();
            if !(trimmed.starts_with("http://")
                || trimmed.starts_with("https://")
                || trimmed.starts_with("file://"))
            {
                return Err(LaunchError::InvalidUrl(url.clone()));
            }
            let opener = match os {
                HostOs::MacOs => "/usr/bin/open",
                HostOs::Linux => "xdg-open",
            };
            Ok(LaunchPlan {
                program: opener.into(),
                args: vec![trimmed.to_string()],
                cwd: None,
            })
        }
    }
}

/// Spawn the resolved launch plan detached from standard IO.
pub fn execute_launch_plan(plan: &LaunchPlan) -> Result<(), LaunchError> {
    let mut cmd = Command::new(&plan.program);
    cmd.args(&plan.args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Some(ref cwd) = plan.cwd {
        cmd.current_dir(cwd);
    }
    cmd.spawn()
        .map(|_| ())
        .map_err(|err| LaunchError::SpawnFailed(err.to_string()))
}
