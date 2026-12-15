//! Tray icon, tooltip and context menu.

use std::sync::Arc;

use ksni::menu::StandardItem;
use ksni::{Icon, MenuItem, ToolTip};
use tiny_skia::Pixmap;
use tokio::sync::mpsc::UnboundedSender;

use crate::app::Msg;
use crate::config::{APP_ID, APP_NAME};
use crate::icon;
use crate::snooze::Snooze;

pub struct AppTray {
    pub tx: UnboundedSender<Msg>,
    pub base: Arc<Pixmap>,
    pub unread: bool,
    pub error: bool,
    pub snooze: Snooze,
}

impl AppTray {
    fn send(&self, msg: Msg) {
        let _ = self.tx.send(msg);
    }
}

impl ksni::Tray for AppTray {
    fn id(&self) -> String {
        APP_ID.into()
    }

    fn title(&self) -> String {
        APP_NAME.into()
    }

    fn icon_pixmap(&self) -> Vec<Icon> {
        let pm = icon::compose(
            &self.base,
            self.unread,
            self.snooze.is_snoozed(),
            self.error,
        );
        vec![icon::to_sni(&pm)]
    }

    fn tool_tip(&self) -> ToolTip {
        let title = if self.snooze.is_snoozed() {
            format!("{APP_NAME} (Snoozed)")
        } else {
            APP_NAME.into()
        };
        ToolTip {
            title,
            ..Default::default()
        }
    }

    fn activate(&mut self, x: i32, y: i32) {
        self.send(Msg::Activate { x, y });
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let item = |label: &str, msg: fn() -> Msg| -> MenuItem<Self> {
            StandardItem {
                label: label.into(),
                activate: Box::new(move |t: &mut Self| t.send(msg())),
                ..Default::default()
            }
            .into()
        };
        let snooze_label = if self.snooze.is_snoozed() {
            "Unsnooze"
        } else {
            "Snooze for 1 hour"
        };
        vec![
            item("Check Now", || Msg::CheckNow),
            item("Open Gmail", || Msg::OpenGmail),
            item(snooze_label, || Msg::ToggleSnooze),
            item("Configuration", || Msg::Configure),
            MenuItem::Separator,
            item("Quit", || Msg::Quit),
        ]
    }
}
