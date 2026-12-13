# Phase 0 Spike Report — GPUI 0.3.0 Platform Windowing Verification

- **Date:** 2026-12-13
- **Probe Crate:** `spikes/gpui-window-probe` (throwaway, excluded from workspace)
- **Verified Versions:** `gpui = "0.3.0"`, `gpui_platform = "0.3.0"`, `raw-window-handle = "0.6"` (all Apache-2.0)

## Decision: Use Upstream `gpui = "0.3.0"` Directly (No `gpui_platform` Fork Required)

Source inspection of `gpui-0.3.0`, `gpui_platform_macos-0.3.0`, and `gpui_platform_linux-0.3.0` combined with compile verification of `spikes/gpui-window-probe` confirms that **all four Phase 0 requirements are achievable against upstream `gpui 0.3.0` without forking `gpui_platform`**:

| Requirement | Verified `gpui 0.3.0` Mechanism | Notes |
|---|---|---|
| **1. Linux Wayland Layer Shell** | Native `WindowKind::LayerShell(gpui::layer_shell::LayerShellOptions)` (`Layer::Bottom`, `Layer::Overlay`, `KeyboardInteractivity::OnDemand`, `WindowBackgroundAppearance::Transparent`) | `gpui::layer_shell` is `#[cfg(any(target_os = "linux", target_os = "freebsd"))]` gated. |
| **2. macOS Desktop Layer, Full-Screen Overlay & Blur** | `gpui::Window` implements `raw_window_handle::HasWindowHandle` (returning `RawWindowHandle::AppKit(AppKitWindowHandle { ns_view })`); `WindowKind::PopUp` natively allocates `NSWindowStyleMask::NonactivatingPanel` (`NSPanel`); `WindowBackgroundAppearance::Blurred` natively attaches `BlurredView` (`NSVisualEffectView`). | Call `HasWindowHandle::window_handle(window)` via UFCS (because `gpui::Window` also defines inherent `window_handle() -> AnyWindowHandle`). From `ns_view`, obtain `[ns_view window]` and set `kCGDesktopIconWindowLevel` (Normal) or `CanJoinAllSpaces \| FullScreenAuxiliary` (Unified Overlay). Set `NSApplicationActivationPolicy::Accessory` (`LSUIElement`) at startup. |
| **3. Linux X11 Desktop Layer** | `X11Window` implements `HasWindowHandle` returning `RawWindowHandle::Xcb(XcbWindowHandle { window })`. | Apply `_NET_WM_WINDOW_TYPE = _NET_WM_WINDOW_TYPE_DESKTOP` and `_NET_WM_STATE = [_NET_WM_STATE_BELOW, _NET_WM_STATE_STICKY, _NET_WM_STATE_SKIP_TASKBAR, _NET_WM_STATE_SKIP_PAGER]` directly via `x11rb`. |
| **4. GNOME Wayland Fallback** | `cx.open_window(...)` is **async** (`Task<Result<WindowHandle<V>, anyhow::Error>>`) in `gpui 0.3.0`; downcasting `Err` to `gpui::layer_shell::LayerShellNotSupportedError` triggers clean fallback to centered `WindowKind::Floating` (`xdg_shell`). | Live runtime smoke verification on macOS, wlroots/KWin Wayland, GNOME Wayland, and X11 remains required on target OS hosts before release. |

## Important Findings Caught by Spike

1. **Rust Toolchain MSRV (`>= 1.95`):** `gpui_util 0.3.0` uses `slice_as_array` and `gpui_platform 0.3.0` uses `cfg_select!`, failing on `rustc 1.90.0` and compiling cleanly on `rustc 1.102.0-nightly` (or stable Rust `>= 1.95`).
2. **`gpui-kit 0.13.0` Incompatibility with Official `gpui 0.3.0`:** Inspection of `crates.io` dependency metadata showed `gpui-kit 0.13.0` currently depends on `gpui-pre = 0.3.16` rather than official `gpui = 0.3.0`. To avoid duplicate incompatible GPUI types, Phase 1 `crates/ui` builds focused native views directly on official `gpui = "0.3.0"` (zero version conflict; `gpui-kit` can be re-evaluated once it migrates to official `gpui 0.3.x`).
3. **Async `open_window` API:** `gpui 0.3.0` changed `App::open_window` to return `Task<Result<WindowHandle<V>>>`; all Phase 1 surface reconciliation code in `crates/ui` awaits window open results inside `cx.spawn`.
