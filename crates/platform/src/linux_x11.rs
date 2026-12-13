//! Linux X11 backend: applies EWMH `_NET_WM_WINDOW_TYPE_DESKTOP` and
//! `_NET_WM_STATE_{BELOW,STICKY,SKIP_TASKBAR,SKIP_PAGER}` via `x11rb` on GPUI X11 windows.

use desktop_organizer_core::state::{ConnectedMonitor, LayerShellCapability};
use raw_window_handle::RawWindowHandle;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{AtomEnum, ConnectionExt, PropMode};
use x11rb::wrapper::ConnectionExt as WrapperConnectionExt;

use crate::{DesktopWindowBackend, PlatformError, SurfaceVisualOptions, WindowRole};

pub struct LinuxX11Backend;

fn intern(conn: &impl Connection, name: &[u8]) -> Result<u32, PlatformError> {
    conn.intern_atom(false, name)
        .map_err(|e| PlatformError::Backend(e.to_string()))?
        .reply()
        .map(|r| r.atom)
        .map_err(|e| PlatformError::Backend(e.to_string()))
}

impl DesktopWindowBackend for LinuxX11Backend {
    fn layer_shell_capability(&self) -> LayerShellCapability {
        LayerShellCapability::Supported
    }

    fn list_monitors(&self) -> Vec<ConnectedMonitor> {
        vec![ConnectedMonitor {
            id: "x11-default".into(),
            width: 1920,
            height: 1080,
            is_active: true,
            is_primary: true,
        }]
    }

    fn configure_surface(
        &self,
        handle: RawWindowHandle,
        role: WindowRole,
        _visual: SurfaceVisualOptions,
    ) -> Result<(), PlatformError> {
        let RawWindowHandle::Xcb(xcb) = handle else {
            return Err(PlatformError::UnsupportedHandle);
        };
        let x_win = xcb.window.get();
        let (conn, _) =
            x11rb::connect(None).map_err(|e| PlatformError::Backend(e.to_string()))?;

        let wm_type = intern(&conn, b"_NET_WM_WINDOW_TYPE")?;
        let wm_state = intern(&conn, b"_NET_WM_STATE")?;

        match role {
            WindowRole::NormalDesktop => {
                let desktop_type = intern(&conn, b"_NET_WM_WINDOW_TYPE_DESKTOP")?;
                let below = intern(&conn, b"_NET_WM_STATE_BELOW")?;
                let sticky = intern(&conn, b"_NET_WM_STATE_STICKY")?;
                let skip_taskbar = intern(&conn, b"_NET_WM_STATE_SKIP_TASKBAR")?;
                let skip_pager = intern(&conn, b"_NET_WM_STATE_SKIP_PAGER")?;

                conn.change_property32(
                    PropMode::REPLACE,
                    x_win,
                    wm_type,
                    AtomEnum::ATOM,
                    &[desktop_type],
                )
                .map_err(|e| PlatformError::Backend(e.to_string()))?;
                conn.change_property32(
                    PropMode::REPLACE,
                    x_win,
                    wm_state,
                    AtomEnum::ATOM,
                    &[below, sticky, skip_taskbar, skip_pager],
                )
                .map_err(|e| PlatformError::Backend(e.to_string()))?;
            }
            WindowRole::UnifiedOverlay => {
                let above = intern(&conn, b"_NET_WM_STATE_ABOVE")?;
                let skip_taskbar = intern(&conn, b"_NET_WM_STATE_SKIP_TASKBAR")?;
                conn.change_property32(
                    PropMode::REPLACE,
                    x_win,
                    wm_state,
                    AtomEnum::ATOM,
                    &[above, skip_taskbar],
                )
                .map_err(|e| PlatformError::Backend(e.to_string()))?;
            }
            WindowRole::Manager => {}
        }

        conn.flush()
            .map_err(|e| PlatformError::Backend(e.to_string()))?;
        Ok(())
    }
}
