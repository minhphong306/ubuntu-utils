// Companion GNOME Shell extension for ubuntu-utils.
//
// Polls the `Speed()` method the app exposes on the session bus
// (org.ubuntu_utils.Speed /org/ubuntu_utils/Speed) once per second and
// draws the returned "↓ x  ↑ y" text in the panel, near the clock.
// Shows nothing while the app is not running.

import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import St from 'gi://St';

import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import * as PanelMenu from 'resource:///org/gnome/shell/ui/panelMenu.js';

const BUS_NAME = 'org.ubuntu_utils.Speed';
const OBJECT_PATH = '/org/ubuntu_utils/Speed';
const IFACE = 'org.ubuntu_utils.Speed';

export default class UbuntuUtilsSpeedExtension extends Extension {
    enable() {
        this._button = new PanelMenu.Button(0.0, this.metadata.name, false);
        this._label = new St.Label({
            text: '',
            y_align: Clutter.ActorAlign.CENTER,
            style_class: 'ubuntu-utils-speed',
        });
        this._button.add_child(this._label);
        Main.panel.addToStatusArea(this.uuid, this._button);

        this._timer = GLib.timeout_add_seconds(GLib.PRIORITY_DEFAULT, 1, () => {
            Gio.DBus.session.call(
                BUS_NAME,
                OBJECT_PATH,
                IFACE,
                'Speed',
                null,
                null,
                Gio.DBusCallFlags.NONE,
                -1,
                null,
                (connection, result) => {
                    try {
                        const [text] = connection.call_finish(result).deep_unpack();
                        this._label.set_text(text);
                    } catch (_e) {
                        // App not running or interface missing.
                        this._label.set_text('');
                    }
                },
            );
            return GLib.SOURCE_CONTINUE;
        });
    }

    disable() {
        if (this._timer) {
            GLib.source_remove(this._timer);
            this._timer = null;
        }
        if (this._button) {
            this._button.destroy();
            this._button = null;
        }
        this._label = null;
    }
}
