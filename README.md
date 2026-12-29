# ubuntu-utils

A modular system-tray utility for Ubuntu (GNOME), inspired by the macOS app
Vorssaint. It lives in the top bar as a StatusNotifierItem (rendered by
Ubuntu's built-in AppIndicator extension) with an optional GTK4 window.

Target: Ubuntu 24.04 / GNOME Shell 46. It uses GDK and D-Bus only, so it
works on both X11 and Wayland sessions.

## Install a release

Grab `ubuntu-utils_*.deb` or `ubuntu-utils-*-linux-gnu.tar.gz` from
[GitHub Releases](../../releases). On a stock Ubuntu desktop (GTK 4 is
already installed):

```sh
# .deb — installs /usr/bin/ubuntu-utils and an app-menu entry
sudo apt install ./ubuntu-utils_*_amd64.deb

# or the tarball — binary + companion GNOME extension
sudo install -m755 ubuntu-utils /usr/local/bin/
```

The VPN section talks to `openvpn3` and `nmcli` when present; without
them it simply shows "No VPN connections found".

Releases are built by `.github/workflows/release.yml` whenever a `v*`
tag is pushed:

```sh
git tag v0.1.0 && git push origin v0.1.0
```

## Features

| Feature | Description |
|---|---|
| Clipboard manager | Watches `gdk::Clipboard` for text changes, keeps a deduplicated capped history (default 500 per tab) persisted to `~/.local/share/ubuntu-utils/clipboard-history.json`. Browse, search, click-to-copy-back, and clear from the window; clear from the tray menu. Clips can be organized into CopyQ-style **tabs**: a built-in `Clipboard` tab receives every new clip, and user-created tabs can be added (`+` button), renamed or deleted (right-click a tab). Right-click an entry to move it to another tab. Tabs and their entries are persisted across restarts. |
| Network speed | Samples `/proc/net/dev` once per second across non-loopback interfaces. Current ↓/↑ rate is shown in the tray tooltip, the tray menu, the window, and — via the optional GNOME Shell extension below — directly on the top panel. |
| Keep awake | Presets: 15 min, 30 min, 1 hour, indefinite, off. Blocks suspend via `org.freedesktop.login1.Manager.Inhibit` ("sleep", block mode) and session idle/screen blanking via `org.gnome.SessionManager.Inhibit`. Inhibitors are released on expiry, on "Off", and on quit. Remaining time is shown in the window and the tray tooltip/menu. |
| VPN manager | Lists VPN connections from OpenVPN 3 (`openvpn3 sessions-list` / `configs-list`) and NetworkManager (`vpn`/`wireguard` profiles via `nmcli`), with device and remote endpoint for active ones. Each entry gets a Disconnect (or Connect) button — OpenVPN 3 sessions are disconnected with `session-manage --disconnect`, profiles are (re)started with `session-start --background`, NetworkManager profiles with `nmcli connection up/down`. `.ovpn` files seen in running sessions — or picked via "Add .ovpn profile…" — are remembered in `~/.local/share/ubuntu-utils/vpn-profiles.json` so they can be reconnected later. |

## Panel speed indicator (GNOME Shell extension)

StatusNotifierItem icons are too small (~22 px) to render legible speed
text, so the app instead exposes the current rate over D-Bus
(`org.ubuntu_utils.Speed`, object `/org/ubuntu_utils/Speed`, method
`Speed() -> s`) and ships a minimal companion extension that draws it in
the panel, Vitals-style.

Install it with:

```sh
mkdir -p ~/.local/share/gnome-shell/extensions/ubuntu-utils-speed@local
cp gnome-extension/* ~/.local/share/gnome-shell/extensions/ubuntu-utils-speed@local/
# On X11: restart the shell with Alt+F2, type `r`, press Enter.
# On Wayland: log out and back in.
gnome-extensions enable ubuntu-utils-speed@local
```

The indicator appears in the top-right status area and shows
`↓ 1.2 MB/s  ↑ 34 KB/s` while `ubuntu-utils` is running; it is empty
otherwise.

## System dependencies

```sh
sudo apt install build-essential pkg-config libgtk-4-dev
```

Everything else (`ksni` for the StatusNotifierItem, `zbus` for D-Bus) is
pure Rust and pulled in by cargo.

## Build, test, run

```sh
cargo build            # debug binary at target/debug/ubuntu-utils
cargo test             # unit tests for history, rate calc, config, presets
cargo clippy           # lints
cargo run              # or: ./target/debug/ubuntu-utils &
```

The app starts in the tray with no window. Click the icon (or use the
"Open Ubuntu Utils" menu entry) to toggle the window. Quit from the tray
menu.

## Configuration

Optional file `~/.config/ubuntu-utils/config.toml`. The app runs with
defaults if the file is absent.

```toml
[clipboard]
enabled = true
max_entries = 500

[network]
enabled = true

[keep_awake]
enabled = true

[vpn]
enabled = true
```

## Layout

```
src/
  main.rs                     wiring: config, channels, bg thread, GTK app
  config.rs / paths.rs        TOML config, XDG paths
  state.rs                    state shared between UI and tray threads
  tray.rs                     ksni StatusNotifierItem (icon, menu, tooltip)
  window.rs                   GTK4 main window
  modules/
    clipboard/                tabbed history store + gdk clipboard watcher
    network/                  /proc/net/dev sampler + Speed D-Bus interface
    keep_awake/               presets, D-Bus inhibitors, controller task
    vpn/                      openvpn3 + nmcli listing, connect/disconnect,
                              remembered .ovpn profiles
gnome-extension/              companion GNOME Shell extension (panel speed)
```

The tray and D-Bus work run on a tokio runtime on a background thread;
GTK owns the main thread. They communicate over `async-channel` /
`tokio::mpsc` and a small `Mutex`-protected shared state.

## Note: building without root

If `pkg-config`/`libgtk-4-dev` cannot be installed, this repository was
developed against a local sysroot at `~/gtk-sysroot` (Ubuntu `.deb`s
extracted with `dpkg -x`). Build with:

```sh
PATH=$HOME/gtk-sysroot/bin:$PATH cargo build
```
