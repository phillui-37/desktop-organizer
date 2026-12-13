use std::process::ExitCode;

use desktop_organizer_cli::parse_cli_args;
use desktop_organizer_core::ipc::{IpcResponse, send_command};
use desktop_organizer_core::paths::ConfigPaths;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cmd = match parse_cli_args(&args) {
        Ok(cmd) => cmd,
        Err(msg) => {
            eprintln!("{msg}");
            return ExitCode::from(2);
        }
    };

    let paths = ConfigPaths::from_current_env(None);
    match send_command(&paths.socket_path, &cmd) {
        Ok(IpcResponse::Ok | IpcResponse::Pong) => ExitCode::SUCCESS,
        Ok(IpcResponse::Error { message }) => {
            eprintln!("daemon error: {message}");
            ExitCode::FAILURE
        }
        Err(err) => {
            eprintln!("{err}");
            ExitCode::FAILURE
        }
    }
}
