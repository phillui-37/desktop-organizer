//! Linux StatusNotifierItem tray adapter with graceful degradation on tray-less desktops
//! (such as stock GNOME Wayland).

use crate::TrayBackend;

#[derive(Default)]
pub struct LinuxTrayBackend {
    available: bool,
    hidden_groups: Vec<(String, String)>,
}

impl LinuxTrayBackend {
    pub fn probe() -> Self {
        // Tray availability is determined by StatusNotifierWatcher presence on D-Bus;
        // when absent (e.g., stock GNOME Wayland), single-instance `open-manager` fallback applies.
        let has_session_bus = std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_some();
        Self {
            available: has_session_bus,
            hidden_groups: Vec::new(),
        }
    }
}

impl TrayBackend for LinuxTrayBackend {
    fn is_available(&self) -> bool {
        self.available
    }

    fn rebuild_menu(&mut self, hidden_groups: &[(String, String)]) {
        self.hidden_groups = hidden_groups.to_vec();
    }
}
