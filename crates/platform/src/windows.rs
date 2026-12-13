//! Cleanroom Windows Win32/DWM backend:
//! - Desktop-pinned Normal fences via `HWND_BOTTOM` + `WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE`
//! - Topmost Peek/Hidden overlays via `HWND_TOPMOST` + `WS_EX_TOOLWINDOW`
//! - DWM rounded corners (`DWMWA_WINDOW_CORNER_PREFERENCE`) & Acrylic backdrop (`DWMWA_SYSTEMBACKDROP_TYPE`)
//! - `EnumDisplayMonitors`, `SPI_GETDESKWALLPAPER`, Registry dark/accent hints, and empty-desktop hit test.

use std::ffi::c_void;
use std::path::PathBuf;

use desktop_organizer_core::config::BlurMode;
use desktop_organizer_core::state::{ConnectedMonitor, LayerShellCapability};
use desktop_organizer_theme::palette::SystemColorHints;
use desktop_organizer_theme::schema::RgbaColor;
use raw_window_handle::RawWindowHandle;
use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM, POINT, RECT};
use windows_sys::Win32::Graphics::Dwm::{
    DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute,
};
use windows_sys::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO, MONITORINFOEXW,
};
use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GWL_STYLE, GetClassNameW, GetCursorPos, GetParent, GetWindowLongW, HWND_BOTTOM,
    HWND_TOPMOST, MONITORINFOF_PRIMARY, SPI_GETDESKWALLPAPER, SW_HIDE, SWP_FRAMECHANGED,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowLongW, SetWindowPos, ShowWindow,
    SystemParametersInfoW, WS_CAPTION, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_POPUP, WS_SYSMENU, WS_THICKFRAME, WindowFromPoint,
};

use crate::{DesktopWindowBackend, PlatformError, SurfaceVisualOptions, WindowRole};

const DWMSBT_NONE: u32 = 1;
const DWMSBT_TRANSIENTWINDOW: u32 = 3;

pub struct WindowsWindowBackend;

unsafe extern "system" fn enum_monitor_proc(
    hmonitor: HMONITOR,
    _hdc: HDC,
    _rect: *mut RECT,
    data: LPARAM,
) -> BOOL {
    let list = unsafe { &mut *(data as *mut Vec<ConnectedMonitor>) };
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
        let id = raw_name
            .trim_start_matches(r"\\.\")
            .trim()
            .to_string();
        let rc = info.monitorInfo.rcMonitor;
        let width = rc.right.saturating_sub(rc.left).max(1) as u32;
        let height = rc.bottom.saturating_sub(rc.top).max(1) as u32;
        let is_primary = (info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY) != 0;
        list.push(ConnectedMonitor {
            id: if id.is_empty() {
                format!("DISPLAY{}", list.len() + 1)
            } else {
                id
            },
            width,
            height,
            is_active: is_primary,
            is_primary,
        });
    }
    1
}

fn apply_dwm_chrome(hwnd: HWND, blur_mode: BlurMode) {
    let corner_pref: u32 = DWMWCP_ROUND as u32;
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE as u32,
            (&corner_pref as *const u32).cast::<c_void>(),
            std::mem::size_of::<u32>() as u32,
        );
    }

    let backdrop: u32 = match blur_mode {
        BlurMode::NativeBlur => DWMSBT_TRANSIENTWINDOW,
        BlurMode::WallpaperCropBlur | BlurMode::SolidAlpha => DWMSBT_NONE,
    };
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE as u32,
            (&backdrop as *const u32).cast::<c_void>(),
            std::mem::size_of::<u32>() as u32,
        );
    }
}

impl DesktopWindowBackend for WindowsWindowBackend {
    fn layer_shell_capability(&self) -> LayerShellCapability {
        LayerShellCapability::Supported
    }

    fn list_monitors(&self) -> Vec<ConnectedMonitor> {
        let mut monitors = Vec::new();
        unsafe {
            let _ = EnumDisplayMonitors(
                std::ptr::null_mut(),
                std::ptr::null(),
                Some(enum_monitor_proc),
                (&mut monitors as *mut Vec<ConnectedMonitor>) as LPARAM,
            );
        }
        if monitors.is_empty() {
            monitors.push(ConnectedMonitor {
                id: "DISPLAY1".into(),
                width: 1920,
                height: 1080,
                is_active: true,
                is_primary: true,
            });
        } else if !monitors.iter().any(|m| m.is_primary) {
            monitors[0].is_primary = true;
            monitors[0].is_active = true;
        }
        monitors
    }

    fn configure_surface(
        &self,
        handle: RawWindowHandle,
        role: WindowRole,
        visual: SurfaceVisualOptions,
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

                    let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
                    let next_ex = (ex & !WS_EX_APPWINDOW) | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
                    SetWindowLongW(hwnd, GWL_EXSTYLE, next_ex as i32);
                }

                apply_dwm_chrome(hwnd, visual.blur_mode);

                if let Some(b) = visual.bounds {
                    unsafe {
                        let _ = SetWindowPos(
                            hwnd,
                            HWND_BOTTOM,
                            b.x,
                            b.y,
                            b.width.max(1) as i32,
                            b.height.max(1) as i32,
                            SWP_NOACTIVATE | SWP_FRAMECHANGED,
                        );
                    }
                } else {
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
                apply_dwm_chrome(hwnd, visual.blur_mode);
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

/// Non-invasive poll returning `(primary_button_down, cursor_x, cursor_y, cursor_over_empty_desktop)`.
pub fn poll_primary_desktop_click() -> Option<(bool, i32, i32, bool)> {
    let down = unsafe { (GetAsyncKeyState(VK_LBUTTON as i32) as u16 & 0x8000) != 0 };
    let mut pt = POINT { x: 0, y: 0 };
    if unsafe { GetCursorPos(&mut pt) } == 0 {
        return None;
    }
    let on_desktop = if down {
        let hwnd = unsafe { WindowFromPoint(pt) };
        let cls = window_class_name(hwnd);
        if cls == "Progman" || cls == "WorkerW" || cls == "SHELLDLL_DefView" {
            true
        } else if cls == "SysListView32" {
            let parent = unsafe { GetParent(hwnd) };
            window_class_name(parent) == "SHELLDLL_DefView"
        } else {
            false
        }
    } else {
        false
    };
    Some((down, pt.x, pt.y, on_desktop))
}
