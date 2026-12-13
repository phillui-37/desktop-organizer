use desktop_organizer_core::ipc::IpcCommand;
use desktop_organizer_core::state::{ConnectedMonitor, LayerShellCapability};
use raw_window_handle::RawWindowHandle;

use crate::{
    DesktopWindowBackend, HotkeyBackend, HotkeyRegistrationResult, PlatformError,
    SurfaceVisualOptions, TrayBackend, WindowRole,
};

#[derive(Clone, Debug)]
pub struct StubWindowBackend {
    capability: LayerShellCapability,
    monitors: Vec<ConnectedMonitor>,
}

impl Default for StubWindowBackend {
    fn default() -> Self {
        Self::with_capability(LayerShellCapability::Supported)
    }
}

impl StubWindowBackend {
    pub fn with_capability(capability: LayerShellCapability) -> Self {
        Self {
            capability,
            monitors: vec![ConnectedMonitor {
                id: "PRIMARY".into(),
                width: 1920,
                height: 1080,
                is_active: true,
                is_primary: true,
            }],
        }
    }
}

impl DesktopWindowBackend for StubWindowBackend {
    fn layer_shell_capability(&self) -> LayerShellCapability {
        self.capability
    }

    fn list_monitors(&self) -> Vec<ConnectedMonitor> {
        self.monitors.clone()
    }

    fn configure_surface(
        &self,
        _handle: RawWindowHandle,
        _role: WindowRole,
        _visual: SurfaceVisualOptions,
    ) -> Result<(), PlatformError> {
        Ok(())
    }
}

#[derive(Default)]
pub struct StubHotkeyBackend {
    registered: Vec<(String, IpcCommand)>,
}

impl StubHotkeyBackend {
    pub fn registered(&self) -> &[(String, IpcCommand)] {
        &self.registered
    }
}

impl HotkeyBackend for StubHotkeyBackend {
    fn register_hotkeys(
        &mut self,
        bindings: Vec<(String, IpcCommand)>,
    ) -> Vec<HotkeyRegistrationResult> {
        self.registered.clear();
        bindings
            .into_iter()
            .map(|(accelerator, command)| {
                if accelerator.trim().is_empty() {
                    HotkeyRegistrationResult {
                        accelerator,
                        command,
                        registered: false,
                        error: Some("empty hotkey accelerator".into()),
                    }
                } else {
                    self.registered.push((accelerator.clone(), command.clone()));
                    HotkeyRegistrationResult {
                        accelerator,
                        command,
                        registered: true,
                        error: None,
                    }
                }
            })
            .collect()
    }
}

#[derive(Default)]
pub struct StubTrayBackend {
    pub available: bool,
    pub hidden_groups: Vec<(String, String)>,
}

impl TrayBackend for StubTrayBackend {
    fn is_available(&self) -> bool {
        self.available
    }

    fn rebuild_menu(&mut self, hidden_groups: &[(String, String)]) {
        self.hidden_groups = hidden_groups.to_vec();
    }
}
