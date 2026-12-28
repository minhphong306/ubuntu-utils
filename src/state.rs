use std::sync::{Arc, Mutex};
use std::time::Instant;

use crate::modules::keep_awake::KeepAwake;

/// Events sent from the tray/background thread to the GTK main thread.
#[derive(Debug)]
pub enum UiEvent {
    /// Show the main window, or hide it if it is already visible.
    ToggleWindow,
    /// Wipe the clipboard history (from the tray menu).
    ClearClipboardHistory,
    /// Background cleanup finished; it is safe to quit the application.
    QuitDone,
}

/// Commands sent from the GTK main thread (or the tray callbacks) to the
/// background task that owns the D-Bus inhibit connections.
#[derive(Debug, Clone, Copy)]
pub enum BgCommand {
    SetKeepAwake(KeepAwake),
    /// Release all inhibitors, shut the tray down, then emit
    /// [`UiEvent::QuitDone`].
    Quit,
}

/// Current measured network throughput.
#[derive(Debug, Clone, Copy, Default)]
pub struct NetRates {
    /// Bytes per second received across all non-loopback interfaces.
    pub rx_bps: f64,
    /// Bytes per second transmitted across all non-loopback interfaces.
    pub tx_bps: f64,
}

/// State shared between the GTK thread and the tray/background thread.
#[derive(Debug, Default)]
pub struct SharedState {
    pub net: NetRates,
    /// Currently selected keep-awake mode.
    pub keep_awake: KeepAwake,
    /// Deadline for timed keep-awake sessions.
    pub keep_awake_deadline: Option<Instant>,
}

pub type Shared = Arc<Mutex<SharedState>>;

pub fn new_shared() -> Shared {
    Arc::new(Mutex::new(SharedState::default()))
}
