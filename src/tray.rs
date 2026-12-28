use std::time::Instant;

use ksni::menu::{MenuItem, RadioGroup, RadioItem, StandardItem, SubMenu};
use ksni::{Icon, ToolTip};

use crate::modules::keep_awake::{KeepAwake, describe};
use crate::modules::network::format_rate;
use crate::state::{BgCommand, Shared, UiEvent};

/// The StatusNotifierItem shown in the GNOME top bar through Ubuntu's
/// built-in AppIndicator support.
pub struct UbuntuTray {
    pub shared: Shared,
    pub ui_tx: async_channel::Sender<UiEvent>,
    pub bg_tx: tokio::sync::mpsc::UnboundedSender<BgCommand>,
    pub network_enabled: bool,
    pub clipboard_enabled: bool,
    pub keep_awake_enabled: bool,
}

impl UbuntuTray {
    fn speed_text(&self) -> String {
        let state = self.shared.lock().unwrap();
        format!(
            "↓ {}  ↑ {}",
            format_rate(state.net.rx_bps),
            format_rate(state.net.tx_bps)
        )
    }

    fn keep_awake_text(&self) -> String {
        let state = self.shared.lock().unwrap();
        describe(
            state.keep_awake,
            state.keep_awake_deadline,
            Instant::now(),
        )
    }

    fn selected_preset(&self) -> usize {
        let mode = self.shared.lock().unwrap().keep_awake;
        KeepAwake::PRESETS
            .iter()
            .position(|&p| p == mode)
            .unwrap_or(KeepAwake::PRESETS.len() - 1)
    }
}

impl ksni::Tray for UbuntuTray {
    fn id(&self) -> String {
        "ubuntu-utils".into()
    }

    fn title(&self) -> String {
        "Ubuntu Utils".into()
    }

    fn icon_name(&self) -> String {
        // Themed icon when available; icon_pixmap is the fallback.
        "accessories-clipboard".into()
    }

    fn icon_pixmap(&self) -> Vec<Icon> {
        vec![default_icon()]
    }

    fn tool_tip(&self) -> ToolTip {
        let mut lines = vec![];
        if self.network_enabled {
            lines.push(self.speed_text());
        }
        if self.keep_awake_enabled {
            lines.push(format!("Keep awake: {}", self.keep_awake_text()));
        }
        ToolTip {
            title: "Ubuntu Utils".into(),
            description: lines.join("\n"),
            ..Default::default()
        }
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        let _ = self.ui_tx.send_blocking(UiEvent::ToggleWindow);
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let mut items: Vec<MenuItem<Self>> = vec![
            StandardItem {
                label: "Open Ubuntu Utils".into(),
                activate: Box::new(|this: &mut Self| {
                    let _ = this.ui_tx.send_blocking(UiEvent::ToggleWindow);
                }),
                ..Default::default()
            }
            .into(),
        ];

        if self.network_enabled {
            items.push(
                StandardItem {
                    label: self.speed_text(),
                    enabled: false,
                    ..Default::default()
                }
                .into(),
            );
        }

        if self.keep_awake_enabled {
            items.push(
                SubMenu {
                    label: format!("Keep awake: {}", self.keep_awake_text()),
                    submenu: vec![
                        RadioGroup {
                            selected: self.selected_preset(),
                            select: Box::new(|this: &mut Self, index| {
                                let mode = KeepAwake::PRESETS
                                    .get(index)
                                    .copied()
                                    .unwrap_or_default();
                                {
                                    let mut state = this.shared.lock().unwrap();
                                    state.keep_awake = mode;
                                    state.keep_awake_deadline =
                                        mode.deadline(Instant::now());
                                }
                                let _ = this.bg_tx.send(BgCommand::SetKeepAwake(mode));
                            }),
                            options: KeepAwake::PRESETS
                                .iter()
                                .map(|preset| RadioItem {
                                    label: preset.label().into(),
                                    ..Default::default()
                                })
                                .collect(),
                        }
                        .into(),
                    ],
                    ..Default::default()
                }
                .into(),
            );
        }

        if self.clipboard_enabled {
            items.push(
                StandardItem {
                    label: "Clear clipboard history".into(),
                    activate: Box::new(|this: &mut Self| {
                        let _ = this.ui_tx.send_blocking(UiEvent::ClearClipboardHistory);
                    }),
                    ..Default::default()
                }
                .into(),
            );
        }

        items.push(MenuItem::Separator);
        items.push(
            StandardItem {
                label: "Quit".into(),
                activate: Box::new(|this: &mut Self| {
                    let _ = this.bg_tx.send(BgCommand::Quit);
                }),
                ..Default::default()
            }
            .into(),
        );
        items
    }
}

/// A simple 24x24 clipboard glyph in ARGB32, used when the icon theme has
/// no `accessories-clipboard` icon.
fn default_icon() -> Icon {
    const W: i32 = 24;
    const H: i32 = 24;
    let mut data = vec![0u8; (W * H * 4) as usize];
    let mut put = |x: i32, y: i32, r: u8, g: u8, b: u8| {
        let i = ((y * W + x) * 4) as usize;
        data[i] = 0xff; // alpha
        data[i + 1] = r;
        data[i + 2] = g;
        data[i + 3] = b;
    };
    for y in 0..H {
        for x in 0..W {
            // Board (Ubuntu orange).
            if (5..19).contains(&x) && (4..22).contains(&y) {
                put(x, y, 0xe9, 0x54, 0x20);
            }
            // Clip at the top.
            if (9..15).contains(&x) && (2..6).contains(&y) {
                put(x, y, 0xf5, 0xf5, 0xf5);
            }
            // Text lines.
            if (8..16).contains(&x) && matches!(y, 9 | 12 | 15 | 18) {
                put(x, y, 0xff, 0xff, 0xff);
            }
        }
    }
    Icon {
        width: W,
        height: H,
        data,
    }
}
