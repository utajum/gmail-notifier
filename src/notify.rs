//! Desktop notifications through `notify-send`.
//! Mail uses the system notification with actions; errors use the tray message.

use std::process::Stdio;
use std::time::Duration;

use tokio::process::Command;

use crate::config::{self, APP_NAME};

pub const DEFAULT_OPEN_URL: &str = "https://mail.google.com";

#[derive(Debug, PartialEq)]
pub enum Action {
    Open,
    Snooze,
}

fn notification_icon() -> String {
    let path = config::icon_path();
    if path.exists() {
        path.to_string_lossy().into_owned()
    } else {
        "mail-unread".into()
    }
}

/// The Qt tray message: 5 s, information or warning icon, no actions.
pub fn tray_message(title: &str, body: &str, warning: bool) {
    let icon = if warning {
        "dialog-warning"
    } else {
        "dialog-information"
    };
    let _ = Command::new("notify-send")
        .args(["-a", APP_NAME, "-i", icon, "-t", "5000", title, body])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

/// System notification with "Open" and optional "Snooze 1 hour" buttons.
/// Waits up to 15 s for a click and returns the chosen action.
pub async fn system_notification(
    title: &str,
    body: &str,
    open_url: Option<&str>,
    snooze: bool,
) -> Option<Action> {
    let icon = notification_icon();
    let open = if open_url.is_some() {
        "open=Open Email"
    } else {
        "open=Open Gmail"
    };
    let mut cmd = Command::new("notify-send");
    cmd.args(["-a", APP_NAME, "-i", &icon, "-e", "-t", "10000", "-A", open]);
    if snooze {
        cmd.args(["-A", "snooze=Snooze 1 hour"]);
    }
    cmd.args([title, body])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    let child = cmd.spawn().ok()?;
    let out = tokio::time::timeout(Duration::from_secs(15), child.wait_with_output())
        .await
        .ok()?
        .ok()?;
    match String::from_utf8_lossy(&out.stdout).trim() {
        "open" => Some(Action::Open),
        "snooze" if snooze => Some(Action::Snooze),
        _ => None,
    }
}

/// Opens a URL in the default browser.
pub fn open_url(url: &str) {
    let _ = Command::new("xdg-open")
        .arg(url)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}
