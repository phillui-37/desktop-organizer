//! Cleanroom Windows Win32/DWM backend:
//! - Desktop-pinned Normal fences via `HWND_BOTTOM` + `WS_EX_TOOLWINDOW` (skips taskbar/Alt-Tab
//!   while keeping keyboard focus functional for inline filtering and tag editing)
//! - Topmost Peek/Hidden overlays via `HWND_TOPMOST` + `WS_EX_TOOLWINDOW`
//! - DWM rounded corners (`DWMWA_WINDOW_CORNER_PREFERENCE`), letting GPUI own HiDPI bounds
//!   and acrylic/transparent backdrop cleanly without Win11 inactive-gray conflict
//! - `EnumDisplayMonitors` + cursor active-monitor tracking, `SPI_GETDESKWALLPAPER`,
//!   Registry dark/accent hints, and empty-desktop hit testing.

use std::ffi::c_void;
use std::path::PathBuf;

use desktop_organizer_core::state::{ConnectedMonitor, LayerShellCapability};
use desktop_organizer_theme::palette::SystemColorHints;
use desktop_organizer_theme::schema::RgbaColor;
use raw_window_handle::RawWindowHandle;
use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM, POINT, RECT};
use windows_sys::Win32::Graphics::Dwm::{
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute,
};
use windows_sys::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO,
    MONITORINFOEXW, MonitorFromPoint,
};
use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, GWL_EXSTYLE, GWL_STYLE, GetClassNameW, GetCursorPos, GetWindowLongW,
    HWND_BOTTOM, HWND_TOPMOST, MONITORINFOF_PRIMARY, SPI_GETDESKWALLPAPER, SW_HIDE,
    SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowLongW, SetWindowPos,
    ShowWindow, SystemParametersInfoW, WS_CAPTION, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
    WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_POPUP, WS_SYSMENU, WS_THICKFRAME, WindowFromPoint,
};

use crate::{DesktopWindowBackend, PlatformError, SurfaceVisualOptions, WindowRole};

pub struct WindowsWindowBackend;

struct EnumState {
    active_hmon: HMONITOR,
    monitors: Vec<ConnectedMonitor>,
}

unsafe extern "system" fn enum_monitor_proc(
    hmonitor: HMONITOR,
    _hdc: HDC,
    _rect: *mut RECT,
    data: LPARAM,
) -> BOOL {
    let state = unsafe { &mut *(data as *mut EnumState) };
    let mut info: MONITORINFOEXW = unsafe { std::mem::zeroed() };
    info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
    let ok = unsafe { GetMonitorInfoW(hmonitor, (&mut info.monitorInfo) as *mut MONITORINFO) };
    if ok != 0 {
        let len = info
            .szDevice
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(info.szDevice.len());
        let raw_name = String::from_utf16_lossy(&info.szDevice[..len]);
        let id = raw_name.trim_start_matches(r"\\.\").trim().to_string();
        let rc = info.monitorInfo.rcMonitor;
        let width = rc.right.saturating_sub(rc.left).max(1) as u32;
        let height = rc.bottom.saturating_sub(rc.top).max(1) as u32;
        let is_primary = (info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY) != 0;
        let is_active = if !state.active_hmon.is_null() {
            hmonitor == state.active_hmon
        } else {
            is_primary
        };
        state.monitors.push(ConnectedMonitor {
            id: if id.is_empty() {
                format!("DISPLAY{}", state.monitors.len() + 1)
            } else {
                id
            },
            width,
            height,
            is_active,
            is_primary,
        });
    }
    1
}

fn apply_dwm_rounded_corners(hwnd: HWND) {
    let corner_pref: u32 = DWMWCP_ROUND as u32;
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE as u32,
            (&corner_pref as *const u32).cast::<c_void>(),
            std::mem::size_of::<u32>() as u32,
        );
    }
}

impl DesktopWindowBackend for WindowsWindowBackend {
    fn layer_shell_capability(&self) -> LayerShellCapability {
        LayerShellCapability::Supported
    }

    fn list_monitors(&self) -> Vec<ConnectedMonitor> {
        let mut pt = POINT { x: 0, y: 0 };
        let active_hmon = if unsafe { GetCursorPos(&mut pt) } != 0 {
            unsafe { MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST) }
        } else {
            std::ptr::null_mut()
        };

        let mut state = EnumState {
            active_hmon,
            monitors: Vec::new(),
        };
        unsafe {
            let _ = EnumDisplayMonitors(
                std::ptr::null_mut(),
                std::ptr::null(),
                Some(enum_monitor_proc),
                (&mut state as *mut EnumState) as LPARAM,
            );
        }
        if state.monitors.is_empty() {
            state.monitors.push(ConnectedMonitor {
                id: "DISPLAY1".into(),
                width: 1920,
                height: 1080,
                is_active: true,
                is_primary: true,
            });
        } else if !state.monitors.iter().any(|m| m.is_primary) {
            state.monitors[0].is_primary = true;
        }
        if !state.monitors.iter().any(|m| m.is_active) {
            state.monitors[0].is_active = true;
        }
        state.monitors
    }

    fn configure_surface(
        &self,
        handle: RawWindowHandle,
        role: WindowRole,
        _visual: SurfaceVisualOptions,
    ) -> Result<(), PlatformError> {
        let RawWindowHandle::Win32(win32) = handle else {
            return Err(PlatformError::UnsupportedHandle);
        };
        let hwnd = win32.hwnd.get() as HWND;

        match role {
            WindowRole::NormalDesktop => {
                unsafe {
                    let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
                    let stripped = (style
                        & !(WS_CAPTION
                            | WS_THICKFRAME
                            | WS_MINIMIZEBOX
                            | WS_MAXIMIZEBOX
                            | WS_SYSMENU))
                        | WS_POPUP;
                    SetWindowLongW(hwnd, GWL_STYLE, stripped as i32);

                    // WS_EX_TOOLWINDOW hides Normal fences from taskbar/Alt-Tab while still
                    // allowing click-to-focus keyboard input for inline filtering & tag editing.
                    let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
                    let next_ex = (ex & !WS_EX_APPWINDOW) | WS_EX_TOOLWINDOW;
                    SetWindowLongW(hwnd, GWL_EXSTYLE, next_ex as i32);
                }

                apply_dwm_rounded_corners(hwnd);

                // Keep SWP_NOMOVE | SWP_NOSIZE so GPUI preserves HiDPI-scaled window bounds.
                unsafe {
                    let _ = SetWindowPos(
                        hwnd,
                        HWND_BOTTOM,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                    );
                }
            }
            WindowRole::UnifiedOverlay => {
                unsafe {
                    let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
                    let stripped =
                        (style & !(WS_CAPTION | WS_THICKFRAME | WS_SYSMENU)) | WS_POPUP;
                    SetWindowLongW(hwnd, GWL_STYLE, stripped as i32);

                    let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
                    let next_ex = (ex & !WS_EX_APPWINDOW) | WS_EX_TOOLWINDOW;
                    SetWindowLongW(hwnd, GWL_EXSTYLE, next_ex as i32);
                }
                apply_dwm_rounded_corners(hwnd);
                unsafe {
                    let _ = SetWindowPos(
                        hwnd,
                        HWND_TOPMOST,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_FRAMECHANGED,
                    );
                }
            }
            WindowRole::Manager => {}
        }

        Ok(())
    }

    fn unmap_surface(&self, handle: RawWindowHandle) -> Result<(), PlatformError> {
        let RawWindowHandle::Win32(win32) = handle else {
            return Err(PlatformError::UnsupportedHandle);
        };
        let hwnd = win32.hwnd.get() as HWND;
        unsafe {
            let _ = ShowWindow(hwnd, SW_HIDE);
        }
        Ok(())
    }
}

/// Read the active desktop wallpaper file path via `SystemParametersInfoW(SPI_GETDESKWALLPAPER)`.
pub fn detect_windows_wallpaper() -> Option<PathBuf> {
    let mut buf = [0u16; 1024];
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETDESKWALLPAPER,
            buf.len() as u32,
            buf.as_mut_ptr().cast::<c_void>(),
            0,
        )
    };
    if ok == 0 {
        return None;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    let path = PathBuf::from(String::from_utf16_lossy(&buf[..len]));
    path.is_file().then_some(path)
}

fn read_hkcu_dword(subkey: &str, value: &str) -> Option<u32> {
    let subkey_w: Vec<u16> = subkey.encode_utf16().chain(std::iter::once(0)).collect();
    let value_w: Vec<u16> = value.encode_utf16().chain(std::iter::once(0)).collect();
    let mut out: u32 = 0;
    let mut size: u32 = std::mem::size_of::<u32>() as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            subkey_w.as_ptr(),
            value_w.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&mut out as *mut u32).cast::<c_void>(),
            &mut size,
        )
    };
    (status == 0).then_some(out)
}

/// Read Windows dark/light preference and DWM accent color from `HKCU`.
pub fn detect_windows_appearance() -> SystemColorHints {
    let is_dark = read_hkcu_dword(
        r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
        "AppsUseLightTheme",
    )
    .map(|v| v == 0)
    .unwrap_or(true);

    // Windows DWM AccentColor DWORD is stored as 0xAABBGGRR.
    let accent = read_hkcu_dword(r"Software\Microsoft\Windows\DWM", "AccentColor").map(|abgr| {
        RgbaColor {
            r: (abgr & 0xff) as u8,
            g: ((abgr >> 8) & 0xff) as u8,
            b: ((abgr >> 16) & 0xff) as u8,
            a: 255,
        }
    });

    SystemColorHints { is_dark, accent }
}

fn window_class_name(hwnd: HWND) -> String {
    if hwnd.is_null() {
        return String::new();
    }
    let mut buf = [0u16; 128];
    let len = unsafe { GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
    if len <= 0 {
        String::new()
    } else {
        String::from_utf16_lossy(&buf[..len as usize])
    }
}

fn is_desktop_workerw(hwnd: HWND) -> bool {
    let defview: Vec<u16> = "SHELLDLL_DefView"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let child = unsafe {
        FindWindowExW(
            hwnd,
            std::ptr::null_mut(),
            defview.as_ptr(),
            std::ptr::null(),
        )
    };
    !child.is_null()
}

/// Non-invasive poll returning `(primary_button_down, cursor_x, cursor_y, cursor_over_empty_desktop)`.
/// Matches desktop container classes (`Progman`, `SHELLDLL_DefView`, or a `WorkerW` hosting
/// `SHELLDLL_DefView`) while excluding `SysListView32` icon hit areas and unrelated app windows.
pub fn poll_primary_desktop_click() -> Option<(bool, i32, i32, bool)> {
    let down = unsafe { (GetAsyncKeyState(VK_LBUTTON as i32) as u16 & 0x8000) != 0 };
    let mut pt = POINT { x: 0, y: 0 };
    if unsafe { GetCursorPos(&mut pt) } == 0 {
        return None;
    }
    let on_desktop = if down {
        let hwnd = unsafe { WindowFromPoint(pt) };
        let cls = window_class_name(hwnd);
        cls == "Progman"
            || cls == "SHELLDLL_DefView"
            || (cls == "WorkerW" && is_desktop_workerw(hwnd))
    } else {
        false
    };
    Some((down, pt.x, pt.y, on_desktop))
}
