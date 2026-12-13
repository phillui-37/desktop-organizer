# Desktop Organizer

Cleanroom, open-source (**Apache-2.0**) Stardock Fences alternative for **macOS, Linux (GTK & Qt × Wayland & X11), and Windows (Win32/DWM)**, built in Rust on Zed's GPU-accelerated **GPUI (`0.3.0`)**.

## Highlights

- **Usage-Based Virtual Fences:** Group installed apps (`.app`, `.desktop`), portable binaries/AppImages/scripts, folders, and URLs without manual symlink folders or OS installation.
- **Per-Group Filtering & User Tags:** Inline filter bar matching shortcut names (substring + Unicode/CJK subsequence) and user-authored `#tag` tokens (logical AND), clickable tag chips, and right-click inline tag editor.
- **Three Visibility Modes:**
  - **Normal:** Desktop-pinned fences at saved per-monitor coordinates (`kCGDesktopIconWindowLevel` on macOS, `wlr-layer-shell` `Layer::Bottom` on Wayland, EWMH `_NET_WM_WINDOW_TYPE_DESKTOP` on X11, `HWND_BOTTOM` + `WS_EX_TOOLWINDOW` + DWM Acrylic/rounded corners on Windows, plus an optional [GNOME Shell extension](extensions/gnome-shell/README.md) for stock GNOME Wayland).
  - **Peek:** Single translucent overlay board on the active monitor showing all Normal groups (including groups assigned to disconnected monitors).
  - **Hidden (`visibility = "hidden"`):** Zero window surface when inactive; revealed on-demand only via hotkey or CLI.
- **Wallpaper-Adaptive Visuals & Custom Themes:** Perceptual Oklab wallpaper palette extraction with WCAG AA contrast clamping (`>= 4.5:1` primary text, `>= 3.0:1` chrome), `wallpaper.*` / `system.accent` / `mix(...)` expressions, transparency, `NativeBlur` / `WallpaperCropBlur` / `SolidAlpha`, and built-in `dark`, `light`, `frosted` themes + custom `themes/*.toml`.
- **Classic Fences Ergonomics:** Drag-move and corner resize with 10px grid snapping, Roll-up to a `42px` titlebar (`▾`/`▸`) preserving original height, **multi-page desktop pagination** (`next-page` / `prev-page` / `switch-page` / `move-to-page`), **opt-in double-click empty desktop hide/show** (`double_click_desktop_hide = true` on X11 & Windows), and an opt-in non-destructive runtime-projected `~/Desktop` Inbox (`desktop-state.toml`, never polluting `groups.toml`).
- **Git / Dotfiles-Friendly TOML:** Shareable `config.toml` + `themes/*.toml` cleanly separated from per-device `groups.toml`, `monitors.toml`, and `desktop-state.toml` (`DESKTOP_ORGANIZER_DEVICE` or `device_profile`).

## Build & Run

Requires Rust **>= 1.95** (Edition 2024).

```bash
cargo test --workspace
cargo build --release --bins
```

Start the background daemon and control it via the thin CLI:

```bash
desktop-organizer-daemon &
desktop-organizer open-manager
desktop-organizer toggle-peek
desktop-organizer toggle-group vault
desktop-organizer toggle-hidden-all
desktop-organizer toggle-rollup dev
desktop-organizer move-resize dev 80 90 360 300
desktop-organizer next-page
desktop-organizer prev-page
desktop-organizer switch-page 1
desktop-organizer move-to-page dev 1
desktop-organizer toggle-desktop
desktop-organizer reload
desktop-organizer quit
```

## Configuration Layout

- **macOS:** `~/Library/Application Support/desktop-organizer/` (or `$XDG_CONFIG_HOME/desktop-organizer/`)
- **Linux:** `~/.config/desktop-organizer/` (or `$XDG_CONFIG_HOME/desktop-organizer/`)
- **Windows:** `%APPDATA%\desktop-organizer\` (or `$XDG_CONFIG_HOME/desktop-organizer/`)
- Override root with `DESKTOP_ORGANIZER_CONFIG_DIR`; isolate per-machine layouts with `DESKTOP_ORGANIZER_DEVICE=<name>` or `device_profile = "<name>"` in `config.toml`.

## Autostart & Packaging

- **Linux systemd user service:** `packaging/linux/desktop-organizer.service`
- **Linux XDG autostart desktop entry:** `packaging/linux/desktop-organizer.desktop`
- **macOS LaunchAgent:** `packaging/macos/org.desktoporganizer.daemon.plist`
- **Optional GNOME 45–48 Wayland pinning helper:** `extensions/gnome-shell/desktop-organizer@desktop-organizer.org/`

## License

Licensed under the [Apache License, Version 2.0](LICENSE).
