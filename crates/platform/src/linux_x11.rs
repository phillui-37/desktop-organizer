//! Linux X11 backend: applies EWMH `_NET_WM_WINDOW_TYPE_DESKTOP` via ICCCM §4.1.4
//! `WithdrawWindow` (`UnmapWindow` + synthetic `UnmapNotify` + sync roundtrip),
//! `_MOTIF_WM_HINTS` borderless hints, `WM_NORMAL_HINTS` (`USPosition | USSize`),
//! and `_NET_WM_STATE` ClientMessage events via `x11rb`.

use desktop_organizer_core::state::{ConnectedMonitor, LayerShellCapability};
use raw_window_handle::RawWindowHandle;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{
    AtomEnum, ClientMessageData, ClientMessageEvent, ConfigureWindowAux, ConnectionExt, EventMask,
    PropMode, UNMAP_NOTIFY_EVENT, UnmapNotifyEvent,
};
use x11rb::wrapper::ConnectionExt as WrapperConnectionExt;

use crate::{DesktopWindowBackend, PlatformError, SurfaceVisualOptions, WindowRole};

const NET_WM_STATE_ADD: u32 = 1;
const US_POSITION: u32 = 1 << 0;
const US_SIZE: u32 = 1 << 1;

pub struct LinuxX11Backend;

fn intern(conn: &impl Connection, name: &[u8]) -> Result<u32, PlatformError> {
    conn.intern_atom(false, name)
        .map_err(|e| PlatformError::Backend(e.to_string()))?
        .reply()
        .map(|r| r.atom)
        .map_err(|e| PlatformError::Backend(e.to_string()))
}

fn send_wm_state_add(
    conn: &impl Connection,
    root: u32,
    window: u32,
    wm_state: u32,
    atom1: u32,
    atom2: u32,
) -> Result<(), PlatformError> {
    let event = ClientMessageEvent {
        response_type: x11rb::protocol::xproto::CLIENT_MESSAGE_EVENT,
        format: 32,
        sequence: 0,
        window,
        type_: wm_state,
        data: ClientMessageData::from([NET_WM_STATE_ADD, atom1, atom2, 1, 0]),
    };
    conn.send_event(
        false,
        root,
        EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
        event,
    )
    .map_err(|e| PlatformError::Backend(e.to_string()))?;
    Ok(())
}

/// ICCCM §4.1.4 WithdrawWindow: unmap window, send synthetic `UnmapNotify` to root,
/// and sync with the X server so the WM transitions the client cleanly to WithdrawnState.
fn withdraw_window(conn: &impl Connection, root: u32, x_win: u32) -> Result<(), PlatformError> {
    let _ = conn.unmap_window(x_win);
    let unmap_ev = UnmapNotifyEvent {
        response_type: UNMAP_NOTIFY_EVENT,
        sequence: 0,
        event: root,
        window: x_win,
        from_configure: false,
    };
    let _ = conn.send_event(
        false,
        root,
        EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
        unmap_ev,
    );
    conn.flush()
        .map_err(|e| PlatformError::Backend(e.to_string()))?;
    if let Ok(cookie) = conn.get_input_focus() {
        let _ = cookie.reply();
    }
    Ok(())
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
        visual: SurfaceVisualOptions,
    ) -> Result<(), PlatformError> {
        let RawWindowHandle::Xcb(xcb) = handle else {
            return Err(PlatformError::UnsupportedHandle);
        };
        let x_win = xcb.window.get();
        let (conn, screen_num) =
            x11rb::connect(None).map_err(|e| PlatformError::Backend(e.to_string()))?;
        let root = conn.setup().roots[screen_num].root;

        let wm_type = intern(&conn, b"_NET_WM_WINDOW_TYPE")?;
        let wm_state = intern(&conn, b"_NET_WM_STATE")?;

        match role {
            WindowRole::NormalDesktop => {
                let desktop_type = intern(&conn, b"_NET_WM_WINDOW_TYPE_DESKTOP")?;
                let below = intern(&conn, b"_NET_WM_STATE_BELOW")?;
                let sticky = intern(&conn, b"_NET_WM_STATE_STICKY")?;
                let skip_taskbar = intern(&conn, b"_NET_WM_STATE_SKIP_TASKBAR")?;
                let skip_pager = intern(&conn, b"_NET_WM_STATE_SKIP_PAGER")?;
                let motif_hints = intern(&conn, b"_MOTIF_WM_HINTS")?;

                // Withdraw cleanly before rewriting EWMH type/decorations/geometry so
                // reparenting WMs (KWin, Mutter, Xfwm4) drop SSD titlebars consistently.
                withdraw_window(&conn, root, x_win)?;

                let _ = conn.change_property32(
                    PropMode::REPLACE,
                    x_win,
                    motif_hints,
                    motif_hints,
                    &[2, 0, 0, 0, 0],
                );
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

                if let Some(bounds) = visual.bounds {
                    let w = bounds.width.max(1);
                    let h = bounds.height.max(1);
                    // ICCCM WM_SIZE_HINTS (18 x 32-bit fields): set USPosition | USSize.
                    let mut size_hints = [0u32; 18];
                    size_hints[0] = US_POSITION | US_SIZE;
                    size_hints[1] = bounds.x as u32;
                    size_hints[2] = bounds.y as u32;
                    size_hints[3] = w;
                    size_hints[4] = h;
                    let _ = conn.change_property32(
                        PropMode::REPLACE,
                        x_win,
                        AtomEnum::WM_NORMAL_HINTS,
                        AtomEnum::WM_SIZE_HINTS,
                        &size_hints,
                    );
                    let aux = ConfigureWindowAux::new()
                        .x(bounds.x)
                        .y(bounds.y)
                        .width(w)
                        .height(h);
                    let _ = conn.configure_window(x_win, &aux);
                }

                let _ = conn.map_window(x_win);
                if let Some(bounds) = visual.bounds {
                    let aux = ConfigureWindowAux::new()
                        .x(bounds.x)
                        .y(bounds.y)
                        .width(bounds.width.max(1))
                        .height(bounds.height.max(1));
                    let _ = conn.configure_window(x_win, &aux);
                }
                send_wm_state_add(&conn, root, x_win, wm_state, below, sticky)?;
                send_wm_state_add(&conn, root, x_win, wm_state, skip_taskbar, skip_pager)?;
            }
            WindowRole::UnifiedOverlay => {
                let above = intern(&conn, b"_NET_WM_STATE_ABOVE")?;
                let skip_taskbar = intern(&conn, b"_NET_WM_STATE_SKIP_TASKBAR")?;
                send_wm_state_add(&conn, root, x_win, wm_state, above, skip_taskbar)?;
            }
            WindowRole::Manager => {}
        }

        conn.flush()
            .map_err(|e| PlatformError::Backend(e.to_string()))?;
        Ok(())
    }
}
