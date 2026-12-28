mod dbus;
mod preset;

pub use dbus::Inhibitors;
pub use preset::{KeepAwake, describe};

use std::time::{Duration, Instant};

use tokio::sync::mpsc::UnboundedReceiver;

use crate::state::{BgCommand, Shared, UiEvent};

/// Background controller: owns the keep-awake inhibitors, applies mode
/// changes coming from the UI, expires timed sessions, and refreshes the
/// tray once per second so countdown/speed labels stay current.
///
/// Runs on the tokio runtime thread. `tray` is optional so keep-awake
/// still works if the StatusNotifierItem could not be registered.
pub async fn run_controller<T: ksni::Tray>(
    mut rx: UnboundedReceiver<BgCommand>,
    shared: Shared,
    tray: Option<ksni::Handle<T>>,
    ui_tx: async_channel::Sender<UiEvent>,
) {
    let mut inhibitors: Option<Inhibitors> = None;
    let mut tick = tokio::time::interval(Duration::from_secs(1));

    loop {
        tokio::select! {
            command = rx.recv() => {
                match command {
                    Some(BgCommand::SetKeepAwake(mode)) => {
                        apply(mode, &mut inhibitors, &shared).await;
                    }
                    Some(BgCommand::Quit) | None => {
                        if let Some(i) = &mut inhibitors {
                            i.release().await;
                        }
                        if let Some(handle) = &tray {
                            handle.shutdown().await;
                        }
                        let _ = ui_tx.send(UiEvent::QuitDone).await;
                        return;
                    }
                }
            }
            _ = tick.tick() => {
                // Expire a timed session.
                let expired = {
                    let state = shared.lock().unwrap();
                    state.keep_awake_deadline.is_some_and(|d| d <= Instant::now())
                };
                if expired {
                    apply(KeepAwake::Off, &mut inhibitors, &shared).await;
                }
                // Refresh tray menu + tooltip.
                if let Some(handle) = &tray {
                    handle.update(|_| {}).await;
                }
            }
        }
    }
}

/// Switch keep-awake mode: acquire inhibitors when turning on, release
/// when turning off, and record mode/deadline in the shared state.
async fn apply(mode: KeepAwake, inhibitors: &mut Option<Inhibitors>, shared: &Shared) {
    match mode {
        KeepAwake::Off => {
            if let Some(i) = inhibitors {
                i.release().await;
            }
            *inhibitors = None;
        }
        KeepAwake::ForMinutes(_) | KeepAwake::Indefinite => {
            if inhibitors.as_ref().is_none_or(|i| !i.is_held()) {
                *inhibitors = Some(Inhibitors::acquire().await);
            }
        }
    }
    let mut state = shared.lock().unwrap();
    state.keep_awake = mode;
    state.keep_awake_deadline = mode.deadline(Instant::now());
}
