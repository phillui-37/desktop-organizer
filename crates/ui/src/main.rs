use std::process::ExitCode;

use desktop_organizer_core::ipc::{BindOutcome, IpcCommand, bind_single_instance, send_command};
use desktop_organizer_core::paths::ConfigPaths;
use desktop_organizer_ui::app::run_daemon;

fn main() -> ExitCode {
    let paths = ConfigPaths::from_current_env(None);
    match bind_single_instance(&paths.socket_path) {
        Ok(BindOutcome::AlreadyRunning) => {
            let _ = send_command(&paths.socket_path, &IpcCommand::OpenManager);
            ExitCode::SUCCESS
        }
        Ok(BindOutcome::Bound(listener)) => {
            run_daemon(paths, listener);
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("failed to initialize desktop-organizer single-instance socket: {err}");
            ExitCode::FAILURE
        }
    }
}
