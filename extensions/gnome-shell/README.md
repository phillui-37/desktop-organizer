# Desktop Organizer — Optional GNOME Shell Extension

GNOME's Mutter Wayland compositor does not implement `zwlr_layer_shell_v1`. Without this extension, `desktop-organizer` still works cleanly in **Peek** and **Hidden Hotkey Overlay** modes. Installing this lightweight extension adds **desktop-pinned Normal fences** on GNOME 45–48 Wayland.

## Install

```bash
mkdir -p ~/.local/share/gnome-shell/extensions
cp -r desktop-organizer@desktop-organizer.org ~/.local/share/gnome-shell/extensions/
gnome-extensions enable desktop-organizer@desktop-organizer.org
```

Log out and back in on Wayland for GNOME Shell to load the new extension.
