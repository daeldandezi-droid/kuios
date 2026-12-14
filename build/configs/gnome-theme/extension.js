/* KuiOS GNOME Shell Extension - Apple-inspired theme with AI integration */

import GObject from 'gi://GObject';
import St from 'gi://St';
import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Main from 'resource:///org/gnome/shell/ui/main.js';
import PanelMenu from 'resource:///org/gnome/shell/ui/panelMenu.js';
import PopupMenu from 'resource:///org/gnome/shell/ui/popupMenu.js';
import { Extension } from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Mainloop from 'resource:///org/gnome/shell/misc/mainloop.js';

const KUID_SOCKET = '/run/kuid.sock';

const KuiOSAIIndicator = GObject.registerClass(
  class KuiOSAIIndicator extends PanelMenu.Button {
    _init() {
      super._init(0.0, 'KuiOS AI Indicator', false);

      this._icon = new St.Icon({
        icon_name: 'kuios-ai-symbolic',
        style_class: 'system-status-icon kuios-ai-indicator',
        icon_size: 18,
      });

      this._label = new St.Label({
        text: 'AI',
        style_class: 'kuios-ai-indicator',
        y_align: Clutter.ActorAlign.CENTER,
      });

      this._box = new St.BoxLayout({
        style_class: 'kuios-ai-indicator',
        vertical: false,
        x_align: Clutter.ActorAlign.CENTER,
      });
      this._box.add_child(this._icon);
      this._box.add_child(this._label);
      this.add_child(this._box);

      this._status = 'disconnected';
      this._model = null;
      this._updateUI();

      // Connect to kuid socket
      this._connectToKuid();
    }

    _connectToKuid() {
      try {
        this._client = Gio.SocketClient.new();
        this._client.connect_to_host_async(
          'localhost', 0, null,
          (client, result) => {
            try {
              this._connection = client.connect_to_host_finish(result);
              this._status = 'connected';
              this._updateUI();
              this._startMonitoring();
            } catch (e) {
              log(`KuiOS AI: Failed to connect to kuid: ${e.message}`);
              this._status = 'disconnected';
              this._updateUI();
              // Retry after 5 seconds
              GLib.timeout_add_seconds(GLib.PRIORITY_DEFAULT, 5, () => {
                this._connectToKuid();
                return GLib.SOURCE_REMOVE;
              });
            }
          }
        );
      } catch (e) {
        log(`KuiOS AI: Connection error: ${e.message}`);
      }
    }

    _startMonitoring() {
      if (!this._connection) return;

      const inputStream = this._connection.get_input_stream();
      const dataStream = new Gio.DataInputStream({ base_stream: inputStream });

      this._readLine(dataStream);
    }

    _readLine(dataStream) {
      dataStream.read_line_async(GLib.PRIORITY_DEFAULT, null, (stream, result) => {
        try {
          const [line, length] = stream.read_line_finish(result);
          if (line) {
            this._parseStatus(line);
          }
          // Continue reading
          this._readLine(dataStream);
        } catch (e) {
          log(`KuiOS AI: Read error: ${e.message}`);
          this._status = 'disconnected';
          this._updateUI();
          this._connectToKuid();
        }
      });
    }

    _parseStatus(line) {
      try {
        const data = JSON.parse(line);
        if (data.type === 'status') {
          this._status = data.status || 'idle';
          this._model = data.model || null;
          this._updateUI();
        }
      } catch (e) {
        // Ignore parse errors
      }
    }

    _updateUI() {
      switch (this._status) {
        case 'connected':
        case 'idle':
          this._icon.icon_name = 'kuios-ai-idle-symbolic';
          this._label.text = 'AI';
          this._box.style_class = 'kuios-ai-indicator';
          break;
        case 'loading':
          this._icon.icon_name = 'kuios-ai-loading-symbolic';
          this._label.text = 'Loading...';
          this._box.style_class = 'kuios-ai-indicator';
          break;
        case 'inference':
          this._icon.icon_name = 'kuios-ai-running-symbolic';
          this._label.text = 'Running';
          this._box.style_class = 'kuios-ai-indicator running';
          break;
        case 'error':
          this._icon.icon_name = 'kuios-ai-error-symbolic';
          this._label.text = 'Error';
          this._box.style_class = 'kuios-ai-indicator';
          break;
        default:
          this._icon.icon_name = 'kuios-ai-disconnected-symbolic';
          this._label.text = 'AI';
          this._box.style_class = 'kuios-ai-indicator';
      }

      // Tooltip with model info
      let tooltip = `KuiOS AI Daemon\nStatus: ${this._status}`;
      if (this._model) {
        tooltip += `\nModel: ${this._model}`;
      }
      this.set_tooltip_text(tooltip);
    }

    _sendCommand(command) {
      if (!this._connection) return;

      const outputStream = this._connection.get_output_stream();
      const dataStream = new Gio.DataOutputStream({ base_stream: outputStream });
      const msg = JSON.stringify(command) + '\n';

      dataStream.put_string_async(
        msg,
        GLib.PRIORITY_DEFAULT,
        null,
        (stream, result) => {
          try {
            stream.put_string_finish(result);
          } catch (e) {
            log(`KuiOS AI: Send error: ${e.message}`);
          }
        }
      );
    }

    // Menu items
    _createMenu() {
      this.menu.removeAll();

      // Status item
      const statusItem = new PopupMenu.PopupMenuItem(`Status: ${this._status}`);
      statusItem.actor.add_style_class_name('kuios-menu-header');
      this.menu.addMenuItem(statusItem);

      if (this._model) {
        const modelItem = new PopupMenu.PopupMenuItem(`Model: ${this._model}`);
        modelItem.actor.add_style_class_name('kuios-menu-model');
        this.menu.addMenuItem(modelItem);
      }

      this.menu.addMenuItem(new PopupMenu.PopupSeparatorMenuItem());

      // Actions
      const modelsItem = new PopupMenu.PopupMenuItem('Manage Models');
      modelsItem.connect('activate', () => {
        this._sendCommand({ type: 'list_models' });
        // Could open model manager dialog
      });
      this.menu.addMenuItem(modelsItem);

      const settingsItem = new PopupMenu.PopupMenuItem('AI Settings');
      settingsItem.connect('activate', () => {
        Gio.AppInfo.launch_default_for_uri('kuios://ai-settings', null);
      });
      this.menu.addMenuItem(settingsItem);

      this.menu.addMenuItem(new PopupMenu.PopupSeparatorMenuItem());

      // Quick actions
      const chatItem = new PopupMenu.PopupMenuItem('Open AI Chat');
      chatItem.connect('activate', () => {
        Gio.AppInfo.launch_default_for_uri('kuios://ai-chat', null);
      });
      this.menu.addMenuItem(chatItem);

      const shellItem = new PopupMenu.PopupMenuItem('AI Shell');
      shellItem.connect('activate', () => {
        const app = Gio.AppInfo.create_from_commandline('kui-shell', 'KuiOS AI Shell', Gio.AppInfoCreateFlags.NONE);
        app.launch([], null);
      });
      this.menu.addMenuItem(shellItem);

      this.menu.addMenuItem(new PopupMenu.PopupSeparatorMenuItem());

      const restartItem = new PopupMenu.PopupMenuItem('Restart Daemon');
      restartItem.connect('activate', () => {
        this._sendCommand({ type: 'restart' });
      });
      this.menu.addMenuItem(restartItem);
    }
  }
);

const KuiOSQuickSettings = GObject.registerClass(
  class KuiOSQuickSettings extends PanelMenu.Button {
    _init() {
      super._init(0.0, 'KuiOS Quick Settings', false);

      this._icon = new St.Icon({
        icon_name: 'kuios-settings-symbolic',
        style_class: 'system-status-icon',
        icon_size: 18,
      });
      this.add_child(this._icon);

      // Add quick settings items
      this._addQuickSettings();
    }

    _addQuickSettings() {
      // AI Compute Profile
      const profileItem = new PopupMenu.PopupSwitchMenuItem('NPU Acceleration', true);
      profileItem.connect('toggled', (item, state) => {
        // Send to kuid
      });
      this.menu.addMenuItem(profileItem);

      const profileItem2 = new PopupMenu.PopupSwitchMenuItem('GPU Offload', true);
      this.menu.addMenuItem(profileItem2);

      this.menu.addMenuItem(new PopupMenu.PopupSeparatorMenuItem());

      // Power Profile
      const powerMenu = new PopupMenu.PopupSubMenuMenuItem('Power Profile');
      const performance = new PopupMenu.PopupMenuItem('Performance');
      const balanced = new PopupMenu.PopupMenuItem('Balanced');
      const powerSave = new PopupMenu.PopupMenuItem('Power Saver');
      powerMenu.menu.addMenuItem(performance);
      powerMenu.menu.addMenuItem(balanced);
      powerMenu.menu.addMenuItem(powerSave);
      this.menu.addMenuItem(powerMenu);

      // KuiOS version
      this.menu.addMenuItem(new PopupMenu.PopupSeparatorMenuItem());
      const versionItem = new PopupMenu.PopupMenuItem('KuiOS 1.0.0');
      versionItem.actor.add_style_class_name('kuios-menu-version');
      this.menu.addMenuItem(versionItem);
    }
  }
);

export default class KuiOSThemeExtension extends Extension {
  enable() {
    this._aiIndicator = new KuiOSAIIndicator();
    this._quickSettings = new KuiOSQuickSettings();

    // Add to panel (left side for AI, right side for quick settings)
    Main.panel.addToStatusArea('kuios-ai', this._aiIndicator, 1, 'left');
    Main.panel.addToStatusArea('kuios-quick', this._quickSettings, 0, 'right');

    // Apply custom theme CSS
    this._applyTheme();
  }

  disable() {
    if (this._aiIndicator) {
      this._aiIndicator.destroy();
      this._aiIndicator = null;
    }
    if (this._quickSettings) {
      this._quickSettings.destroy();
      this._quickSettings = null;
    }
    this._removeTheme();
  }

  _applyTheme() {
    // Theme is applied via stylesheet.css loaded by gnome-shell
    // This could also dynamically inject CSS if needed
    log('KuiOS Theme: Applied Apple-inspired dark theme');
  }

  _removeTheme() {
    log('KuiOS Theme: Removed');
  }
}