mod config;
mod modules;
mod paths;
mod state;
mod tray;
mod window;

use std::cell::RefCell;
use std::rc::Rc;

use gtk4::prelude::*;
use ksni::TrayMethods;

use config::Config;
use modules::clipboard::ClipboardHistory;
use state::{BgCommand, UiEvent};

fn main() -> gtk4::glib::ExitCode {
    let config = Config::load();

    let history = Rc::new(RefCell::new(ClipboardHistory::load(
        &paths::clipboard_history_file(),
        config.clipboard.max_entries,
    )));

    let shared = state::new_shared();
    let (ui_tx, ui_rx) = async_channel::unbounded::<UiEvent>();
    let (bg_tx, bg_rx) = tokio::sync::mpsc::unbounded_channel::<BgCommand>();

    // Background thread: tokio runtime hosting the StatusNotifierItem
    // tray service and the keep-awake D-Bus controller.
    {
        let shared = shared.clone();
        let config = config.clone();
        let ui_tx = ui_tx.clone();
        let bg_tx2 = bg_tx.clone();
        std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("tokio runtime");
            rt.block_on(async move {
                let tray = tray::UbuntuTray {
                    shared: shared.clone(),
                    ui_tx: ui_tx.clone(),
                    bg_tx: bg_tx2,
                    network_enabled: config.network.enabled,
                    clipboard_enabled: config.clipboard.enabled,
                    keep_awake_enabled: config.keep_awake.enabled,
                };
                // Assume SNI is available so we retry/wait instead of
                // failing outright if the watcher is slow to start.
                let handle = match tray.assume_sni_available(true).spawn().await {
                    Ok(handle) => Some(handle),
                    Err(err) => {
                        eprintln!("ubuntu-utils: tray service failed: {err}");
                        None
                    }
                };
                // Session-bus interface read by the GNOME Shell
                // extension that draws network speed on the panel.
                let _speed_conn = match zbus::Connection::session().await {
                    Ok(conn) => {
                        let iface = modules::network::SpeedInterface::new(shared.clone());
                        if let Err(err) = conn
                            .object_server()
                            .at(modules::network::OBJECT_PATH, iface)
                            .await
                        {
                            eprintln!("ubuntu-utils: speed object failed: {err}");
                        }
                        if let Err(err) = conn.request_name(modules::network::BUS_NAME).await {
                            eprintln!("ubuntu-utils: could not own speed bus name: {err}");
                        }
                        Some(conn)
                    }
                    Err(err) => {
                        eprintln!("ubuntu-utils: session bus unavailable: {err}");
                        None
                    }
                };
                modules::keep_awake::run_controller(bg_rx, shared, handle, ui_tx).await;
            });
        });
    }

    let app = gtk4::Application::builder()
        .application_id("dev.ubuntutils.App")
        .build();

    app.connect_activate(move |app| {
        window::build(
            app,
            window::UiContext {
                shared: shared.clone(),
                config: config.clone(),
                ui_rx: ui_rx.clone(),
                bg_tx: bg_tx.clone(),
                history: history.clone(),
                history_path: paths::clipboard_history_file(),
            },
        );
    });

    app.run()
}
