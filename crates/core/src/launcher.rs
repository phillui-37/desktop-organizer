use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;

use thiserror::Error;

use crate::groups::LaunchTarget;
use crate::paths::{HostOs, current_home_dir, expand_tilde};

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

fn find_in_path(binary: &str) -> bool {
    let Some(path_var) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&path_var).any(|dir| dir.join(binary).is_file())
}

fn clean_cwd(cwd: &Option<PathBuf>, home_dir: &Path) -> Option<PathBuf> {
    cwd.as_ref()
        .filter(|p| !p.as_os_str().is_empty())
        .map(|p| expand_tilde(p, home_dir))
}

/// Build an OS-appropriate process launch plan without executing it.
pub fn build_launch_plan(target: &LaunchTarget, os: HostOs) -> Result<LaunchPlan, LaunchError> {
    build_launch_plan_with_home(target, os, &current_home_dir())
}

pub fn build_launch_plan_with_home(
    target: &LaunchTarget,
    os: HostOs,
    home_dir: &Path,
) -> Result<LaunchPlan, LaunchError> {
    match target {
        LaunchTarget::App { app_id } => match os {
            HostOs::MacOs => {
                if app_id.ends_with(".app") || app_id.contains('/') {
                    let path = expand_tilde(Path::new(app_id), home_dir);
                    if !path.exists() {
                        return Err(LaunchError::TargetNotFound(path));
                    }
                    Ok(LaunchPlan {
                        program: "/usr/bin/open".into(),
                        args: vec![path.to_string_lossy().into_owned()],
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
            HostOs::Linux => {
                let candidate = expand_tilde(Path::new(app_id), home_dir);
                if candidate.is_file() && app_id.ends_with(".desktop") {
                    Ok(LaunchPlan {
                        program: "gio".into(),
                        args: vec!["launch".into(), candidate.to_string_lossy().into_owned()],
                        cwd: None,
                    })
                } else if find_in_path("gtk-launch") || !find_in_path("gio") {
                    Ok(LaunchPlan {
                        program: "gtk-launch".into(),
                        args: vec![app_id.clone()],
                        cwd: None,
                    })
                } else {
                    Ok(LaunchPlan {
                        program: "gio".into(),
                        args: vec!["launch".into(), app_id.clone()],
                        cwd: None,
                    })
                }
            }
            HostOs::Windows => Ok(LaunchPlan {
                program: "cmd".into(),
                args: vec!["/C".into(), "start".into(), "".into(), app_id.clone()],
                cwd: None,
            }),
        },
        LaunchTarget::Portable {
            path,
            args,
            cwd,
            terminal,
        } => {
            let expanded = expand_tilde(path, home_dir);
            if !expanded.is_file() {
                return Err(LaunchError::TargetNotFound(expanded));
            }
            let resolved_cwd = clean_cwd(cwd, home_dir);
            if *terminal {
                match os {
                    HostOs::MacOs => {
                        let mut open_args = vec![
                            "-a".into(),
                            "Terminal".into(),
                            expanded.to_string_lossy().into_owned(),
                        ];
                        if !args.is_empty() {
                            open_args.push("--args".into());
                            open_args.extend(args.iter().cloned());
                        }
                        Ok(LaunchPlan {
                            program: "/usr/bin/open".into(),
                            args: open_args,
                            cwd: resolved_cwd,
                        })
                    }
                    HostOs::Linux => {
                        let term = std::env::var("TERMINAL")
                            .ok()
                            .map(|s| s.trim().to_string())
                            .filter(|s| !s.is_empty())
                            .unwrap_or_else(|| "x-terminal-emulator".to_string());
                        let mut term_args =
                            vec!["-e".into(), expanded.to_string_lossy().into_owned()];
                        term_args.extend(args.iter().cloned());
                        Ok(LaunchPlan {
                            program: term,
                            args: term_args,
                            cwd: resolved_cwd,
                        })
                    }
                    HostOs::Windows => {
                        let mut cmd_args =
                            vec!["/K".into(), expanded.to_string_lossy().into_owned()];
                        cmd_args.extend(args.iter().cloned());
                        Ok(LaunchPlan {
                            program: "cmd".into(),
                            args: cmd_args,
                            cwd: resolved_cwd,
                        })
                    }
                }
            } else {
                Ok(LaunchPlan {
                    program: expanded.to_string_lossy().into_owned(),
                    args: args.clone(),
                    cwd: resolved_cwd,
                })
            }
        }
        LaunchTarget::Folder { path } => {
            let expanded = expand_tilde(path, home_dir);
            if !expanded.is_dir() {
                return Err(LaunchError::TargetNotFound(expanded));
            }
            let opener = match os {
                HostOs::MacOs => "/usr/bin/open",
                HostOs::Linux => "xdg-open",
                HostOs::Windows => "explorer.exe",
            };
            Ok(LaunchPlan {
                program: opener.into(),
                args: vec![expanded.to_string_lossy().into_owned()],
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
            match os {
                HostOs::MacOs => Ok(LaunchPlan {
                    program: "/usr/bin/open".into(),
                    args: vec![trimmed.to_string()],
                    cwd: None,
                }),
                HostOs::Linux => Ok(LaunchPlan {
                    program: "xdg-open".into(),
                    args: vec![trimmed.to_string()],
                    cwd: None,
                }),
                HostOs::Windows => Ok(LaunchPlan {
                    program: "cmd".into(),
                    args: vec!["/C".into(), "start".into(), "".into(), trimmed.to_string()],
                    cwd: None,
                }),
            }
        }
    }
}

/// Spawn the resolved launch plan detached from standard IO, reaping the child on a
/// background thread so long-running Unix daemons do not accumulate zombie processes.
pub fn execute_launch_plan(plan: &LaunchPlan) -> Result<(), LaunchError> {
    let mut cmd = Command::new(&plan.program);
    cmd.args(&plan.args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Some(ref cwd) = plan.cwd {
        if !cwd.as_os_str().is_empty() {
            cmd.current_dir(cwd);
        }
    }
    let mut child = cmd
        .spawn()
        .map_err(|err| LaunchError::SpawnFailed(err.to_string()))?;
    thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}
