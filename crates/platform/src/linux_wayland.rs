//! Linux Wayland backend (`zwlr_layer_shell_v1` capability tracking).
//! GPUI 0.3.0 handles `WindowKind::LayerShell` natively; this module reports runtime
//! capability and GNOME Wayland degradation state.

use std::sync::atomic::{AtomicBool, Ordering};

use desktop_organizer_core::state::{ConnectedMonitor, LayerShellCapability};
use raw_window_handle::RawWindowHandle;

use crate::{
    DesktopWindowBackend, LayerShellProbeError, PlatformError, SurfaceVisualOptions, WindowRole,
    classify_layer_shell_probe,
};

pub struct LinuxWaylandBackend {
    layer_shell_supported: AtomicBool,
}

impl Default for LinuxWaylandBackend {
    fn default() -> Self {
        Self {
            layer_shell_supported: AtomicBool::new(true),
        }
    }
}

impl LinuxWaylandBackend {
    pub fn mark_layer_shell_unsupported(&self) {
        self.layer_shell_supported.store(false, Ordering::SeqCst);
    }
}

impl DesktopWindowBackend for LinuxWaylandBackend {
    fn layer_shell_capability(&self) -> LayerShellCapability {
        if self.layer_shell_supported.load(Ordering::SeqCst) {
            classify_layer_shell_probe(Ok(()))
        } else {
            classify_layer_shell_probe(Err(LayerShellProbeError::NotSupported))
        }
    }

    fn list_monitors(&self) -> Vec<ConnectedMonitor> {
        // Real monitor enumeration is supplied by GPUI's Display API on Wayland.
        vec![ConnectedMonitor {
            id: "wayland-default".into(),
            width: 1920,
            height: 1080,
            is_active: true,
            is_primary: true,
        }]
    }

    fn configure_surface(
        &self,
        _handle: RawWindowHandle,
        _role: WindowRole,
        _visual: SurfaceVisualOptions,
    ) -> Result<(), PlatformError> {
        // Wayland surface roles (`Layer::Bottom` vs `Layer::Overlay`) are configured via
        // `gpui::WindowKind::LayerShell` before window realization.
        Ok(())
    }
}
