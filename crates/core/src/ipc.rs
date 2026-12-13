use std::fs;
use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use thiserror::Error;

const MAX_IPC_LINE_BYTES: u64 = 64 * 1024;
const IPC_IO_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum IpcCommand {
    TogglePeek,
    ToggleHiddenAll,
    ToggleGroup { id: String },
    ToggleDesktop,
    NextPage,
    PrevPage,
    SwitchPage { page: u32 },
    MoveToPage { id: String, page: u32 },
    ToggleRollUp { id: String },
    MoveResize {
        id: String,
        x: i32,
        y: i32,
        width: u32,
        height: u32,
    },
    OpenManager,
    ReloadConfig,
    Ping,
    Quit,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum IpcResponse {
    Ok,
    Pong,
    Error { message: String },
}

#[derive(Debug, Error)]
pub enum IpcError {
    #[error("IPC I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("IPC protocol parse error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("daemon is not running at {0}")]
    NotRunning(PathBuf),
    #[error("IPC peer timed out at {0}")]
    Timeout(PathBuf),
}

pub enum BindOutcome {
    Bound(IpcListener),
    AlreadyRunning,
}

#[cfg(unix)]
pub struct IpcListener {
    inner: std::os::unix::net::UnixListener,
    socket_path: PathBuf,
}

#[cfg(not(unix))]
pub struct IpcListener {
    inner: std::net::TcpListener,
    socket_path: PathBuf,
}

impl Drop for IpcListener {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.socket_path);
    }
}

fn handle_stream<S, F>(mut stream: S, handler: F) -> Result<IpcCommand, IpcError>
where
    S: Read + Write,
    F: FnOnce(&IpcCommand) -> IpcResponse,
{
    let mut line = String::new();
    {
        let limited = (&mut stream).take(MAX_IPC_LINE_BYTES);
        let mut reader = BufReader::new(limited);
        reader.read_line(&mut line)?;
    }
    let cmd: IpcCommand = serde_json::from_str(line.trim())?;
    let resp = handler(&cmd);
    let mut payload = serde_json::to_string(&resp)?;
    payload.push('\n');
    stream.write_all(payload.as_bytes())?;
    stream.flush()?;
    Ok(cmd)
}

fn roundtrip_stream<S: Read + Write>(
    mut stream: S,
    socket_path: &Path,
    cmd: &IpcCommand,
) -> Result<IpcResponse, IpcError> {
    let mut payload = serde_json::to_string(cmd)?;
    payload.push('\n');
    stream.write_all(payload.as_bytes()).map_err(|e| map_io_err(e, socket_path))?;
    stream.flush().map_err(|e| map_io_err(e, socket_path))?;

    let mut line = String::new();
    let limited = (&mut stream).take(MAX_IPC_LINE_BYTES);
    let mut reader = BufReader::new(limited);
    reader
        .read_line(&mut line)
        .map_err(|e| map_io_err(e, socket_path))?;
    let resp: IpcResponse = serde_json::from_str(line.trim())?;
    Ok(resp)
}

fn map_io_err(err: std::io::Error, socket_path: &Path) -> IpcError {
    match err.kind() {
        ErrorKind::TimedOut | ErrorKind::WouldBlock => IpcError::Timeout(socket_path.to_path_buf()),
        ErrorKind::ConnectionRefused | ErrorKind::NotFound => {
            IpcError::NotRunning(socket_path.to_path_buf())
        }
        _ => IpcError::Io(err),
    }
}

impl IpcListener {
    pub fn socket_path(&self) -> &Path {
        &self.socket_path
    }

    pub fn accept_one<F>(&self, handler: F) -> Result<IpcCommand, IpcError>
    where
        F: FnOnce(&IpcCommand) -> IpcResponse,
    {
        let (stream, _) = self.inner.accept()?;
        let _ = stream.set_read_timeout(Some(IPC_IO_TIMEOUT));
        let _ = stream.set_write_timeout(Some(IPC_IO_TIMEOUT));
        handle_stream(stream, handler)
    }
}

/// Attempt to bind a single-instance IPC listener at `socket_path`.
/// Only unlinks an existing socket file when `Ping` proves the peer is dead (`NotRunning`),
/// never on timeout or permission errors.
pub fn bind_single_instance(socket_path: &Path) -> Result<BindOutcome, IpcError> {
    if let Some(parent) = socket_path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }

    if socket_path.exists() {
        #[cfg(unix)]
        {
            use std::os::unix::fs::FileTypeExt;
            let is_socket = fs::symlink_metadata(socket_path)
                .map(|m| m.file_type().is_socket())
                .unwrap_or(false);
            if !is_socket {
                let _ = fs::remove_file(socket_path);
            }
        }
    }

    if socket_path.exists() {
        match send_command(socket_path, &IpcCommand::Ping) {
            Ok(IpcResponse::Pong) | Err(IpcError::Timeout(_)) => {
                return Ok(BindOutcome::AlreadyRunning);
            }
            Err(IpcError::NotRunning(_)) => {
                let _ = fs::remove_file(socket_path);
            }
            Err(err) => return Err(err),
            Ok(_) => return Ok(BindOutcome::AlreadyRunning),
        }
    }

    #[cfg(unix)]
    {
        let inner = std::os::unix::net::UnixListener::bind(socket_path)?;
        Ok(BindOutcome::Bound(IpcListener {
            inner,
            socket_path: socket_path.to_path_buf(),
        }))
    }

    #[cfg(not(unix))]
    {
        let inner = std::net::TcpListener::bind("127.0.0.1:0")?;
        let port = inner.local_addr()?.port();
        fs::write(socket_path, port.to_string())?;
        Ok(BindOutcome::Bound(IpcListener {
            inner,
            socket_path: socket_path.to_path_buf(),
        }))
    }
}

/// Send a single `IpcCommand` to the running daemon at `socket_path`.
pub fn send_command(socket_path: &Path, cmd: &IpcCommand) -> Result<IpcResponse, IpcError> {
    if !socket_path.exists() {
        return Err(IpcError::NotRunning(socket_path.to_path_buf()));
    }

    #[cfg(unix)]
    {
        let stream = std::os::unix::net::UnixStream::connect(socket_path)
            .map_err(|e| map_io_err(e, socket_path))?;
        let _ = stream.set_read_timeout(Some(IPC_IO_TIMEOUT));
        let _ = stream.set_write_timeout(Some(IPC_IO_TIMEOUT));
        roundtrip_stream(stream, socket_path, cmd)
    }

    #[cfg(not(unix))]
    {
        let raw = fs::read_to_string(socket_path).map_err(|e| map_io_err(e, socket_path))?;
        let Ok(port) = raw.trim().parse::<u16>() else {
            return Err(IpcError::NotRunning(socket_path.to_path_buf()));
        };
        let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
        let stream = std::net::TcpStream::connect_timeout(&addr, Duration::from_millis(500))
            .map_err(|e| map_io_err(e, socket_path))?;
        let _ = stream.set_read_timeout(Some(IPC_IO_TIMEOUT));
        let _ = stream.set_write_timeout(Some(IPC_IO_TIMEOUT));
        roundtrip_stream(stream, socket_path, cmd)
    }
}
