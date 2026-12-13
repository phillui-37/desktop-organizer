# Desktop Organizer (Phase 3 — Polish, Native Hotkeys, Icons & Packaging) Implementation Plan

> **For agentic workers:** Implement task-by-task with verification and clean commits.

**Goal:** Deliver Phase 3 of `desktop-organizer`: interactive Fence drag-move & corner resize with 10px grid snapping and `monitors.toml` persistence, cross-platform App Icon resolution & rendering + Manager Quick-Add catalog picker, live `WallpaperCropBlur` GPU backdrop rendering in `FenceView`, native global hotkey parsing & registration (X11 `grab_key`, macOS Carbon `RegisterEventHotKey`, Wayland fallback), ICCCM `XWithdrawWindow` sync fix for frameless X11 fences, opt-in GNOME Shell extension, and Linux/macOS packaging templates.

**Spec:** [docs/superpowers/specs/2026-12-13-desktop-organizer-design.md](../specs/2026-12-13-desktop-organizer-design.md)

## Review Focus

1. **Drag/resize clamping & sibling safety:** Moving or resizing a Fence must clamp minimum size (`>= 220x140`), snap to 10px grid, preserve `rolled_up`, and never shift unplaced sibling fences.
2. **Icon & backdrop safety:** Missing, unreadable, or unsupported icon files (`.icns`, corrupt PNG) must degrade gracefully to a styled monogram badge without panicking. `WallpaperCropBlur` must convert RGBA -> BGRA if required by GPUI `RenderImage` so red/blue channels are never swapped.
3. **Global hotkey safety:** Invalid accelerator strings must return structured errors (never panic), and unregistering/re-registering on config reload must not leak X11 grabs or macOS hotkey refs.
4. **X11 ICCCM WithdrawWindow:** Both X11 desktop fences must consistently drop WM titlebars (`_NET_WM_WINDOW_TYPE_DESKTOP` + `_MOTIF_WM_HINTS`) and position side-by-side under KWin/XWayland.
5. **macOS & Linux clean builds:** Zero warnings and full workspace test pass on Windows, Linux XPS, and macOS arm64.

---

## Tasks

- [ ] **Task P3-1:** Fence drag-move & resize geometry state (`StateEvent::UpdateGeometry`, `IpcCommand::MoveResize`, CLI `move-resize`, 10px grid snap) + interactive drag/resize handles in `FenceView`.
- [ ] **Task P3-2:** Cross-platform App Icon resolver (`crates/core/src/icons.rs`), icon/monogram rendering in `FenceView`, and Quick-Add app catalog picker in `ManagerView`.
- [ ] **Task P3-3:** Live `WallpaperCropBlur` backdrop rendering via `gpui::RenderImage` in `FenceView` + `DaemonController` wallpaper image cache.
- [ ] **Task P3-4:** Accelerator parser & native Global Hotkey backends (X11 `grab_key`, macOS `HIToolbox` `RegisterEventHotKey`, Wayland portal fallback) wired into `run_daemon`.
- [ ] **Task P3-5:** X11 ICCCM `WithdrawWindow` sync fix (`crates/platform/src/linux_x11.rs`) + opt-in GNOME Shell extension (`extensions/gnome-shell/`).
- [ ] **Task P3-6:** Packaging templates (`packaging/` systemd/desktop/LaunchAgent + `README.md`), independent Phase 3 review, and 3-OS live verification.
