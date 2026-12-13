import { Extension } from 'resource:///org/gnome/shell/extensions/extension.js';

export default class DesktopOrganizerExtension extends Extension {
    enable() {
        this._signals = [];
        this._windowSignals = new Map();

        const createdId = global.display.connect('window-created', (_display, win) => {
            this._watchWindow(win);
            this._applyIfFence(win);
        });
        this._signals.push([global.display, createdId]);

        const restackedId = global.display.connect('restacked', () => {
            for (const actor of global.get_window_actors()) {
                if (actor.meta_window) {
                    this._applyIfFence(actor.meta_window);
                }
            }
        });
        this._signals.push([global.display, restackedId]);

        for (const actor of global.get_window_actors()) {
            if (actor.meta_window) {
                this._watchWindow(actor.meta_window);
                this._applyIfFence(actor.meta_window);
            }
        }
    }

    disable() {
        for (const [obj, id] of this._signals) {
            obj.disconnect(id);
        }
        this._signals = [];
        for (const [win, ids] of this._windowSignals.entries()) {
            for (const id of ids) {
                win.disconnect(id);
            }
        }
        this._windowSignals.clear();
    }

    _watchWindow(win) {
        if (this._windowSignals.has(win)) {
            return;
        }
        const wmClassId = win.connect('notify::wm-class', () => this._applyIfFence(win));
        const unmanagedId = win.connect('unmanaging', () => {
            const ids = this._windowSignals.get(win) || [];
            for (const id of ids) {
                win.disconnect(id);
            }
            this._windowSignals.delete(win);
        });
        this._windowSignals.set(win, [wmClassId, unmanagedId]);
    }

    _applyIfFence(win) {
        const wmClass = (win.get_wm_class() || '').toLowerCase();
        // Manager uses `desktop-organizer-manager`; overlay uses `desktop-organizer-overlay`.
        if (wmClass === 'desktop-organizer') {
            win.stick();
            win.lower();
        }
    }
}
