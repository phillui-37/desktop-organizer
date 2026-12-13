//! macOS AppKit backend: desktop window level (`kCGDesktopIconWindowLevel`) and
//! full-screen Space auxiliary overlay panel.
//!
//! Note: `LSUIElement` / `ActivationPolicy::Accessory` is applied via GPUI's native
//! `App::set_activation_policy(gpui::ActivationPolicy::Accessory)` inside `application().run(...)`
//! so Cocoa's `NSApp` singleton is always initialized as `GPUIApplication`.

use desktop_organizer_core::state::{ConnectedMonitor, LayerShellCapability};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSScreen, NSView, NSWindowCollectionBehavior};
use objc2_foundation::{NSNumber, NSString};
use raw_window_handle::RawWindowHandle;

use crate::{DesktopWindowBackend, PlatformError, SurfaceVisualOptions, WindowRole};

// CoreGraphics `CGWindowLevelForKey(kCGDesktopIconWindowLevelKey)` (-2147483623 + 20).
const K_CG_DESKTOP_ICON_WINDOW_LEVEL: isize = -2147483623 + 20;
const NS_FLOATING_WINDOW_LEVEL: isize = 3;

pub struct MacOsWindowBackend;

fn stable_screen_id(screen: &NSScreen, fallback_idx: usize) -> String {
    let desc = screen.deviceDescription();
    let key = NSString::from_str("NSScreenNumber");
    if let Some(obj) = desc.objectForKey(&key) {
        if let Ok(num) = obj.downcast::<NSNumber>() {
            return format!("macos-display-{}", num.unsignedIntValue());
        }
    }
    format!("macos-display-idx-{fallback_idx}")
}

impl DesktopWindowBackend for MacOsWindowBackend {
    fn layer_shell_capability(&self) -> LayerShellCapability {
        LayerShellCapability::Supported
    }

    fn list_monitors(&self) -> Vec<ConnectedMonitor> {
        let Some(mtm) = MainThreadMarker::new() else {
            return Vec::new();
        };
        let screens = NSScreen::screens(mtm);
        let main = NSScreen::mainScreen(mtm);
        let main_ptr = main.as_ref().map(Retained::as_ptr);
        screens
            .iter()
            .enumerate()
            .map(|(idx, screen)| {
                let frame = screen.frame();
                let is_active = main_ptr.is_some_and(|p| std::ptr::eq(p, Retained::as_ptr(&screen)));
                ConnectedMonitor {
                    id: stable_screen_id(&screen, idx),
                    width: frame.size.width.max(1.0) as u32,
                    height: frame.size.height.max(1.0) as u32,
                    is_active,
                    is_primary: idx == 0,
                }
            })
            .collect()
    }

    fn configure_surface(
        &self,
        handle: RawWindowHandle,
        role: WindowRole,
        _visual: SurfaceVisualOptions,
    ) -> Result<(), PlatformError> {
        let Some(_mtm) = MainThreadMarker::new() else {
            return Err(PlatformError::Backend(
                "configure_surface must be called on the macOS main thread".into(),
            ));
        };
        let RawWindowHandle::AppKit(appkit) = handle else {
            return Err(PlatformError::UnsupportedHandle);
        };

        // SAFETY: Verified on macOS main thread; GPUI's MacWindow returns a valid `NSView` pointer.
        unsafe {
            let ns_view: &NSView = &*(appkit.ns_view.as_ptr().cast::<NSView>());
            let Some(window) = ns_view.window() else {
                return Err(PlatformError::Backend(
                    "NSView has no parent NSWindow".into(),
                ));
            };
            match role {
                WindowRole::NormalDesktop => {
                    window.setLevel(K_CG_DESKTOP_ICON_WINDOW_LEVEL);
                    window.setCollectionBehavior(
                        NSWindowCollectionBehavior::CanJoinAllSpaces
                            | NSWindowCollectionBehavior::Stationary
                            | NSWindowCollectionBehavior::IgnoresCycle,
                    );
                }
                WindowRole::UnifiedOverlay => {
                    window.setLevel(NS_FLOATING_WINDOW_LEVEL);
                    window.setCollectionBehavior(
                        NSWindowCollectionBehavior::CanJoinAllSpaces
                            | NSWindowCollectionBehavior::FullScreenAuxiliary,
                    );
                }
                WindowRole::Manager => {}
            }
        }
        Ok(())
    }

    fn unmap_surface(&self, handle: RawWindowHandle) -> Result<(), PlatformError> {
        let Some(_mtm) = MainThreadMarker::new() else {
            return Err(PlatformError::Backend(
                "unmap_surface must be called on the macOS main thread".into(),
            ));
        };
        let RawWindowHandle::AppKit(appkit) = handle else {
            return Err(PlatformError::UnsupportedHandle);
        };
        // SAFETY: Verified on macOS main thread; `orderOut(None)` immediately unmaps the NSPanel/NSWindow.
        unsafe {
            let ns_view: &NSView = &*(appkit.ns_view.as_ptr().cast::<NSView>());
            if let Some(window) = ns_view.window() {
                window.orderOut(None);
            }
        }
        Ok(())
    }
}
