# Desktop Organizer (Phase 2 — Adaptive Visuals & Ergonomics) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Deliver Phase 2 of `desktop-organizer`: perceptual Oklab wallpaper palette extraction with WCAG AA contrast clamping, dynamic theme expressions (`wallpaper.*`, `system.accent`, `mix(...)`), portable `wallpaper_crop_blur` backdrops, per-OS/DE wallpaper & appearance adapters, X11 `(x, y)` coordinate positioning, Roll-up to titlebar, opt-in runtime-projected `~/Desktop` Inbox, and interactive Theme/Appearance settings in `ManagerView`.

**Architecture:** `crates/theme` owns pure Oklab color science, quantized wallpaper palette extraction, WCAG AA contrast clamping, token expression evaluation, and `wallpaper_crop_blur` image generation. `crates/platform` adds read-only OS/DE wallpaper & system appearance adapters (macOS AppKit, Linux GNOME/KDE/XFCE/wlroots/XDG Portal) plus X11 `configure_window(x, y)`. `crates/core` adds non-destructive runtime `DesktopInbox` projection (`desktop-state.toml`) and `StateEvent::ToggleRollUp`. `crates/ui` wires live palette resolution, Roll-up headers, and interactive Theme/ColorMode/Opacity/Blur/Inbox controls in `ManagerView`.

**Tech Stack:** Rust (Edition 2024, `rustc >= 1.95`), `gpui 0.3.0`, `image 0.25`, `x11rb 0.13`, `objc2-app-kit 0.3`, `serde`/`toml`, Apache-2.0.

**Spec:** [docs/superpowers/specs/2026-12-13-desktop-organizer-design.md](../specs/2026-12-13-desktop-organizer-design.md)

## Global Constraints

- Apache-2.0 across all crates; zero Windows-only regressions; macOS and Linux (GTK & Qt × Wayland & X11) verified on real hosts.
- Wallpaper auto-color must guarantee WCAG AA contrast: `>= 4.5:1` for primary text on surface, `>= 3.0:1` for borders/muted chrome.
- `~/Desktop` Inbox is strictly **runtime-projected and non-destructive** — never writes temporary desktop files into `groups.toml` and never moves, renames, or deletes real files.
- `desktop-state.toml` stores only user-assigned tags / hide flags for projected `~/Desktop` files.

## Review Focus

1. **Extreme wallpapers (pure white `#FFFFFF`, pure black `#000000`, neon high-saturation, or unreadable/corrupt image)** — Palette extraction must never divide by zero or panic, must clamp lightness in Oklab to meet WCAG AA (`>= 4.5:1`), and corrupt/missing image files must cleanly return `Err` and fall back to static theme.
2. **Out-of-bounds or negative fence coordinates in `wallpaper_crop_blur`** — Multi-monitor offsets or partially off-screen windows must clamp cleanly into image bounds without out-of-range pixel indexing panics.
3. **Malformed or exotic DE wallpaper configs (URI percent-encoding `%20`, quoted `gsettings` paths, multi-activity KDE `plasma-org.kde.plasma.desktop-appletsrc`)** — Parsers must decode `file://` URIs cleanly and return `None` rather than panicking on unexpected formats.
4. **Desktop Inbox safety & dotfile hygiene** — Must ignore hidden dotfiles (`.DS_Store`, `.localized`, `.directory`), never mutate `groups.toml`, and never delete/move files on disk.
5. **Roll-up persistence & surface height** — Toggling roll-up collapses Normal surface height to titlebar (`42px`) while preserving original `height` in `monitors.toml` so un-rolling restores the exact previous height.

---

## Tasks

- [x] **Task P2-1:** Oklab conversion, WCAG AA contrast clamping, quantized wallpaper palette extraction, and dynamic theme expression resolver (`wallpaper.*`, `system.accent`, `mix(...)`) in `crates/theme`.
- [x] **Task P2-2:** Portable `wallpaper_crop_blur` downsampled crop + blur + tint backdrop generator in `crates/theme`.
- [x] **Task P2-3:** OS/DE wallpaper & system appearance adapters (macOS `NSWorkspace`/`NSAppearance`/`NSColor`, Linux GNOME/KDE/XFCE/wlroots/XDG Portal parsers) + X11 `configure_window(x, y)` positioning in `crates/platform`.
- [x] **Task P2-4:** Opt-in runtime-projected `~/Desktop` Inbox (`desktop-state.toml`) and `StateEvent::ToggleRollUp` in `crates/core`.
- [x] **Task P2-5:** Wire adaptive palette resolution, Roll-up titlebar UX in `FenceView`, and interactive Theme/ColorMode/Opacity/Blur/Desktop-Inbox controls in `ManagerView` + `DaemonController` in `crates/ui`.
- [x] **Task P2-6:** Independent review + full verification across Windows, Linux XPS (Wayland + X11 screenshots), and Mac arm64.
