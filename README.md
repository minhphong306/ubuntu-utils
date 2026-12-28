# ubuntu-utils

A modular system-tray utility for Ubuntu (GNOME), inspired by the macOS app
Vorssaint. It lives in the top bar as a StatusNotifierItem (rendered by
Ubuntu's built-in AppIndicator extension) with an optional GTK4 window.

Target: Ubuntu 24.04 / GNOME Shell 46. It uses GDK and D-Bus only, so it
works on both X11 and Wayland sessions.

## Features

| Feature | Description |
|---|---|
| Clipboard manager | Watches `gdk::Clipboard` for text changes, keeps a deduplicated capped history (default 500) persisted to `~/.local/share/ubuntu-utils/clipboard-history.json`. Browse, search, click-to-copy-back, and clear from the window; clear from the tray menu. |
| Network speed | Samples `/proc/net/dev` once per second across non-loopback interfaces. Current ↓/↑ rate is shown in the tray tooltip, the tray menu, and the window. |
| Keep awake | Presets: 15 min, 30 min, 1 hour, indefinite, off. Blocks suspend via `org.freedesktop.login1.Manager.Inhibit` ("sleep", block mode) and session idle/screen blanking via `org.gnome.SessionManager.Inhibit`. Inhibitors are released on expiry, on "Off", and on quit. Remaining time is shown in the window and the tray tooltip/menu. |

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
    clipboard/                history store + gdk clipboard watcher
    network/                  /proc/net/dev sampler
    keep_awake/               presets, D-Bus inhibitors, controller task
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
