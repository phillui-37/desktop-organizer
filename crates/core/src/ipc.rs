use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum IpcCommand {
    TogglePeek,
    ToggleHiddenAll,
    ToggleGroup { id: String },
    ToggleDesktop,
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
        let mut reader = BufReader::new(&mut stream);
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
    cmd: &IpcCommand,
) -> Result<IpcResponse, IpcError> {
    let mut payload = serde_json::to_string(cmd)?;
    payload.push('\n');
    stream.write_all(payload.as_bytes())?;
    stream.flush()?;

    let mut line = String::new();
    let mut reader = BufReader::new(&mut stream);
    reader.read_line(&mut line)?;
    let resp: IpcResponse = serde_json::from_str(line.trim())?;
    Ok(resp)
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
        handle_stream(stream, handler)
    }
}

/// Attempt to bind a single-instance IPC listener at `socket_path`.
/// If a socket file exists, probes it with `IpcCommand::Ping`; live daemons return
/// `BindOutcome::AlreadyRunning`, while dead/stale files are unlinked and rebound.
pub fn bind_single_instance(socket_path: &Path) -> Result<BindOutcome, IpcError> {
    if let Some(parent) = socket_path.parent() {
        fs::create_dir_all(parent)?;
    }

    if socket_path.exists() {
        if matches!(send_command(socket_path, &IpcCommand::Ping), Ok(IpcResponse::Pong)) {
            return Ok(BindOutcome::AlreadyRunning);
        }
        let _ = fs::remove_file(socket_path);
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
            .map_err(|_| IpcError::NotRunning(socket_path.to_path_buf()))?;
        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
        roundtrip_stream(stream, cmd)
    }

    #[cfg(not(unix))]
    {
        let raw = fs::read_to_string(socket_path)
            .map_err(|_| IpcError::NotRunning(socket_path.to_path_buf()))?;
        let port: u16 = raw
            .trim()
            .parse()
            .map_err(|_| IpcError::NotRunning(socket_path.to_path_buf()))?;
        let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
        let stream = std::net::TcpStream::connect_timeout(&addr, Duration::from_millis(500))
            .map_err(|_| IpcError::NotRunning(socket_path.to_path_buf()))?;
        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
        roundtrip_stream(stream, cmd)
    }
}
