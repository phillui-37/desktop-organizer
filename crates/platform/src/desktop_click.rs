//! Opt-in double-click empty desktop listener for toggling desktop fences (`ToggleDesktop`).
//!
//! Disabled by default (`config.double_click_desktop_hide = false`).
//! - Linux X11: uses multi-client XInput2 (`XIEventMask::RAW_BUTTON_PRESS`) so it never
//!   conflicts with WM core `ButtonPressMask` grabs, verifying clicks land on empty root
//!   or a non-organizer `_NET_WM_WINDOW_TYPE_DESKTOP` window.
//! - Windows: detects clicks on desktop container surfaces (`Progman` / `SHELLDLL_DefView` /
//!   desktop `WorkerW`) and resets state across non-desktop clicks.
//! - Wayland & macOS: never steals Wayland compositor clicks or triggers macOS Accessibility prompts.

use std::sync::Arc;
use std::time::{Duration, Instant};

/// Deterministic double-click recognizer with spatial tolerance and triple-click debounce.
#[derive(Clone, Debug)]
pub struct DoubleClickDetector {
    max_interval: Duration,
    max_distance_px: i32,
    last_click: Option<(i32, i32, Instant)>,
}

impl Default for DoubleClickDetector {
    fn default() -> Self {
        Self::new(Duration::from_millis(400), 8)
    }
}

impl DoubleClickDetector {
    pub fn new(max_interval: Duration, max_distance_px: i32) -> Self {
        Self {
            max_interval,
            max_distance_px: max_distance_px.max(0),
            last_click: None,
        }
    }

    pub fn reset(&mut self) {
        self.last_click = None;
    }

    /// Record a primary click at `(x, y)` and time `now`. Returns `true` when it completes
    /// a double-click, resetting internal state so triple-click does not fire twice.
    pub fn register_click(&mut self, x: i32, y: i32, now: Instant) -> bool {
        if let Some((lx, ly, lt)) = self.last_click {
            let dt = now.saturating_duration_since(lt);
            let dist = x
                .saturating_sub(lx)
                .abs()
                .saturating_add(y.saturating_sub(ly).abs());
            if dt <= self.max_interval && dist <= self.max_distance_px {
                self.last_click = None;
                return true;
            }
        }
        self.last_click = Some((x, y, now));
        false
    }
}

/// Active background handle for the opt-in empty-desktop double-click listener.
/// Dropping stops and joins the background thread cleanly.
#[derive(Default)]
pub struct DesktopClickRuntime {
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    stop: Option<Arc<std::sync::atomic::AtomicBool>>,
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Drop for DesktopClickRuntime {
    fn drop(&mut self) {
        #[cfg(any(target_os = "linux", target_os = "windows"))]
        {
            if let Some(ref stop) = self.stop {
                stop.store(true, std::sync::atomic::Ordering::Release);
            }
            if let Some(handle) = self.thread.take() {
                let _ = handle.join();
            }
        }
    }
}

/// Start the opt-in empty-desktop double-click listener when supported by the active platform.
pub fn start_desktop_double_click_listener(
    on_double_click: Arc<dyn Fn() + Send + Sync>,
) -> DesktopClickRuntime {
    #[cfg(target_os = "linux")]
    {
        if std::env::var_os("WAYLAND_DISPLAY").is_none() && std::env::var_os("DISPLAY").is_some() {
            return linux_x11_click::start(on_double_click);
        }
        return DesktopClickRuntime::default();
    }

    #[cfg(target_os = "windows")]
    {
        return windows_click::start(on_double_click);
    }

    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        let _ = on_double_click;
        DesktopClickRuntime::default()
    }
}

#[cfg(target_os = "linux")]
mod linux_x11_click {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread;
    use std::time::{Duration, Instant};

    use x11rb::connection::Connection;
    use x11rb::protocol::Event;
    use x11rb::protocol::xinput::{self, ConnectionExt as _, EventMask as XiEventMask, XIEventMask};
    use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _};

    use super::{DesktopClickRuntime, DoubleClickDetector};

    fn is_desktop_background_window(
        conn: &impl Connection,
        win: u32,
        wm_type: u32,
        desktop_type: u32,
    ) -> bool {
        if win == x11rb::NONE {
            return true;
        }
        // Never treat our own desktop-organizer fence windows as empty wallpaper.
        if let Some(prop) = conn
            .get_property(false, win, AtomEnum::WM_CLASS, AtomEnum::STRING, 0, 128)
            .ok()
            .and_then(|c| c.reply().ok())
        {
            if String::from_utf8_lossy(&prop.value)
                .to_ascii_lowercase()
                .contains("desktop-organizer")
            {
                return false;
            }
        }
        if let Some(prop) = conn
            .get_property(false, win, wm_type, AtomEnum::ATOM, 0, 8)
            .ok()
            .and_then(|c| c.reply().ok())
        {
            if let Some(mut atoms) = prop.value32() {
                if atoms.any(|a| a == desktop_type) {
                    return true;
                }
            }
        }
        false
    }

    pub fn start(on_double_click: Arc<dyn Fn() + Send + Sync>) -> DesktopClickRuntime {
        let Ok((conn, screen_num)) = x11rb::connect(None) else {
            return DesktopClickRuntime::default();
        };
        if conn
            .xinput_xi_query_version(2, 0)
            .ok()
            .and_then(|c| c.reply().ok())
            .is_none()
        {
            return DesktopClickRuntime::default();
        }
        let root = conn.setup().roots[screen_num].root;
        let wm_type = conn
            .intern_atom(false, b"_NET_WM_WINDOW_TYPE")
            .ok()
            .and_then(|c| c.reply().ok())
            .map(|r| r.atom)
            .unwrap_or(0);
        let desktop_type = conn
            .intern_atom(false, b"_NET_WM_WINDOW_TYPE_DESKTOP")
            .ok()
            .and_then(|c| c.reply().ok())
            .map(|r| r.atom)
            .unwrap_or(0);

        let masks = [XiEventMask {
            deviceid: u16::from(xinput::Device::ALL_MASTER),
            mask: vec![XIEventMask::RAW_BUTTON_PRESS],
        }];
        if conn
            .xinput_xi_select_events(root, &masks)
            .ok()
            .and_then(|c| c.check().ok())
            .is_none()
        {
            return DesktopClickRuntime::default();
        }
        let _ = conn.flush();

        let stop = Arc::new(AtomicBool::new(false));
        let stop_thread = Arc::clone(&stop);
        let handle = thread::spawn(move || {
            let mut detector = DoubleClickDetector::default();
            while !stop_thread.load(Ordering::Acquire) {
                match conn.poll_for_event() {
                    Ok(Some(Event::XinputRawButtonPress(ev))) => {
                        if ev.detail != 1 {
                            continue;
                        }
                        if let Some(ptr) = conn
                            .query_pointer(root)
                            .ok()
                            .and_then(|c| c.reply().ok())
                        {
                            if is_desktop_background_window(&conn, ptr.child, wm_type, desktop_type)
                            {
                                if detector.register_click(
                                    ptr.root_x as i32,
                                    ptr.root_y as i32,
                                    Instant::now(),
                                ) {
                                    on_double_click();
                                }
                            } else {
                                detector.reset();
                            }
                        }
                    }
                    Ok(Some(_)) => continue,
                    Ok(None) => thread::sleep(Duration::from_millis(25)),
                    Err(_) => break,
                }
            }
        });

        DesktopClickRuntime {
            stop: Some(stop),
            thread: Some(handle),
        }
    }
}

#[cfg(target_os = "windows")]
mod windows_click {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread;
    use std::time::{Duration, Instant};

    use super::{DesktopClickRuntime, DoubleClickDetector};

    pub fn start(on_double_click: Arc<dyn Fn() + Send + Sync>) -> DesktopClickRuntime {
        let stop = Arc::new(AtomicBool::new(false));
        let stop_thread = Arc::clone(&stop);
        let handle = thread::spawn(move || {
            let mut detector = DoubleClickDetector::default();
            let mut was_down = false;
            while !stop_thread.load(Ordering::Acquire) {
                if let Some((down, x, y, on_desktop)) = crate::windows::poll_primary_desktop_click()
                {
                    if down && !was_down {
                        if on_desktop {
                            if detector.register_click(x, y, Instant::now()) {
                                on_double_click();
                            }
                        } else {
                            detector.reset();
                        }
                    }
                    was_down = down;
                }
                thread::sleep(Duration::from_millis(16));
            }
        });

        DesktopClickRuntime {
            stop: Some(stop),
            thread: Some(handle),
        }
    }
}
