# Desktop Organizer

Cleanroom, open-source (**Apache-2.0**) Stardock Fences alternative for **macOS, Linux (GTK & Qt × Wayland & X11), and Windows (Win32/DWM)**, built in Rust on Zed's GPU-accelerated **GPUI (`0.3.0`)**.

## Highlights

- **Usage-Based Virtual Fences:** Group installed apps (`.app`, `.desktop`, Start Menu `.lnk`), portable binaries/AppImages/scripts, folders, and URLs without manual symlink folders or OS installation.
- **Per-Group Filtering & User Tags:** Inline filter bar matching shortcut names (substring + Unicode/CJK subsequence) and user-authored `#tag` tokens (logical AND), clickable tag chips, and right-click inline tag editor.
- **Three Visibility Modes:**
  - **Normal:** Desktop-pinned fences at saved per-monitor coordinates (`kCGDesktopIconWindowLevel` on macOS, `wlr-layer-shell` `Layer::Bottom` on Wayland, EWMH `_NET_WM_WINDOW_TYPE_DESKTOP` on X11, `HWND_BOTTOM` + `WS_EX_TOOLWINDOW` + DWM rounded corners on Windows, plus an optional [GNOME Shell extension](extensions/gnome-shell/README.md) for stock GNOME Wayland).
  - **Peek:** Single translucent overlay board on the active monitor showing all Normal groups (including groups assigned to disconnected monitors).
  - **Hidden (`visibility = "hidden"`):** Zero window surface when inactive; revealed on-demand only via hotkey or CLI.
- **Wallpaper-Adaptive Visuals & Custom Themes:** Perceptual Oklab wallpaper palette extraction with WCAG AA contrast clamping (`>= 4.5:1` primary text, `>= 3.0:1` chrome), `wallpaper.*` / `system.accent` / `mix(...)` expressions, transparency, `NativeBlur` / `WallpaperCropBlur` / `SolidAlpha`, and built-in `dark`, `light`, `frosted` themes + custom `themes/*.toml`.
- **Classic Fences Ergonomics:** Drag-move and corner resize with 10px grid snapping, Roll-up to a `42px` titlebar (`▾`/`▸`) preserving original height, **multi-page desktop pagination** (`next-page` / `prev-page` / `switch-page` / `move-to-page`), **opt-in double-click empty desktop hide/show** (`double_click_desktop_hide = true` on X11 & Windows), and an opt-in non-destructive runtime-projected `~/Desktop` Inbox (`desktop-state.toml`, never polluting `groups.toml`).
- **Git / Dotfiles-Friendly TOML:** Shareable `config.toml` + `themes/*.toml` cleanly separated from per-device `groups.toml`, `monitors.toml`, and `desktop-state.toml` (`DESKTOP_ORGANIZER_DEVICE` or `device_profile`).

## Installation

Download the latest archive for your platform from [GitHub Releases](https://github.com/phillui-37/desktop-organizer/releases).

### macOS (Apple Silicon / arm64)

> **Security Note (Unsigned Binary):** Prebuilt macOS binaries are **not signed or notarized** with an Apple Developer certificate. On first launch, macOS Gatekeeper will block execution until you manually allow it:
>
> - **Option A (System Settings GUI):** Run the binary once (or double-click it in Finder), click **Done** on the Gatekeeper dialog, then open **System Settings → Privacy & Security**, scroll to **Security**, and click **Open Anyway** for `desktop-organizer-daemon` and `desktop-organizer`.
> - **Option B (Terminal — remove quarantine attribute):**
>   ```bash
>   xattr -dr com.apple.quarantine ./desktop-organizer-v0.1.0-macos-arm64
>   ```

1. Extract and install the binaries (e.g., into `/usr/local/bin` or `~/.local/bin`):

```bash
tar -xzf desktop-organizer-v0.1.0-macos-arm64.tar.gz
xattr -dr com.apple.quarantine desktop-organizer-v0.1.0-macos-arm64
mkdir -p ~/.local/bin
cp desktop-organizer-v0.1.0-macos-arm64/bin/desktop-organizer* ~/.local/bin/
```

2. Start the daemon and open the Manager window:

```bash
~/.local/bin/desktop-organizer-daemon &
~/.local/bin/desktop-organizer open-manager
```

3. *(Optional) Start automatically on login:* Copy `packaging-macos/org.desktoporganizer.daemon.plist` to `~/Library/LaunchAgents/`, update the `ProgramArguments` binary path to where you installed `desktop-organizer-daemon`, and load it:

```bash
launchctl load ~/Library/LaunchAgents/org.desktoporganizer.daemon.plist
```

### Linux (x86_64 — Wayland & X11)

1. Extract and install into `~/.local/bin` (ensure `~/.local/bin` is on your `PATH`):

```bash
tar -xzf desktop-organizer-v0.1.0-linux-x86_64.tar.gz
mkdir -p ~/.local/bin
cp desktop-organizer-v0.1.0-linux-x86_64/bin/desktop-organizer* ~/.local/bin/
```

2. Start the daemon and open the Manager window:

```bash
desktop-organizer-daemon &
desktop-organizer open-manager
```

3. *(Optional) Autostart via systemd user service:*

```bash
mkdir -p ~/.config/systemd/user
cp desktop-organizer-v0.1.0-linux-x86_64/packaging-linux/desktop-organizer.service ~/.config/systemd/user/
# Adjust ExecStart if installed in ~/.local/bin instead of ~/.cargo/bin
sed -i 's|%h/.cargo/bin|%h/.local/bin|' ~/.config/systemd/user/desktop-organizer.service
systemctl --user daemon-reload
systemctl --user enable --now desktop-organizer.service
```

4. *(Optional) Stock GNOME 45–48 Wayland desktop pinning:* Follow [extensions/gnome-shell/README.md](extensions/gnome-shell/README.md) (Peek and Hidden hotkey overlays work without the extension).

### Windows (x86_64)

1. Unzip `desktop-organizer-v0.1.0-windows-x86_64.zip` to a folder of your choice (e.g., `%LOCALAPPDATA%\desktop-organizer\`).
2. *(SmartScreen note)* Because the binary is unsigned, Windows SmartScreen may show *"Windows protected your PC"* on first launch — click **More info → Run anyway**.
3. Run `bin\desktop-organizer-daemon.exe` (and `bin\desktop-organizer.exe open-manager` to open settings, or place a shortcut to `desktop-organizer-daemon.exe` in `shell:startup` for autostart).

## CLI Commands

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

## Build from Source

Requires Rust **>= 1.95** (Edition 2024).

```bash
cargo test --workspace
cargo build --release --bins
```

## Configuration Layout

- **macOS:** `~/Library/Application Support/desktop-organizer/` (or `$XDG_CONFIG_HOME/desktop-organizer/`)
- **Linux:** `~/.config/desktop-organizer/` (or `$XDG_CONFIG_HOME/desktop-organizer/`)
- **Windows:** `%APPDATA%\desktop-organizer\` (or `$XDG_CONFIG_HOME/desktop-organizer/`)
- Override root with `DESKTOP_ORGANIZER_CONFIG_DIR`; isolate per-machine layouts with `DESKTOP_ORGANIZER_DEVICE=<name>` or `device_profile = "<name>"` in `config.toml`.

## Autostart & Packaging Templates

- **Linux systemd user service:** `packaging/linux/desktop-organizer.service`
- **Linux XDG autostart desktop entry:** `packaging/linux/desktop-organizer.desktop`
- **macOS LaunchAgent:** `packaging/macos/org.desktoporganizer.daemon.plist`
- **Optional GNOME 45–48 Wayland pinning helper:** `extensions/gnome-shell/desktop-organizer@desktop-organizer.org/`

## License

Licensed under the [Apache License, Version 2.0](LICENSE).
