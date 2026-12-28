use std::cell::RefCell;
use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};

use gtk4::gdk;

use super::ClipboardHistory;

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Subscribe to the display clipboard's `changed` signal. Whenever new
/// text content appears it is pushed into `history` and `on_change` is
/// invoked so the UI/persistence can react.
///
/// This uses GDK, which works on both X11 and Wayland sessions.
pub fn watch(
    clipboard: &gdk::Clipboard,
    history: Rc<RefCell<ClipboardHistory>>,
    on_change: Rc<dyn Fn()>,
) {
    clipboard.connect_changed(move |clipboard| {
        if !clipboard.formats().contain_mime_type("text/plain") {
            return;
        }
        let history = history.clone();
        let on_change = on_change.clone();
        clipboard.read_text_async(
            gtk4::gio::Cancellable::NONE,
            move |result| match result {
                Ok(Some(text)) => {
                    history.borrow_mut().push(text.to_string(), now_unix());
                    on_change();
                }
                Ok(None) => {}
                Err(err) => eprintln!("ubuntu-utils: clipboard read failed: {err}"),
            },
        );
    });
}
