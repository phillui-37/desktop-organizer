//! Throwaway Phase 0 GPUI 0.3.0 windowing spike.
//!
//! Modes:
//!   --mode desktop         Desktop-layer transparent window (Wayland Layer::Bottom, X11 desktop hints, macOS kCGDesktopIconWindowLevel)
//!   --mode overlay         Unified overlay surface (Wayland Layer::Overlay OnDemand, X11 above, macOS non-activating NSPanel)
//!   --mode gnome-fallback  Attempts LayerShell (Linux), catches LayerShellNotSupportedError, falls back to centered xdg_shell window

use gpui::{
    App, Bounds, Context, Size, Window, WindowBackgroundAppearance, WindowBounds, WindowKind,
    WindowOptions, div, point, prelude::*, px, rgba, white,
};
use raw_window_handle::HasWindowHandle;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum ProbeMode {
    Desktop,
    Overlay,
    GnomeFallback,
}

struct ProbeView {
    label: &'static str,
}

impl Render for ProbeView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x141820aa))
            .rounded_xl()
            .text_color(white())
            .child(self.label)
    }
}

fn parse_mode() -> ProbeMode {
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--mode" {
            if let Some(val) = args.next() {
                return match val.as_str() {
                    "desktop" => ProbeMode::Desktop,
                    "overlay" => ProbeMode::Overlay,
                    "gnome-fallback" => ProbeMode::GnomeFallback,
                    other => panic!("unknown mode: {other}"),
                };
            }
        }
    }
    ProbeMode::Desktop
}

fn apply_native_window_hooks(window: &Window, mode: ProbeMode) {
    // Use UFCS because gpui::Window also has an inherent `window_handle() -> AnyWindowHandle`.
    match HasWindowHandle::window_handle(window) {
        Ok(handle) => {
            eprintln!(
                "[probe] acquired raw window handle ({:?}) for mode {:?}",
                handle.as_raw(),
                mode
            );
            // Verified in gpui 0.3.0 source:
            // - macOS: RawWindowHandle::AppKit(h) gives `ns_view` -> `[ns_view window]` ->
            //   setLevel(kCGDesktopIconWindowLevel) + NSWindowCollectionBehavior.
            // - Linux X11: RawWindowHandle::Xcb(h) gives `x_window` ->
            //   x11rb change_property32(_NET_WM_WINDOW_TYPE_DESKTOP / _NET_WM_STATE_{BELOW,STICKY}).
        }
        Err(err) => {
            eprintln!("[probe] raw window handle unavailable on this backend: {err}");
        }
    }
}

fn build_options(mode: ProbeMode) -> WindowOptions {
    let bounds = WindowBounds::Windowed(Bounds {
        origin: point(px(120.0), px(120.0)),
        size: Size::new(px(420.0), px(260.0)),
    });

    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    let (kind, background) = match mode {
        ProbeMode::Desktop => (
            WindowKind::LayerShell(gpui::layer_shell::LayerShellOptions {
                namespace: "desktop-organizer-probe".to_string(),
                layer: gpui::layer_shell::Layer::Bottom,
                anchor: gpui::layer_shell::Anchor::TOP | gpui::layer_shell::Anchor::LEFT,
                margin: Some((px(120.0), px(0.0), px(0.0), px(120.0))),
                keyboard_interactivity: gpui::layer_shell::KeyboardInteractivity::OnDemand,
                ..Default::default()
            }),
            WindowBackgroundAppearance::Transparent,
        ),
        ProbeMode::Overlay | ProbeMode::GnomeFallback => (
            WindowKind::LayerShell(gpui::layer_shell::LayerShellOptions {
                namespace: "desktop-organizer-overlay".to_string(),
                layer: gpui::layer_shell::Layer::Overlay,
                anchor: gpui::layer_shell::Anchor::empty(),
                keyboard_interactivity: gpui::layer_shell::KeyboardInteractivity::OnDemand,
                ..Default::default()
            }),
            WindowBackgroundAppearance::Transparent,
        ),
    };

    #[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
    let (kind, background) = match mode {
        ProbeMode::Desktop => (WindowKind::Normal, WindowBackgroundAppearance::Blurred),
        ProbeMode::Overlay | ProbeMode::GnomeFallback => {
            // On macOS, WindowKind::PopUp allocates a NonactivatingPanel (NSPanel).
            (WindowKind::PopUp, WindowBackgroundAppearance::Blurred)
        }
    };

    WindowOptions {
        window_bounds: Some(bounds),
        titlebar: None,
        focus: mode != ProbeMode::Desktop,
        show: true,
        kind,
        window_background: background,
        app_id: Some("desktop-organizer-probe".to_string()),
        ..Default::default()
    }
}

fn main() {
    let mode = parse_mode();
    gpui_platform::application().run(move |cx: &mut App| {
        let opts = build_options(mode);
        let open_task = cx.open_window(opts, move |window, cx| {
            apply_native_window_hooks(window, mode);
            cx.new(|_| ProbeView {
                label: "desktop-organizer Phase 0 GPUI Probe",
            })
        });

        cx.spawn(async move |cx| {
            #[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
            let _ = cx;
            if let Err(err) = open_task.await {
                #[cfg(any(target_os = "linux", target_os = "freebsd"))]
                if err
                    .downcast_ref::<gpui::layer_shell::LayerShellNotSupportedError>()
                    .is_some()
                {
                    eprintln!(
                        "[probe] LayerShellNotSupportedError detected -> opening xdg_shell fallback"
                    );
                    let fallback = WindowOptions {
                        window_bounds: Some(WindowBounds::Windowed(Bounds {
                            origin: point(px(160.0), px(160.0)),
                            size: Size::new(px(480.0), px(300.0)),
                        })),
                        titlebar: None,
                        focus: true,
                        show: true,
                        kind: WindowKind::Floating,
                        window_background: WindowBackgroundAppearance::Transparent,
                        app_id: Some("desktop-organizer-probe".to_string()),
                        ..Default::default()
                    };
                    let _ = cx
                        .open_window(fallback, |_, cx| {
                            cx.new(|_| ProbeView {
                                label: "GNOME Wayland xdg_shell fallback active",
                            })
                        })
                        .await;
                    return;
                }
                eprintln!("[probe] failed to open probe window: {err:#}");
            }
        })
        .detach();
    });
}
