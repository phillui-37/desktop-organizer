//! macOS AppKit backend: LSUIElement accessory policy, desktop window level
//! (`kCGDesktopIconWindowLevel`), and full-screen Space auxiliary overlay panel.

use desktop_organizer_core::state::{ConnectedMonitor, LayerShellCapability};
use objc2::MainThreadMarker;
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSScreen, NSView, NSWindowCollectionBehavior,
};
use raw_window_handle::RawWindowHandle;

use crate::{DesktopWindowBackend, PlatformError, SurfaceVisualOptions, WindowRole};

// CoreGraphics `CGWindowLevelForKey(kCGDesktopIconWindowLevelKey)` constant (-2147483623 / kCGDesktopWindowLevel + 20).
const K_CG_DESKTOP_ICON_WINDOW_LEVEL: isize = -2147483623 + 20;
const NS_FLOATING_WINDOW_LEVEL: isize = 3;

/// Switch the running macOS process to Accessory (`LSUIElement`) mode so it stays out of
/// the Dock/Cmd+Tab and allows non-activating overlay panels above full-screen Spaces.
pub fn set_accessory_activation_policy() {
    if let Some(mtm) = MainThreadMarker::new() {
        let app = NSApplication::sharedApplication(mtm);
        app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    }
}

pub struct MacOsWindowBackend;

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
        screens
            .iter()
            .enumerate()
            .map(|(idx, screen)| {
                let frame = screen.frame();
                let is_active = main
                    .as_ref()
                    .is_some_and(|m| std::ptr::eq(&*m, &*screen));
                ConnectedMonitor {
                    id: format!("macos-screen-{idx}"),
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
        let RawWindowHandle::AppKit(appkit) = handle else {
            return Err(PlatformError::UnsupportedHandle);
        };

        // SAFETY: GPUI's MacWindow returns a valid `NSView` pointer on the main thread.
        unsafe {
            let ns_view: &NSView = &*(appkit.ns_view.as_ptr().cast::<NSView>());
            let Some(window) = ns_view.window() else {
                return Err(PlatformError::Backend("NSView has no parent NSWindow".into()));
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
}
