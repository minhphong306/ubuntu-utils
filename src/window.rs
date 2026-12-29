use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::time::Instant;

use gtk4::glib::ControlFlow;
use gtk4::prelude::*;
use gtk4::{Application, ApplicationWindow, Orientation};
use tokio::sync::mpsc::UnboundedSender;

use crate::config::Config;
use crate::modules::clipboard::{ClipboardHistory, DEFAULT_TAB};
use crate::modules::keep_awake::{KeepAwake, describe};
use crate::modules::network::{NetSampler, format_rate};
use crate::modules::vpn::{self, Vpn};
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

/// Clipboard section: a CopyQ-style tab bar plus the filtered entry list.
struct ClipboardView {
    history: Rc<RefCell<ClipboardHistory>>,
    /// Name of the tab currently shown.
    active_tab: RefCell<String>,
    /// Texts of the currently displayed (filtered) rows, newest first.
    filtered: RefCell<Vec<String>>,
    /// Guards feedback loops when widgets are updated programmatically.
    syncing: Cell<bool>,
    tab_bar: gtk4::Box,
    list: gtk4::ListBox,
    heading: gtk4::Label,
    search: gtk4::SearchEntry,
    window: ApplicationWindow,
    path: PathBuf,
}

impl ClipboardView {
    fn query(&self) -> String {
        self.search.text().to_lowercase()
    }

    /// Rebuild both the tab bar and the entry list.
    fn refresh(&self) {
        self.refresh_tabs();
        self.refresh_list();
    }

    fn refresh_tabs(&self) {
        while let Some(child) = self.tab_bar.first_child() {
            self.tab_bar.remove(&child);
        }
        self.syncing.set(true);
        let active = self.active_tab.borrow().clone();
        let mut group: Option<gtk4::ToggleButton> = None;
        for name in self.history.borrow().tab_names() {
            let button = gtk4::ToggleButton::with_label(name);
            if let Some(first) = &group {
                button.set_group(Some(first));
            } else {
                group = Some(button.clone());
            }
            if name == active {
                button.set_active(true);
            }
            let name_string = name.to_string();
            let weak = WEAK_VIEW.with(|w| w.borrow().clone());
            button.connect_toggled(move |button| {
                if button.is_active()
                    && let Some(view) = weak.upgrade()
                {
                    if view.syncing.get() {
                        return;
                    }
                    *view.active_tab.borrow_mut() = name_string.clone();
                    view.refresh_list();
                }
            });
            self.attach_tab_menu(&button, name);
            self.tab_bar.append(&button);
        }
        // "+" button to add a tab.
        let add = gtk4::Button::with_label("+");
        add.set_tooltip_text(Some("New tab"));
        let weak = WEAK_VIEW.with(|w| w.borrow().clone());
        add.connect_clicked(move |_| {
            if let Some(view) = weak.upgrade() {
                view.add_tab_dialog();
            }
        });
        self.tab_bar.append(&add);
        self.syncing.set(false);
    }

    fn refresh_list(&self) {
        while let Some(row) = self.list.row_at_index(0) {
            self.list.remove(&row);
        }
        let query = self.query();
        let active = self.active_tab.borrow().clone();
        let filtered: Vec<String> = {
            let history = self.history.borrow();
            let entries = history.entries(&active);
            self.heading
                .set_label(&format!("Clipboard history — {active} ({})", entries.len()));
            entries
                .iter()
                .enumerate()
                .filter(|(_, e)| query.is_empty() || e.text.to_lowercase().contains(&query))
                .map(|(index, e)| {
                    self.list
                        .append(&self.entry_row(&e.text, e.timestamp, index));
                    e.text.clone()
                })
                .collect()
        };
        *self.filtered.borrow_mut() = filtered;
    }

    fn entry_row(&self, text: &str, timestamp: i64, index: usize) -> gtk4::ListBoxRow {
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

        // Right click -> "Move to" menu.
        let weak = WEAK_VIEW.with(|w| w.borrow().clone());
        let row_for_menu = row.clone();
        let click = gtk4::GestureClick::new();
        click.set_button(3);
        click.connect_pressed(move |_, _, _, _| {
            if let Some(view) = weak.upgrade() {
                view.move_menu(&row_for_menu, index);
            }
        });
        row.add_controller(click);
        row
    }

    /// Popover listing destination tabs for the entry at `index`.
    fn move_menu(&self, row: &gtk4::ListBoxRow, index: usize) {
        let menu = gtk4::Popover::new();
        let vbox = gtk4::Box::new(Orientation::Vertical, 4);
        vbox.set_margin_top(6);
        vbox.set_margin_bottom(6);
        vbox.set_margin_start(6);
        vbox.set_margin_end(6);
        let heading = gtk4::Label::builder().label("Move to:").xalign(0.0).build();
        heading.add_css_class("dim-label");
        vbox.append(&heading);

        let active = self.active_tab.borrow().clone();
        let destinations: Vec<String> = self
            .history
            .borrow()
            .tab_names()
            .iter()
            .filter(|n| **n != active)
            .map(|n| n.to_string())
            .collect();
        if destinations.is_empty() {
            let empty = gtk4::Label::new(Some("No other tabs"));
            empty.add_css_class("dim-label");
            vbox.append(&empty);
        }
        for dest in destinations {
            let button = gtk4::Button::with_label(&dest);
            let weak = WEAK_VIEW.with(|w| w.borrow().clone());
            let menu = menu.clone();
            button.connect_clicked(move |_| {
                menu.popdown();
                if let Some(view) = weak.upgrade() {
                    let active = view.active_tab.borrow().clone();
                    if view.history.borrow_mut().move_entry(&active, index, &dest) {
                        view.persist();
                        view.refresh_list();
                    }
                }
            });
            vbox.append(&button);
        }
        menu.set_child(Some(&vbox));
        menu.set_parent(row);
        menu.popup();
    }

    /// Right-click menu on a tab button: Rename / Delete.
    fn attach_tab_menu(&self, button: &gtk4::ToggleButton, name: &str) {
        let name = name.to_string();
        let weak = WEAK_VIEW.with(|w| w.borrow().clone());
        let parent = button.clone();
        let click = gtk4::GestureClick::new();
        click.set_button(3);
        click.connect_pressed(move |_, _, _, _| {
            if weak.upgrade().is_none() || name == DEFAULT_TAB {
                return; // the default tab cannot be renamed or deleted
            }
            let menu = gtk4::Popover::new();
            let vbox = gtk4::Box::new(Orientation::Vertical, 4);
            vbox.set_margin_top(6);
            vbox.set_margin_bottom(6);
            vbox.set_margin_start(6);
            vbox.set_margin_end(6);

            let rename = gtk4::Button::with_label("Rename…");
            let rename_name = name.clone();
            let menu2 = menu.clone();
            let weak2 = weak.clone();
            rename.connect_clicked(move |_| {
                menu2.popdown();
                if let Some(view) = weak2.upgrade() {
                    view.rename_tab_dialog(&rename_name);
                }
            });
            let delete = gtk4::Button::with_label("Delete");
            let delete_name = name.clone();
            let weak3 = weak.clone();
            let menu3 = menu.clone();
            delete.connect_clicked(move |_| {
                menu3.popdown();
                if let Some(view) = weak3.upgrade() {
                    view.delete_tab(&delete_name);
                }
            });
            vbox.append(&rename);
            vbox.append(&delete);
            menu.set_child(Some(&vbox));
            menu.set_parent(&parent);
            menu.popup();
        });
        button.add_controller(click);
    }

    /// Small modal window asking for a tab name.
    fn name_dialog(&self, title: &str, initial: &str, on_done: impl Fn(&Self, &str) + 'static) {
        let dialog = gtk4::Window::builder()
            .title(title)
            .transient_for(&self.window)
            .modal(true)
            .default_width(300)
            .build();
        let vbox = gtk4::Box::new(Orientation::Vertical, 8);
        vbox.set_margin_top(12);
        vbox.set_margin_bottom(12);
        vbox.set_margin_start(12);
        vbox.set_margin_end(12);
        let entry = gtk4::Entry::builder().text(initial).build();
        let create = gtk4::Button::with_label("OK");
        create.add_css_class("suggested-action");
        vbox.append(&entry);
        vbox.append(&create);
        dialog.set_child(Some(&vbox));

        let weak = WEAK_VIEW.with(|w| w.borrow().clone());
        let dialog2 = dialog.clone();
        let entry2 = entry.clone();
        let on_done = Rc::new(on_done);
        create.connect_clicked(move |_| {
            if let Some(view) = weak.upgrade() {
                on_done(&view, &entry2.text());
            }
            dialog2.close();
        });
        let create2 = create.clone();
        entry.connect_activate(move |_| create2.emit_clicked());
        dialog.present();
    }

    fn add_tab_dialog(&self) {
        self.name_dialog("New tab", "", |view, name| {
            if view.history.borrow_mut().add_tab(name) {
                view.persist();
                view.refresh_tabs();
            }
        });
    }

    fn rename_tab_dialog(&self, old: &str) {
        let old = old.to_string();
        let initial = old.clone();
        self.name_dialog(
            &format!("Rename tab “{old}”"),
            &initial,
            move |view, name| {
                if view.history.borrow_mut().rename_tab(&old, name) {
                    *view.active_tab.borrow_mut() = name.trim().to_string();
                    view.persist();
                    view.refresh();
                }
            },
        );
    }

    fn delete_tab(&self, name: &str) {
        if self.history.borrow_mut().remove_tab(name) {
            if *self.active_tab.borrow() == name {
                *self.active_tab.borrow_mut() = DEFAULT_TAB.to_string();
            }
            self.persist();
            self.refresh();
        }
    }

    /// "Clear this tab" in the window clears the active tab.
    fn clear(&self) {
        let active = self.active_tab.borrow().clone();
        self.clear_named(&active);
    }

    /// Clear a specific tab (used by the tray, which always clears the
    /// default tab where new clips accumulate).
    fn clear_named(&self, name: &str) {
        self.history.borrow_mut().clear_tab(name);
        self.persist();
    }

    fn persist(&self) {
        if let Err(err) = self.history.borrow().save(&self.path) {
            eprintln!("ubuntu-utils: could not save clipboard history: {err}");
        }
    }
}

// The clipboard view is only reachable through weak references stored in
// signal closures, which cannot capture `self` during construction. A
// thread-local keeps the latest instance available to those closures;
// the window is single-threaded so this is safe.
thread_local! {
    static WEAK_VIEW: RefCell<Weak<ClipboardView>> = const { RefCell::new(Weak::new()) };
}

impl ClipboardView {
    fn new(
        history: Rc<RefCell<ClipboardHistory>>,
        path: PathBuf,
        window: ApplicationWindow,
        tab_bar: gtk4::Box,
        list: gtk4::ListBox,
        heading: gtk4::Label,
        search: gtk4::SearchEntry,
    ) -> Rc<Self> {
        let view = Rc::new(Self {
            history,
            active_tab: RefCell::new(DEFAULT_TAB.to_string()),
            filtered: RefCell::new(Vec::new()),
            syncing: Cell::new(false),
            tab_bar,
            list,
            heading,
            search,
            window,
            path,
        });
        WEAK_VIEW.with(|w| *w.borrow_mut() = Rc::downgrade(&view));
        view
    }
}

/// Messages from VPN worker threads back to the GTK main thread.
enum VpnMsg {
    /// Result of a `vpn::list` call.
    List(Vec<Vpn>),
    /// Result of a connect/disconnect call.
    ActionDone(Result<(), String>),
}

/// VPN section: running sessions and connectable profiles, each with a
/// Connect/Disconnect button. Listing and actions spawn helper commands
/// (`openvpn3`, `nmcli`), so they run on worker threads and report back
/// through an `async_channel`.
struct VpnView {
    window: ApplicationWindow,
    profiles_path: PathBuf,
    list: gtk4::ListBox,
    heading: gtk4::Label,
    /// Dim status line: errors, or "No VPN connections found".
    hint: gtk4::Label,
    tx: async_channel::Sender<VpnMsg>,
    /// Guards against overlapping `vpn::list` worker threads.
    in_flight: Cell<bool>,
}

impl VpnView {
    fn refresh(&self) {
        if self.in_flight.replace(true) {
            return;
        }
        let tx = self.tx.clone();
        let path = self.profiles_path.clone();
        std::thread::spawn(move || {
            let _ = tx.send_blocking(VpnMsg::List(vpn::list(&path)));
        });
    }

    fn act(&self, entry: Vpn) {
        let connect = !entry.connected;
        self.hint.set_label("");
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let result = if connect {
                vpn::connect(&entry)
            } else {
                vpn::disconnect(&entry)
            };
            let _ = tx.send_blocking(VpnMsg::ActionDone(result));
        });
    }

    fn handle(&self, msg: VpnMsg) {
        match msg {
            VpnMsg::List(entries) => self.render(&entries),
            VpnMsg::ActionDone(result) => {
                if let Err(err) = result {
                    self.hint.set_label(&err);
                }
                // Give the backend a moment to settle, then re-list.
                let weak = WEAK_VPN.with(|w| w.borrow().clone());
                gtk4::glib::timeout_add_local_once(
                    std::time::Duration::from_millis(700),
                    move || {
                        if let Some(view) = weak.upgrade() {
                            view.refresh();
                        }
                    },
                );
            }
        }
    }

    fn render(&self, entries: &[Vpn]) {
        self.in_flight.set(false);
        while let Some(row) = self.list.row_at_index(0) {
            self.list.remove(&row);
        }
        let active = entries.iter().filter(|e| e.connected).count();
        self.heading.set_label(&if active > 0 {
            format!("VPN ({active} connected)")
        } else {
            "VPN".to_string()
        });
        if entries.is_empty() {
            self.hint.set_label("No VPN connections found");
            return;
        }
        self.hint.set_label("");
        for entry in entries {
            self.list.append(&self.row(entry));
        }
    }

    fn row(&self, entry: &Vpn) -> gtk4::ListBoxRow {
        let name = gtk4::Label::builder()
            .label(&entry.name)
            .xalign(0.0)
            .ellipsize(gtk4::pango::EllipsizeMode::End)
            .build();

        let mut parts = vec![entry.backend.label().to_string()];
        if entry.connected {
            parts.push("connected".to_string());
            if let Some(device) = &entry.device {
                parts.push(device.clone());
            }
            if let Some(remote) = &entry.remote {
                parts.push(remote.clone());
            }
        } else {
            parts.push("not connected".to_string());
        }
        let sub = gtk4::Label::builder()
            .label(parts.join(" · "))
            .xalign(0.0)
            .ellipsize(gtk4::pango::EllipsizeMode::End)
            .build();
        sub.add_css_class("dim-label");
        sub.add_css_class("caption");

        let text = gtk4::Box::new(Orientation::Vertical, 2);
        text.set_hexpand(true);
        text.append(&name);
        text.append(&sub);

        let button = gtk4::Button::with_label(if entry.connected {
            "Disconnect"
        } else {
            "Connect"
        });
        button.set_valign(gtk4::Align::Center);
        if !entry.connected && entry.connect.is_none() {
            button.set_sensitive(false);
        }
        let weak = WEAK_VPN.with(|w| w.borrow().clone());
        let entry = entry.clone();
        button.connect_clicked(move |_| {
            if let Some(view) = weak.upgrade() {
                view.act(entry.clone());
            }
        });

        let hbox = gtk4::Box::new(Orientation::Horizontal, 8);
        hbox.append(&text);
        hbox.append(&button);
        let row = gtk4::ListBoxRow::new();
        row.set_child(Some(&hbox));
        row
    }

    /// File picker for adding a connectable `.ovpn` profile.
    fn add_profile_dialog(&self) {
        let filter = gtk4::FileFilter::new();
        filter.set_name(Some("OpenVPN profiles"));
        filter.add_pattern("*.ovpn");
        filter.add_pattern("*.conf");
        let filters = gtk4::gio::ListStore::new::<gtk4::FileFilter>();
        filters.append(&filter);
        let dialog = gtk4::FileDialog::builder()
            .title("Add VPN profile")
            .filters(&filters)
            .build();
        let weak = WEAK_VPN.with(|w| w.borrow().clone());
        dialog.open(
            Some(&self.window),
            None::<&gtk4::gio::Cancellable>,
            move |result| {
                let (Ok(file), Some(view)) = (result, weak.upgrade()) else {
                    return;
                };
                let Some(path) = file.path() else { return };
                if let Err(err) = vpn::add_profile(&view.profiles_path, path) {
                    view.hint
                        .set_label(&format!("Could not add profile: {err}"));
                }
                view.refresh();
            },
        );
    }
}

thread_local! {
    static WEAK_VPN: RefCell<Weak<VpnView>> = const { RefCell::new(Weak::new()) };
}

impl VpnView {
    fn new(
        window: ApplicationWindow,
        profiles_path: PathBuf,
        list: gtk4::ListBox,
        heading: gtk4::Label,
        hint: gtk4::Label,
        tx: async_channel::Sender<VpnMsg>,
    ) -> Rc<Self> {
        let view = Rc::new(Self {
            window,
            profiles_path,
            list,
            heading,
            hint,
            tx,
            in_flight: Cell::new(false),
        });
        WEAK_VPN.with(|w| *w.borrow_mut() = Rc::downgrade(&view));
        view
    }
}

fn format_timestamp(ts: i64) -> String {
    gtk4::glib::DateTime::from_unix_local(ts)
        .and_then(|dt| dt.format("%Y-%m-%d %H:%M:%S"))
        .map(|s| s.to_string())
        .unwrap_or_default()
}

fn section_heading(text: &str) -> gtk4::Label {
    let label = gtk4::Label::builder().label(text).xalign(0.0).build();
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
        .default_width(560)
        .default_height(640)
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

        // Tab bar inside a horizontal scroller so many tabs still fit.
        let tab_bar = gtk4::Box::new(Orientation::Horizontal, 4);
        let tab_scroller = gtk4::ScrolledWindow::builder()
            .child(&tab_bar)
            .hscrollbar_policy(gtk4::PolicyType::Automatic)
            .vscrollbar_policy(gtk4::PolicyType::Never)
            .build();
        vbox.append(&tab_scroller);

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

        let clear = gtk4::Button::with_label("Clear this tab");
        vbox.append(&clear);

        let view = ClipboardView::new(
            history.clone(),
            history_path.clone(),
            window.clone(),
            tab_bar,
            list,
            heading,
            search.clone(),
        );
        view.refresh();

        // Row activated -> copy text back to the clipboard.
        let weak = Rc::downgrade(&view);
        view.list.connect_row_activated(move |_, row| {
            let Some(view) = weak.upgrade() else { return };
            let index = row.index();
            let filtered = view.filtered.borrow();
            if let (Some(text), Some(display)) =
                (filtered.get(index as usize), gtk4::gdk::Display::default())
            {
                display.clipboard().set_text(text);
            }
        });

        let weak = Rc::downgrade(&view);
        search.connect_search_changed(move |_| {
            if let Some(view) = weak.upgrade() {
                view.refresh_list();
            }
        });

        let weak = Rc::downgrade(&view);
        clear.connect_clicked(move |_| {
            if let Some(view) = weak.upgrade() {
                view.clear();
                view.refresh_list();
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

    // ---- VPN section ----
    let vpn_view: Option<Rc<VpnView>> = if config.vpn.enabled {
        let heading = section_heading("VPN");
        vbox.append(&heading);

        let list = gtk4::ListBox::new();
        list.set_selection_mode(gtk4::SelectionMode::None);
        vbox.append(&list);

        let hint = gtk4::Label::builder().xalign(0.0).build();
        hint.add_css_class("dim-label");
        vbox.append(&hint);

        let buttons = gtk4::Box::new(Orientation::Horizontal, 8);
        let refresh_button = gtk4::Button::with_label("Refresh");
        let add_button = gtk4::Button::with_label("Add .ovpn profile…");
        buttons.append(&refresh_button);
        buttons.append(&add_button);
        vbox.append(&buttons);

        let (tx, rx) = async_channel::unbounded::<VpnMsg>();
        let view = VpnView::new(
            window.clone(),
            crate::paths::vpn_profiles_file(),
            list,
            heading,
            hint,
            tx,
        );

        let weak = Rc::downgrade(&view);
        refresh_button.connect_clicked(move |_| {
            if let Some(view) = weak.upgrade() {
                view.refresh();
            }
        });
        let weak = Rc::downgrade(&view);
        add_button.connect_clicked(move |_| {
            if let Some(view) = weak.upgrade() {
                view.add_profile_dialog();
            }
        });
        // Re-query whenever the window is shown again.
        let weak = Rc::downgrade(&view);
        window.connect_map(move |_| {
            if let Some(view) = weak.upgrade() {
                view.refresh();
            }
        });

        let weak = Rc::downgrade(&view);
        gtk4::glib::MainContext::default().spawn_local(async move {
            while let Ok(msg) = rx.recv().await {
                if let Some(view) = weak.upgrade() {
                    view.handle(msg);
                }
            }
        });

        view.refresh();
        Some(view)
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
        && let (Some(display), Some(view)) = (gtk4::gdk::Display::default(), clipboard_view.clone())
    {
        let on_change: Rc<dyn Fn()> = Rc::new(move || {
            view.persist();
            view.refresh_list();
        });
        crate::modules::clipboard::watch(&display.clipboard(), history.clone(), on_change);
    }

    // ---- 1 Hz timer: network sampling + keep-awake countdown ----
    let mut sampler = NetSampler::new();
    let mut tick = 0u32;
    {
        let shared = shared.clone();
        let net_label = net_label.clone();
        let awake_controls = awake_controls.clone();
        let enabled = config.clone();
        let vpn_view = vpn_view.clone();
        let window = window.clone();
        gtk4::glib::timeout_add_local(std::time::Duration::from_secs(1), move || {
            if enabled.network.enabled
                && let Ok((rx, tx)) = sampler.sample()
            {
                shared.lock().unwrap().net = crate::state::NetRates {
                    rx_bps: rx,
                    tx_bps: tx,
                };
                if let Some(label) = &net_label {
                    label.set_label(&format!("↓ {}  ↑ {}", format_rate(rx), format_rate(tx)));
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
                    .unwrap_or(KeepAwake::PRESETS.len() - 1) as u32;
                if dropdown.selected() != wanted {
                    syncing.set(true);
                    dropdown.set_selected(wanted);
                    syncing.set(false);
                }
            }
            // Poll the VPN backends every 10 s while the window is open
            // so externally changed sessions (dropped, new) stay accurate.
            tick += 1;
            if tick.is_multiple_of(10)
                && window.is_visible()
                && let Some(view) = &vpn_view
            {
                view.refresh();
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
                            view.clear_named(DEFAULT_TAB);
                            view.refresh_list();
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

    window.set_size_request(400, 300);
    let _ = window; // stays owned by the Application
}
