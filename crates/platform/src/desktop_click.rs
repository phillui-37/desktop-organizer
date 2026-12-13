//! Opt-in double-click empty desktop listener for toggling desktop fences (`ToggleDesktop`).
//!
//! Disabled by default (`config.double_click_desktop_hide = false`).
//! - Linux X11: listens for left-button presses on the root window where `child == NONE`
//!   (empty desktop wallpaper only), joining cleanly on `Drop`.
//! - Windows: detects empty desktop clicks (`Progman` / `WorkerW` / `SHELLDLL_DefView` / `SysListView32`)
//!   without installing invasive global hooks.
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

    /// Record a primary click at `(x, y)` and time `now`. Returns `true` when it completes
    /// a double-click, resetting internal state so triple-click does not fire twice.
    pub fn register_click(&mut self, x: i32, y: i32, now: Instant) -> bool {
        if let Some((lx, ly, lt)) = self.last_click {
            let dt = now.saturating_duration_since(lt);
            let dist = x.saturating_sub(lx).abs().saturating_add(y.saturating_sub(ly).abs());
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
    use x11rb::protocol::xproto::{ChangeWindowAttributesAux, ConnectionExt, EventMask};

    use super::{DesktopClickRuntime, DoubleClickDetector};

    pub fn start(on_double_click: Arc<dyn Fn() + Send + Sync>) -> DesktopClickRuntime {
        let Ok((conn, screen_num)) = x11rb::connect(None) else {
            return DesktopClickRuntime::default();
        };
        let root = conn.setup().roots[screen_num].root;
        let aux = ChangeWindowAttributesAux::new().event_mask(EventMask::BUTTON_PRESS);
        if conn
            .change_window_attributes(root, &aux)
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
                    Ok(Some(Event::ButtonPress(ev))) => {
                        if ev.detail == 1 && ev.child == x11rb::NONE {
                            if detector.register_click(
                                ev.root_x as i32,
                                ev.root_y as i32,
                                Instant::now(),
                            ) {
                                on_double_click();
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
                    if down && !was_down && on_desktop {
                        if detector.register_click(x, y, Instant::now()) {
                            on_double_click();
                        }
                    }
                    was_down = down;
                }
                thread::sleep(Duration::from_millis(20));
            }
        });

        DesktopClickRuntime {
            stop: Some(stop),
            thread: Some(handle),
        }
    }
}
