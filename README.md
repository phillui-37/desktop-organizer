# desktop-organizer

Cleanroom, open-source (Apache-2.0) desktop navigation portal for **macOS** and **Linux** (GTK and Qt desktops across Wayland and X11), inspired by Stardock Fences and built in Rust with Zed's **GPUI (`0.3.0`)**.

## Highlights (Phase 1 MVP)

- **Usage-based virtual groups (Fences):** Organize installed apps (`.app`, `.desktop`), portable executables / AppImages / scripts, folders, and URLs without manual symlink folders or OS registration.
- **Per-group inline filtering & user tags:** Filter instantly by shortcut name and user-authored `#tag` tokens (AND semantics, CJK/Unicode-safe, clickable tag chips).
- **Three visibility modes:**
  - **Normal** desktop-pinned fences (`wlr-layer-shell` `Layer::Bottom` on Wayland, EWMH desktop hints on X11, `kCGDesktopIconWindowLevel` on macOS).
  - **Peek** unified translucent overlay board on the active monitor (including groups from disconnected monitors and GNOME Wayland fallback).
  - **Hidden groups** (`visibility = "hidden"`), unmapped by default and revealed only via hotkeys or CLI triggers.
- **Transparency & custom TOML themes:** Per-theme and per-group opacity/blur configuration with live reload.
- **Dotfiles-friendly by-device config:** Shareable `config.toml` + `themes/*.toml` paired with per-device `groups.toml` + `monitors.toml`.

## Quick Start

Requires Rust `>= 1.95` (or nightly; verified on `rustc 1.102.0-nightly`).

```bash
# Run full workspace tests (core, theme, platform, cli, and headless GPUI UI tests)
cargo +nightly test --workspace

# Run the daemon (single-instance; re-running opens the Manager window)
cargo +nightly run -p desktop-organizer-ui --bin desktop-organizer-daemon

# Trigger actions via CLI (ideal for Wayland compositor keybinds)
cargo +nightly run -p desktop-organizer-cli -- toggle-peek
cargo +nightly run -p desktop-organizer-cli -- toggle-hidden-all
cargo +nightly run -p desktop-organizer-cli -- toggle-group <group_id>
cargo +nightly run -p desktop-organizer-cli -- toggle-desktop
cargo +nightly run -p desktop-organizer-cli -- open-manager
```

## Documentation

- [Design Specification](docs/superpowers/specs/2026-12-13-desktop-organizer-design.md)
- [Phase 0 Spike Report](docs/superpowers/specs/2026-12-13-phase-0-spike-report.md)
- [Phase 0 + Phase 1 Implementation Plan](docs/superpowers/plans/2026-12-13-phase-0-1-mvp.md)

## License

Apache-2.0 — see [LICENSE](LICENSE).
