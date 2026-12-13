pub mod appearance;
pub mod desktop_click;
pub mod hotkeys;
pub mod stub;
pub mod watcher;

#[cfg(target_os = "macos")]
pub mod macos;

#[cfg(target_os = "linux")]
pub mod linux_tray;
#[cfg(target_os = "linux")]
pub mod linux_wayland;
#[cfg(target_os = "linux")]
pub mod linux_x11;

#[cfg(target_os = "windows")]
pub mod windows;

use desktop_organizer_core::config::BlurMode;
use desktop_organizer_core::ipc::IpcCommand;
use desktop_organizer_core::state::{ConnectedMonitor, LayerShellCapability};
use raw_window_handle::RawWindowHandle;
use thiserror::Error;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum WindowRole {
    NormalDesktop,
    UnifiedOverlay,
    Manager,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct SurfaceBounds {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct SurfaceVisualOptions {
    pub opacity: f32,
    pub blur_mode: BlurMode,
    pub bounds: Option<SurfaceBounds>,
}

#[derive(Debug, Error)]
pub enum PlatformError {
    #[error("unsupported raw window handle on current backend")]
    UnsupportedHandle,
    #[error("platform operation failed: {0}")]
    Backend(String),
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum LayerShellProbeError {
    NotSupported,
}

/// Map a Wayland `zwlr_layer_shell_v1` probe result to `LayerShellCapability`.
pub fn classify_layer_shell_probe(
    result: Result<(), LayerShellProbeError>,
) -> LayerShellCapability {
    match result {
        Ok(()) => LayerShellCapability::Supported,
        Err(LayerShellProbeError::NotSupported) => LayerShellCapability::UnsupportedGnomeFallback,
    }
}

pub trait DesktopWindowBackend: Send + Sync {
    fn layer_shell_capability(&self) -> LayerShellCapability;
    fn list_monitors(&self) -> Vec<ConnectedMonitor>;
    fn configure_surface(
        &self,
        handle: RawWindowHandle,
        role: WindowRole,
        visual: SurfaceVisualOptions,
    ) -> Result<(), PlatformError>;
    /// Immediately hide/unmap a native window before GPUI tears it down (critical on macOS
    /// so dismissed Hidden/Peek NSPanels never linger onscreen in WindowServer).
    fn unmap_surface(&self, _handle: RawWindowHandle) -> Result<(), PlatformError> {
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HotkeyRegistrationResult {
    pub accelerator: String,
    pub command: IpcCommand,
    pub registered: bool,
    pub error: Option<String>,
}

pub trait HotkeyBackend: Send + Sync {
    fn register_hotkeys(
        &mut self,
        bindings: Vec<(String, IpcCommand)>,
    ) -> Vec<HotkeyRegistrationResult>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TrayAction {
    Trigger(IpcCommand),
}

pub trait TrayBackend: Send + Sync {
    fn is_available(&self) -> bool;
    fn rebuild_menu(&mut self, hidden_groups: &[(String, String)]);
}

/// Construct the default window backend for the current OS.
pub fn default_window_backend() -> Box<dyn DesktopWindowBackend> {
    #[cfg(target_os = "macos")]
    {
        Box::new(macos::MacOsWindowBackend)
    }
    #[cfg(target_os = "linux")]
    {
        if std::env::var_os("WAYLAND_DISPLAY").is_some() {
            Box::new(linux_wayland::LinuxWaylandBackend::default())
        } else {
            Box::new(linux_x11::LinuxX11Backend)
        }
    }
    #[cfg(target_os = "windows")]
    {
        Box::new(windows::WindowsWindowBackend)
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    {
        Box::new(stub::StubWindowBackend::default())
    }
}
