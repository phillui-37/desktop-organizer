# Desktop Organizer — Design Specification

- **Working Name:** `desktop-organizer`
- **License:** Apache-2.0 (matching Zed's `gpui`)
- **Date:** 2026-12-13
- **Status:** Ready for Approval

---

## 1. Intent & Why

Stardock Fences solves a real desktop ergonomics problem on Windows, but it is proprietary and Windows-only. On macOS and Linux, users who want their desktop to act as a **unified portal of navigation** face two broken alternatives:

1. **OS Launchers (Start Menu / macOS Spotlight / app menus):** Require software to be formally installed or manually registered into system launcher folders. Portable executables, AppImages, unpacked toolchains, custom shell scripts, and ad-hoc utilities are second-class citizens—and recent macOS Spotlight regressions make it slower and noisier to navigate.
2. **Folder-mirroring workarounds:** Manually creating folders on disk, filling them with symlinks or `.desktop` shortcuts, and projecting those folders onto the desktop is high-friction and brittle.

`desktop-organizer` is a **cleanroom, open-source** desktop organization portal for **macOS and Linux** that groups software and shortcuts **by usage** directly on the desktop—turning the desktop into an immediate visual entrance without forcing manual symlink folders or OS installation.

---

## 2. Goals, Non-Goals & Anti-Goals

### Goals
- **Usage-based virtual grouping (Fences):** Declarative, lightweight groups on the desktop that hold installed apps (`.app`, `.desktop`), portable binaries/AppImages/scripts/commands, folders, and URLs without managing symlink directories.
- **Fast per-group discovery:** Inline filtering inside every group by **shortcut name** and **user-defined tags** so users can locate and launch a target immediately.
- **Three visibility modes:**
  1. **Normal (Desktop-pinned):** Persistent groups resting on the desktop layer at user-placed `(x, y)` coordinates per monitor (supporting drag, resize, roll-up to titlebar, and quick hide/show via hotkey/tray/CLI).
  2. **Peek overlay:** Global hotkey opens a unified translucent overlay board on the **currently active monitor**, surfacing all normal groups (including those assigned to disconnected monitors) above active/full-screen windows for one-click launch and instant dismissal.
  3. **Hidden groups:** Per-group `visibility = "hidden"` (default unmapped and never shown on the bare desktop or casual screen-shares), revealed on the active monitor's unified overlay board only via user-configured hotkeys (per-group hotkey and/or global hidden-layer toggle).
- **Rich visual customization:** Per-theme and per-group **transparency / frosted glass**, **user-editable custom themes**, and **automatic UI color adaptation** driven by the active wallpaper and/or OS appearance/accent APIs.
- **Broad Linux & macOS coverage:** Runs natively on macOS and across Linux GTK-based (GNOME, XFCE, Cinnamon, etc.) and Qt-based (KDE Plasma, LXQt) desktop environments on both **Wayland and X11**.
- **Dotfiles-friendly, device-aware persistence:** Plain-text TOML configuration separating shareable global config/themes from **per-device** groups and monitor layouts.

### Non-Goals (v1)
- **Windows support:** Excluded for v1; Stardock Fences already covers Windows. Architecture remains clean enough that a Windows backend is not precluded later, but no engineering budget goes to Windows now.
- **Hijacking native file-manager desktop icons:** We will not inject code into Finder (`SIP`), Nautilus, or Dolphin to reparent native desktop icons.
- **Destructive file management:** v1 never automatically moves, renames, or deletes real files on disk; desktop grouping and optional `~/Desktop` inbox views are strictly virtual/non-destructive.
- **Arbitrary CSS/HTML scripting for themes:** User themes are expressive structured TOML theme packs (colors, opacity, blur, borders, radius, typography, spacing, dynamic wallpaper tokens), not arbitrary web stylesheets.
- **Cloud sync service & Flatpak sandboxing:** Sync is handled naturally via Git/dotfiles; Linux distribution targets native packages and AppImage rather than sandboxed Flatpak.

### Anti-Goals (Failure Conditions Even If Code Works)
- **Forcing manual symlink-folder management** to put an app or portable binary into a group.
- **Leaking hidden groups** onto the desktop at startup, after monitor hotplug, in window switchers/screen-share pickers, or during normal Peek invocation.
- **Stealing clicks or blocking interaction** on empty wallpaper regions outside fence bounds.
- **Requiring macOS TCC Accessibility / Input Monitoring permissions** for core features.
- **Browser-scale idle overhead** (e.g., hundreds of MB of background RAM or multiple renderer processes idling on the desktop).
- **Silent crash or unreachable UI on stock GNOME Wayland** (where both `zwlr_layer_shell_v1` and a system tray are absent by default); GNOME Wayland must support Peek/Hidden overlays and the Manager window out of the box, with an optional thin GNOME Shell extension for pinned desktop placement.

---

## 3. Platform Constraints & Technical Realities

1. **No native icon hijacking on macOS:** Reparenting Finder desktop icons requires fighting SIP and private APIs. Instead, `desktop-organizer` runs as a menu-bar accessory (`LSUIElement = true` / `ActivationPolicy::Accessory`), renders desktop-level windows (`kCGDesktopIconWindowLevel` / `kCGDesktopWindowLevel`) for Normal fences, uses a non-activating floating `NSPanel` for the unified Peek/Hidden overlay above full-screen Spaces without triggering Space switches, and optionally guides users to toggle Finder's native desktop icons (`com.apple.finder CreateDesktop`).
2. **Wayland compositor split on Linux:**
   - **KDE Plasma 6 (KWin)** and **wlroots-family compositors** (Hyprland, Sway, Niri, River, Labwc, Wayfire) natively implement `zwlr_layer_shell_v1`, allowing standalone desktop-pinned (`Layer::Bottom`) and unified Peek/Hidden overlay (`Layer::Overlay`) windows.
   - **GNOME (Mutter)** intentionally refuses to implement `zwlr_layer_shell_v1` and does not allow external Wayland clients to position themselves on the desktop layer. On GNOME Wayland:
     - **Without extension:** The unified Peek/Hidden overlay board works cleanly as a centered `xdg_shell` surface (no per-fence coordinate fighting with Mutter), and the Manager/Settings window is always reachable by launching the app (single-instance IPC). Pinned desktop placement is reported as requiring the optional extension.
     - **With optional thin GNOME Shell extension (`extensions/gnome-shell`):** The extension positions/pins Normal fence surfaces at the desktop level via local IPC.
   - **X11 (all GTK & Qt DEs):** Fully supported standalone via EWMH `_NET_WM_WINDOW_TYPE_DESKTOP` / `_NET_WM_STATE_BELOW` / `_NET_WM_STATE_STICKY` + compositor ARGB transparency.
3. **Wallpaper & Appearance APIs:**
   - **macOS:** `NSVisualEffectView` (`.behindWindow`) provides native wallpaper tinting and frosted blur; `NSWorkspace.shared.desktopImageURL(for:)` provides the active wallpaper path per `NSScreen`; `NSColor.accentColor` and `NSAppearance` provide system accent and Dark/Light state.
   - **Linux:** `org.freedesktop.portal.Settings` provides `org.freedesktop.appearance` (`color-scheme` and `accent-color`) across modern GNOME, KDE, and wlroots setups. Because Linux has no universal "get current wallpaper file" Wayland portal, wallpaper-based palette extraction uses lightweight per-DE read-only adapters (GNOME `gsettings`, KDE Plasma applet config, XFCE `xfconf`, wlroots daemon state / user fallback path).
4. **Global Hotkeys on Wayland & macOS:**
   - **macOS:** Carbon `RegisterEventHotKey` (requires zero Accessibility permissions for global hotkeys).
   - **Linux X11:** `XGrabKey`.
   - **Linux Wayland:** `org.freedesktop.portal.GlobalShortcuts` via `ashpd` (supported on KDE Plasma, GNOME 48+, and Hyprland/xdg-desktop-portal-hyprland), paired with first-class CLI/IPC commands (`desktop-organizer toggle-peek`, `desktop-organizer toggle-group <id>`, `desktop-organizer toggle-desktop`) so tiling WM users can bind native compositor shortcuts directly.

---

## 4. Approaches Considered & Chosen

| Approach | Summary | Tradeoffs | Decision |
|---|---|---|---|
| **Rust + Zed `gpui` (+ `gpui-kit`)** | Single native GPU-accelerated Rust binary (Metal on macOS, Vulkan/Blade on Linux). Native Wayland `WindowKind::LayerShell`, `WindowBackgroundAppearance::Transparent`/`Blurred`, editor-grade CJK IME, Apache-2.0 license. | Pre-1.0 API churn following Zed; macOS `kCGDesktopIconWindowLevel` / non-activating `NSPanel` and X11 `_NET_WM_WINDOW_TYPE_DESKTOP` require an early platform-layer verification spike (and possibly a small platform hook/patch). Token-based themes instead of raw CSS. | **Chosen** |
| **Rust Core + Qt 6 Quick (QML)** | Native `layer-shell-qt`, strong multi-window transparency, native drag-and-drop and IME. | Licensing friction (LGPLv3/GPLv3/commercial obligations), heavier runtime bundling (~40–60 MB), dual Rust/C++/QML toolchain. | Rejected (license friction) |
| **Rust Core + Tauri v2 (WebView)** | Arbitrary CSS custom themes and rapid web UI iteration. | Linux WebKitGTK Wayland transparency & NVIDIA DMA-BUF fragility; multi-window WebProcess RAM bloat or complex single-canvas click-through masking; no true OS behind-window CSS `backdrop-filter` on Linux. | Rejected (Linux transparency & RAM risk) |
| **Pure Rust `iced` / `Slint`** | Low-footprint Rust GPU UI (`iced_layershell` or Slint + `layer-shika`). | `iced` lacks mature cross-platform IME/drag-and-drop polish compared to `gpui`; `Slint` requires GPLv3 or attribution badge and `winit` raw-handle hooks can fight Slint window state on macOS. | Rejected |
| **Electron / `egoist/mygo`** | Chromium desktop shell / pure-Go GPU framework. | Electron is too heavy for an always-on desktop background layer and has poor Wayland `layer-shell` support; `mygo` is a nascent Go framework without `wlr-layer-shell` support. | Dropped |

---

## 5. Architecture & Functional Design

### 5.1 Workspace Layout (Proposed)

```text
desktop-organizer/
├── Cargo.toml                  # Rust workspace root (Apache-2.0)
├── crates/
│   ├── core/                   # TOML config, groups/items/tags, filter engine, app discovery, launcher, Desktop watcher
│   ├── theme/                  # Theme pack loader, Oklab wallpaper palette extractor, contrast clamping, token resolver
│   ├── platform/               # OS & DE adapters (macOS AppKit, Linux Wayland/X11, hotkeys, tray, wallpaper & appearance watchers)
│   ├── ui/                     # GPUI + gpui-kit surfaces (Fence window, unified Peek/Hidden overlay, Manager/Settings, tag editor)
│   └── cli/                    # Thin IPC binary (`desktop-organizer`) for compositor keybinds & headless control
├── extensions/
│   └── gnome-shell/            # Optional thin GNOME Shell extension for desktop-layer pinning on GNOME Wayland
└── docs/
    └── superpowers/specs/
```

### 5.2 Application Lifecycle & Control Surface

- **Single-instance background daemon:** Enforced via a local IPC socket/lock.
- **macOS:** Runs as a menu-bar accessory (`LSUIElement = true` / `ActivationPolicy::Accessory`), absent from the Dock and `Cmd+Tab` switcher. The menu-bar icon exposes: Peek, Hidden Groups submenu, Toggle Desktop Fences, Quick Add, Open Manager / Settings, Reload Config, and Quit.
- **Linux:** Exposes a `StatusNotifierItem` (SNI) tray icon with the same menu when a tray host is available.
- **Universal tray-less / GNOME Wayland fallback:** Launching `desktop-organizer` while an instance is already running (from the app launcher or via `desktop-organizer open-manager`) opens/focuses the **Manager & Settings** window via IPC. First run with an empty configuration automatically opens the Manager window so users on stock GNOME Wayland or tray-less WMs are never stranded.

### 5.3 Configuration & Data Model (Plain-Text TOML, By-Device)

Config root resolves in order: `$DESKTOP_ORGANIZER_CONFIG_DIR`, then `$XDG_CONFIG_HOME/desktop-organizer` (defaulting to `~/.config/desktop-organizer` on Linux and `~/Library/Application Support/desktop-organizer` on macOS if `XDG_CONFIG_HOME` is unset).

Because installed software, portable paths, and workflows vary **by device** (independent of OS), device-agnostic preferences and themes are separated from device-local groups and monitor geometry:

- **Shareable across devices:**
  1. **`config.toml`** — Global preferences:
     - Active theme name, color mode (`auto_wallpaper` | `system_accent` | `static`), global default opacity & blur mode.
     - Global hotkeys: `peek`, `toggle_hidden_all`, `toggle_desktop`, `quick_add`.
     - Behavior flags: `peek_dismiss_on_launch`, `hidden_dismiss_on_launch`, `desktop_inbox_enabled`, optional `device_profile` name.
  2. **`themes/<name>.toml`** — User-editable theme packs (hot-reloaded on file save).

- **Per-device files** (stored at `<config_dir>/` by default, or `<config_dir>/devices/<device_id>/` when `$DESKTOP_ORGANIZER_DEVICE` or `config.toml`'s `device_profile` is set, allowing a single dotfiles repository to store multiple devices cleanly):
  3. **`groups.toml`** — Semantic groups and entries for this device:
     - Each group (`[[groups]]`):
       - `id`: stable slug (e.g., `"dev-tools"`, `"personal-vault"`).
       - `title`: display name.
       - `visibility`: `"normal"` (default) or `"hidden"`.
       - `hotkey`: optional per-group reveal hotkey (primarily for `hidden` groups; for `normal` groups, opens the Peek board focused on that group).
       - `dismiss_on_launch`: optional per-group override (defaults to `true` for Peek/Hidden).
       - `theme_override`: optional per-group theme name or opacity/tint override.
       - `items`: ordered list of manually curated entries:
         - `id`, `name` (display label), `tags = ["dev", "portable"]` (user-defined strings, normalized case-insensitively).
         - `target`: flat discriminated union:
           - `{ type = "app", app_id = "com.microsoft.VSCode" }` (macOS bundle ID/path or Linux `.desktop` ID)
           - `{ type = "portable", path = "/opt/tools/mytool.AppImage", args = [], cwd = "", terminal = false }`
           - `{ type = "folder", path = "~/Projects" }`
           - `{ type = "url", url = "https://..." }`
         - `icon`: optional custom icon path/name (falls back to OS icon extraction for `.app`, `.desktop`, executable, or file MIME type).
     - Missing/unavailable targets (e.g., uninstalled app or unmounted drive) never fail config loading; they render with a subtle muted missing indicator and context actions (`Relocate` / `Remove`).
  4. **`monitors.toml`** — Monitor geometry state for this device:
     - Keyed by monitor identifier (`connector_name` + resolution hash on Linux, display UUID on macOS).
     - Stores each normal group's `{ x, y, width, height, rolled_up, z_order }`.
     - Disconnected monitors keep their entries intact in `monitors.toml`; their groups remain immediately accessible through the unified Peek overlay board on the active monitor.
  5. **`desktop-state.toml`** *(optional local runtime state, only created if Desktop Inbox is enabled)* — Stores user-assigned tags or hide flags for runtime-projected `~/Desktop` files without polluting `groups.toml`.

### 5.4 Per-Group Tagging & Filtering UX

- Every Fence header (both on the desktop and inside the Peek/Hidden overlay board) includes an inline filter trigger (search icon or typing directly when the group is focused).
- **Query matching semantics:**
  - Plain tokens match against `item.name` (case-insensitive substring + fuzzy subsequence match) **and** `item.tags`.
  - `#tag` tokens filter strictly by user-defined tags (multiple `#tag` tokens combine with AND, e.g., `#dev #portable`).
  - Clickable tag chips appear in the filter bar (derived from tags present in that group) for mouse-only one-click filtering.
  - Inside the unified Peek/Hidden overlay board, a top quick-filter can also jump across visible groups or narrow into a specific group; pressing `Enter` launches the highlighted match, and `Esc` clears the filter (or dismisses the overlay if already empty).
- **Tag management:** Users add/remove tags per item via right-click context menu ("Edit Tags" popover with autocomplete from existing tags) or bulk-tag selected items. Tags are strictly user-authored.

### 5.5 Visibility Modes & Surface Lifecycle

| Mode | Default State | Surface Model & Layer | Reveal Trigger | Dismiss Trigger |
|---|---|---|---|---|
| **Normal** | Visible on desktop at saved `(x, y)` per monitor | One transparent GPUI surface per visible fence:<br>- Wayland (`wlr-layer-shell`): `Layer::Bottom`<br>- X11: `_NET_WM_WINDOW_TYPE_DESKTOP` + below/sticky<br>- macOS: `kCGDesktopIconWindowLevel`<br>- GNOME Wayland: optional extension | Startup / `toggle-desktop` hotkey, tray, or CLI | Roll-up to titlebar; hide/show via `toggle-desktop` hotkey, tray, or CLI |
| **Peek** | Inactive (unmapped) | **Single unified translucent overlay board** on the **currently active monitor** displaying all Normal groups (including groups from disconnected monitors):<br>- Wayland (`wlr-layer-shell`): `Layer::Overlay`<br>- X11: `_NET_WM_STATE_ABOVE` floating<br>- macOS: non-activating floating `NSPanel` above full-screen Spaces<br>- GNOME Wayland: standard centered `xdg_shell` window | Global `peek` hotkey, tray, or CLI `toggle-peek` | Launch item (configurable), `Esc`, click outside, or `peek` hotkey again |
| **Hidden** | **Completely unmapped** (zero mapped surface) | Same **unified overlay board** on the active monitor, scoped to the triggered Hidden group (or all Hidden groups on `toggle_hidden_all`) | Per-group hotkey OR `toggle_hidden_all` hotkey (or CLI `toggle-group <id>`) | Launch item (configurable), `Esc`, focus loss (configurable), or hotkey again |

**Privacy guarantee for Hidden groups:** When inactive, Hidden groups have **no mapped window surface** at all—never 0%-opacity windows—so they cannot appear in screen-share pickers, compositor overview modes, or accidental clicks.

### 5.6 Transparency, Custom Themes & Wallpaper Auto-Color Pipeline

1. **Theme Token Model (`themes/<name>.toml`):**
   - Defines `surface_bg`, `header_bg`, `border_color`, `text_primary`, `text_muted`, `accent`, `tag_chip_bg`, `corner_radius`, `border_width`, `opacity` (`0.0..1.0`), `blur_mode`, `font_family`, `icon_size`, `grid_gap`.
   - Color values accept static hex/RGBA or dynamic palette expressions (e.g., `wallpaper.surface`, `wallpaper.accent`, `mix(wallpaper.primary, #121212, 0.65)`).
2. **Transparency & Blur Modes:**
   - `native_blur`: Uses OS/compositor blur (`NSVisualEffectView` `.behindWindow` on macOS; KWin blur / Hyprland `layerrule` / compositor alpha on Linux).
   - `wallpaper_crop_blur`: Portable frosted glass fallback—reads the active wallpaper, crops the fence's monitor rectangle, and renders a fast downsampled blurred/tinted backdrop inside the translucent GPUI surface. Works even on compositors without behind-window blur.
   - `solid_alpha`: Pure translucent RGBA fill (`WindowBackgroundAppearance::Transparent`) with configurable opacity.
3. **Wallpaper & System Appearance Engine (`crates/theme` + `crates/platform`):**
   - Watches OS appearance changes (`NSAppearance` / `org.freedesktop.portal.Settings`) and wallpaper changes (debounced ~300 ms).
   - Extracts a perceptual **Oklab** palette (dominant background tone, vibrant accent, muted secondary) from a downsampled thumbnail (~128×128, <10 ms).
   - Enforces minimum WCAG AA contrast (4.5:1 for primary text, 3:1 for UI chrome/borders) by clamping lightness in Oklab space so text stays legible against any wallpaper.

### 5.7 Entry Discovery, Drag-and-Drop & Optional Desktop Inbox

- **Adding items without symlink folders:**
  - Drag-and-drop any `.app`, `.desktop`, executable, AppImage, script, folder, or browser URL onto a Fence window (or Manager window) to append a reference entry to `groups.toml`. Never moves or symlinks the underlying file.
  - Built-in **Quick Add** picker searches installed macOS (`/Applications`, `~/Applications`, `/System/Applications`) and Linux (`$XDG_DATA_DIRS/applications`, `~/.local/share/applications`, Flatpak exports) apps plus a "Browse portable binary / script / URL" option.
- **Optional `~/Desktop` Inbox (Runtime-Projected, Non-Destructive):**
  - Opt-in virtual group mirroring real files in `~/Desktop` via a `notify` filesystem watcher, with optional runtime filter rules (e.g., project `*.png` screenshots into a virtual view) without ever writing temporary desktop files into `groups.toml` or moving real files on disk.

---

## 6. Phased Delivery Plan & Risk Gate

### Phase 0 — Platform Windowing Spike (Throwaway Verification Gate)
Before writing product code, build a minimal throwaway `gpui` spike to verify the four highest-risk platform assumptions:
1. **Linux Wayland:** `WindowKind::LayerShell` (`Layer::Bottom` for Normal fences, `Layer::Overlay` for unified Peek/Hidden board) + `WindowBackgroundAppearance::Transparent` with premultiplied alpha and `KeyboardInteractivity::OnDemand` (typing in filter bar works cleanly without stealing keyboard globally).
2. **macOS:** `LSUIElement` menu-bar accessory lifecycle + `kCGDesktopIconWindowLevel` for Normal fences + non-activating floating `NSPanel` for unified Peek/Hidden overlay that appears and accepts filter typing **above native full-screen Spaces without switching Spaces** + `NSVisualEffectView` transparency/blur. Determine whether raw handle hooks suffice or a minimal `gpui_platform` patch is needed.
3. **Linux X11:** Setting `_NET_WM_WINDOW_TYPE_DESKTOP` / `_NET_WM_STATE_BELOW` / `_NET_WM_STATE_STICKY` + RGBA transparency on a `gpui` X11 window.
4. **GNOME Wayland fallback:** Confirm unified Peek/Hidden overlay opens cleanly as a centered transparent `xdg_shell` surface when `LayerShellNotSupportedError` is returned.

*Exit criteria:* Verified technical path (upstream `gpui` vs thin `gpui_platform` patch crate) before starting Phase 1.

### Phase 1 — Core & Usable MVP
- Rust workspace (`core`, `theme`, `platform`, `ui`, `cli`).
- Single-instance daemon, macOS menu-bar accessory, Linux SNI tray, and Manager/Settings window fallback.
- Per-device TOML persistence (`config.toml`, `groups.toml`, `monitors.toml`, `themes/*.toml`) with live reload.
- Virtual groups supporting installed apps, portable binaries/AppImages/scripts, folders, and URLs + drag-and-drop + Quick Add catalog.
- Per-group inline filtering (shortcut name + user-authored tags) and tag editor.
- Transparency (`solid_alpha` + macOS native blur) and static TOML custom themes.
- All three visibility modes: Normal desktop-pinned fences (macOS, Wayland `wlr-layer-shell`, X11), unified Peek overlay board, and unmapped Hidden groups with per-group + global hotkeys and CLI IPC triggers.

### Phase 2 — Adaptive Visuals & Classic Fences Ergonomics
- Wallpaper watchers (macOS `NSWorkspace`, Linux GNOME/KDE/XFCE/wlroots adapters) + `org.freedesktop.portal.Settings` integration.
- Oklab palette extraction + WCAG contrast clamping + `wallpaper_crop_blur` mode.
- Roll-up to titlebar, `toggle-desktop` hide/show, and opt-in runtime-projected `~/Desktop` Inbox.
- In-app Theme & Group Settings UI (built with `gpui-kit`) with live preview.

### Phase 3 — GNOME Wayland Extension & Distribution
- Optional minimal `extensions/gnome-shell` companion for desktop-pinned placement on GNOME Wayland.
- Multi-monitor hotplug/DPI resilience.
- Packaging: macOS `.app` / DMG / Homebrew Cask; Linux native packages (AUR, `.deb`, `.rpm`), AppImage, and static tarball.

---

## 7. Backlog (Post-v1)

- **Multi-page desktop pagination:** Swipe/hotkey switching between multiple desktop pages of Normal fences (similar to Stardock Fences pages).
- **Opt-in double-click empty desktop to hide/show:** Scoped strictly to X11 and opt-in macOS Accessibility mode (never required by default).
- **Windows backend:** Cleanroom Win32/DWM backend if cross-platform demand extends back to Windows.

---

## 8. Architect Calls (Defaults Settled for Review)

These engineering decisions were settled during specification review and can be overridden:
- **Background agent lifecycle + tray-less fallback:** macOS runs as `LSUIElement` menu-bar accessory (keeping Dock/Cmd+Tab clean and enabling non-activating `NSPanel` overlays over full-screen Spaces); Linux uses `StatusNotifierItem` tray; re-launching the app always opens the Manager window via single-instance IPC so stock GNOME Wayland and tray-less WM users are never locked out.
- **Hotkey/tray/CLI `toggle-desktop` instead of desktop double-click hook in v1:** Preserves the anti-goal of never stealing empty-wallpaper clicks on Wayland and avoids macOS TCC Accessibility permissions.
- **Runtime-projected `~/Desktop` Inbox & zero destructive file moves in v1:** Prevents temporary desktop clutter from polluting `groups.toml` and keeps the app safely non-destructive.
- **Native Linux packaging (AUR / `.deb` / `.rpm` / AppImage) instead of Flatpak:** Avoids fighting Flatpak sandboxing when launching arbitrary host portable binaries, AppImages, scripts, and low-latency CLI hotkey triggers.
- **`gpui-kit` for UI primitives & Oklab WCAG AA contrast clamping:** Accelerates inputs/tag chips/popovers/settings and guarantees readable wallpaper-adaptive colors.

## 9. Left to the Builder

- Exact crate versions and feature flags for `gpui`, `gpui_platform`, `gpui-kit`, `ashpd`, `notify`, `image`, and `toml`.
- Exact icon caching directory structure and thumbnail eviction policy.
- Exact IPC transport details (Unix domain socket path, JSON-RPC vs simple line protocol) between `cli`, `ui`, and the optional GNOME Shell extension.
- Exact Oklab k-means / median-cut quantization parameters and debounce timings.
- Unit/integration test harness layout and CI matrix setup.
