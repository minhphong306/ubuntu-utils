//! Session-bus interface consumed by the companion GNOME Shell
//! extension so network speed can be drawn directly on the panel.
//!
//! Bus name: `org.ubuntu_utils.Speed`
//! Object path: `/org/ubuntu_utils/Speed`
//! Method `Speed() -> s` returns a human-readable string like
//! `"↓ 1.2 MB/s  ↑ 34 KB/s"`.

use crate::state::Shared;

use super::format_rate;

pub const BUS_NAME: &str = "org.ubuntu_utils.Speed";
pub const OBJECT_PATH: &str = "/org/ubuntu_utils/Speed";

pub struct SpeedInterface {
    shared: Shared,
}

impl SpeedInterface {
    pub fn new(shared: Shared) -> Self {
        Self { shared }
    }

    fn text(&self) -> String {
        let state = self.shared.lock().unwrap();
        format!(
            "↓ {}  ↑ {}",
            format_rate(state.net.rx_bps),
            format_rate(state.net.tx_bps)
        )
    }
}

#[zbus::interface(name = "org.ubuntu_utils.Speed")]
impl SpeedInterface {
    /// Current aggregated down/up throughput.
    fn speed(&self) -> String {
        self.text()
    }
}
