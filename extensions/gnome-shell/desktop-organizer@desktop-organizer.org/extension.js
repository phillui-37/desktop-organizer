import { Extension } from 'resource:///org/gnome/shell/extensions/extension.js';

export default class DesktopOrganizerExtension extends Extension {
    enable() {
        this._windowCreatedId = global.display.connect('window-created', (_display, win) => {
            this._applyIfFence(win);
        });

        for (const actor of global.get_window_actors()) {
            const win = actor.meta_window;
            if (win) {
                this._applyIfFence(win);
            }
        }
    }

    disable() {
        if (this._windowCreatedId) {
            global.display.disconnect(this._windowCreatedId);
            this._windowCreatedId = null;
        }
    }

    _applyIfFence(win) {
        const wmClass = (win.get_wm_class() || '').toLowerCase();
        const title = (win.get_title() || '').toLowerCase();
        // Pin only Normal desktop fence windows; never demote Overlay or Manager windows.
        if (wmClass === 'desktop-organizer' && !title.includes('manager')) {
            win.stick();
            win.lower();
        }
    }
}
