use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Instant;

use gtk4::glib::ControlFlow;
use gtk4::prelude::*;
use gtk4::{Application, ApplicationWindow, Orientation};
use tokio::sync::mpsc::UnboundedSender;

use crate::config::Config;
use crate::modules::clipboard::ClipboardHistory;
use crate::modules::keep_awake::{KeepAwake, describe};
use crate::modules::network::{NetSampler, format_rate};
use crate::state::{BgCommand, Shared, UiEvent};

/// Everything the GTK side needs from the rest of the application.
pub struct UiContext {
    pub shared: Shared,
    pub config: Config,
    pub ui_rx: async_channel::Receiver<UiEvent>,
    pub bg_tx: UnboundedSender<BgCommand>,
    pub history: Rc<RefCell<ClipboardHistory>>,
    pub history_path: PathBuf,
}

struct ClipboardView {
    history: Rc<RefCell<ClipboardHistory>>,
    /// Texts of the currently displayed (filtered) rows, newest first.
    filtered: RefCell<Vec<String>>,
    list: gtk4::ListBox,
    heading: gtk4::Label,
    path: PathBuf,
}

impl ClipboardView {
    fn refresh(&self, query: &str) {
        while let Some(row) = self.list.row_at_index(0) {
            self.list.remove(&row);
        }
        let query = query.to_lowercase();
        let filtered: Vec<String> = {
            let history = self.history.borrow();
            self.heading
                .set_label(&format!("Clipboard history ({})", history.len()));
            history
                .entries()
                .iter()
                .filter(|e| query.is_empty() || e.text.to_lowercase().contains(&query))
                .map(|e| {
                    self.list.append(&entry_row(e.text.trim(), e.timestamp));
                    e.text.clone()
                })
                .collect()
        };
        *self.filtered.borrow_mut() = filtered;
    }

    fn clear(&self) {
        self.history.borrow_mut().clear();
        self.persist();
    }

    fn persist(&self) {
        if let Err(err) = self.history.borrow().save(&self.path) {
            eprintln!("ubuntu-utils: could not save clipboard history: {err}");
        }
    }
}

fn format_timestamp(ts: i64) -> String {
    gtk4::glib::DateTime::from_unix_local(ts)
        .and_then(|dt| dt.format("%Y-%m-%d %H:%M:%S"))
        .map(|s| s.to_string())
        .unwrap_or_default()
}

fn entry_row(text: &str, timestamp: i64) -> gtk4::ListBoxRow {
    let single_line: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let label = gtk4::Label::builder()
        .label(&single_line)
        .xalign(0.0)
        .ellipsize(gtk4::pango::EllipsizeMode::End)
        .build();
    label.set_tooltip_text(Some(text));

    let time = gtk4::Label::builder()
        .label(format_timestamp(timestamp))
        .xalign(0.0)
        .build();
    time.add_css_class("dim-label");
    time.add_css_class("caption");

    let vbox = gtk4::Box::new(Orientation::Vertical, 2);
    vbox.append(&label);
    vbox.append(&time);
    let row = gtk4::ListBoxRow::new();
    row.set_child(Some(&vbox));
    row
}

fn section_heading(text: &str) -> gtk4::Label {
    let label = gtk4::Label::builder()
        .label(text)
        .xalign(0.0)
        .build();
    label.add_css_class("heading");
    label
}

/// Build the main window (initially hidden), wire up the clipboard
/// watcher, the 1 Hz refresh timer, and the tray-event consumer.
pub fn build(app: &Application, ctx: UiContext) {
    let UiContext {
        shared,
        config,
        ui_rx,
        bg_tx,
        history,
        history_path,
    } = ctx;

    let window = ApplicationWindow::builder()
        .application(app)
        .title("Ubuntu Utils")
        .default_width(520)
        .default_height(600)
        .build();
    // Closing the window hides it; the app keeps running in the tray.
    window.connect_close_request(|window| {
        window.set_visible(false);
        gtk4::glib::Propagation::Stop
    });

    let vbox = gtk4::Box::new(Orientation::Vertical, 8);
    vbox.set_margin_top(12);
    vbox.set_margin_bottom(12);
    vbox.set_margin_start(12);
    vbox.set_margin_end(12);
    window.set_child(Some(&vbox));

    // ---- Clipboard section ----
    let clipboard_view: Option<Rc<ClipboardView>> = if config.clipboard.enabled {
        let heading = section_heading("Clipboard history");
        vbox.append(&heading);

        let search = gtk4::SearchEntry::builder()
            .placeholder_text("Filter clipboard…")
            .build();
        vbox.append(&search);

        let list = gtk4::ListBox::new();
        list.set_selection_mode(gtk4::SelectionMode::None);
        let scrolled = gtk4::ScrolledWindow::builder()
            .child(&list)
            .min_content_height(200)
            .vexpand(true)
            .build();
        vbox.append(&scrolled);

        let clear = gtk4::Button::with_label("Clear history");
        vbox.append(&clear);

        let view = Rc::new(ClipboardView {
            history: history.clone(),
            filtered: RefCell::new(Vec::new()),
            list,
            heading,
            path: history_path.clone(),
        });
        view.refresh("");

        // Row activated -> copy text back to the clipboard.
        let weak = Rc::downgrade(&view);
        view.list.connect_row_activated(move |_, row| {
            let Some(view) = weak.upgrade() else { return };
            let index = row.index();
            let filtered = view.filtered.borrow();
            if let (Some(text), Some(display)) = (
                filtered.get(index as usize),
                gtk4::gdk::Display::default(),
            ) {
                display.clipboard().set_text(text);
            }
        });

        let weak = Rc::downgrade(&view);
        search.connect_search_changed(move |entry| {
            if let Some(view) = weak.upgrade() {
                view.refresh(&entry.text());
            }
        });

        let weak = Rc::downgrade(&view);
        clear.connect_clicked(move |_| {
            if let Some(view) = weak.upgrade() {
                view.clear();
                view.refresh("");
            }
        });

        Some(view)
    } else {
        None
    };

    // ---- Network section ----
    let net_label: Option<gtk4::Label> = if config.network.enabled {
        vbox.append(&section_heading("Network"));
        let label = gtk4::Label::builder()
            .xalign(0.0)
            .label("↓ 0 B/s  ↑ 0 B/s")
            .build();
        vbox.append(&label);
        Some(label)
    } else {
        None
    };

    // ---- Keep-awake section ----
    let awake_controls: Option<(gtk4::DropDown, gtk4::Label, Rc<Cell<bool>>)> =
        if config.keep_awake.enabled {
            vbox.append(&section_heading("Keep awake"));
            let row = gtk4::Box::new(Orientation::Horizontal, 8);
            let labels: Vec<&str> = KeepAwake::PRESETS.iter().map(|p| p.label()).collect();
            let dropdown = gtk4::DropDown::from_strings(&labels);
            dropdown.set_selected(
                KeepAwake::PRESETS
                    .iter()
                    .position(|&p| p == shared.lock().unwrap().keep_awake)
                    .unwrap_or(KeepAwake::PRESETS.len() - 1) as u32,
            );
            let countdown = gtk4::Label::builder().xalign(0.0).build();
            row.append(&dropdown);
            row.append(&countdown);
            vbox.append(&row);

            let syncing = Rc::new(Cell::new(false));
            let bg = bg_tx.clone();
            let syncing_clone = syncing.clone();
            dropdown.connect_selected_notify(move |dropdown| {
                if syncing_clone.get() {
                    return;
                }
                let index = dropdown.selected() as usize;
                let mode = KeepAwake::PRESETS.get(index).copied().unwrap_or_default();
                let _ = bg.send(BgCommand::SetKeepAwake(mode));
            });
            Some((dropdown, countdown, syncing))
        } else {
            None
        };

    // ---- Clipboard watcher ----
    if config.clipboard.enabled
        && let (Some(display), Some(view)) =
            (gtk4::gdk::Display::default(), clipboard_view.clone())
    {
        let on_change: Rc<dyn Fn()> = Rc::new(move || {
            view.persist();
            view.refresh("");
        });
        crate::modules::clipboard::watch(
            &display.clipboard(),
            history.clone(),
            on_change,
        );
    }

    // ---- 1 Hz timer: network sampling + keep-awake countdown ----
    let mut sampler = NetSampler::new();
    {
        let shared = shared.clone();
        let net_label = net_label.clone();
        let awake_controls = awake_controls.clone();
        let enabled = config.clone();
        gtk4::glib::timeout_add_local(std::time::Duration::from_secs(1), move || {
            if enabled.network.enabled && let Ok((rx, tx)) = sampler.sample() {
                shared.lock().unwrap().net = crate::state::NetRates {
                    rx_bps: rx,
                    tx_bps: tx,
                };
                if let Some(label) = &net_label {
                    label.set_label(&format!(
                        "↓ {}  ↑ {}",
                        format_rate(rx),
                        format_rate(tx)
                    ));
                }
            }
            if let Some((dropdown, countdown, syncing)) = &awake_controls {
                let (mode, deadline) = {
                    let state = shared.lock().unwrap();
                    (state.keep_awake, state.keep_awake_deadline)
                };
                countdown.set_label(&describe(mode, deadline, Instant::now()));
                // Keep the dropdown in sync with tray-driven changes.
                let wanted = KeepAwake::PRESETS
                    .iter()
                    .position(|&p| p == mode)
                    .unwrap_or(KeepAwake::PRESETS.len() - 1)
                    as u32;
                if dropdown.selected() != wanted {
                    syncing.set(true);
                    dropdown.set_selected(wanted);
                    syncing.set(false);
                }
            }
            ControlFlow::Continue
        });
    }

    // ---- Tray-event consumer ----
    {
        let window = window.clone();
        let app = app.clone();
        let view = clipboard_view.clone();
        gtk4::glib::MainContext::default().spawn_local(async move {
            while let Ok(event) = ui_rx.recv().await {
                match event {
                    UiEvent::ToggleWindow => {
                        if window.is_visible() {
                            window.set_visible(false);
                        } else {
                            window.present();
                        }
                    }
                    UiEvent::ClearClipboardHistory => {
                        if let Some(view) = &view {
                            view.clear();
                            view.refresh("");
                        }
                    }
                    UiEvent::QuitDone => app.quit(),
                }
            }
        });
    }

    // Persist history on shutdown.
    if let Some(view) = clipboard_view {
        app.connect_shutdown(move |_| view.persist());
    }

    // Give the window a reasonable minimum size on first show.
    window.set_size_request(400, 300);
    let _ = window; // stays owned by the Application
}
