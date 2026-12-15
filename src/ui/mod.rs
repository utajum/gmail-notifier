//! Windows. Each window runs in its own short process (`gmail-notifier --ui <kind>`),
//! so the tray process stays small. Input is one JSON line on stdin; events go to stdout.

mod config;
mod message;
mod popup;

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::sync::Arc;

use eframe::egui::{self, FontData, FontDefinitions, FontFamily};
use serde::{Deserialize, Serialize};

use crate::config::APP_ID;
use crate::email_utils::Email;
use crate::icon;

pub use message::{MessageSpec, MsgIcon};

#[derive(Serialize, Deserialize)]
pub struct PopupInput {
    pub emails: Vec<Email>,
    /// Click point in screen pixels. Used where the window system allows a position (X11).
    #[serde(default)]
    pub pos: Option<(i32, i32)>,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum PopupEvent {
    Clicked { id: String, link: String },
    OpenGmail,
    Delete { ids: Vec<String> },
}

#[derive(Serialize, Deserialize)]
pub struct ConfigInput {
    pub username: String,
    pub password: String,
    pub check_interval: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum ConfigEvent {
    TestNotification,
    Saved {
        username: String,
        password: String,
        check_interval: u64,
    },
}

pub const BOLD: &str = "bold";

/// Entry point of a window process. Returns the exit code.
pub fn main(kind: &str) -> i32 {
    let mut stdin = BufReader::new(std::io::stdin());
    let mut first = String::new();
    if stdin.read_line(&mut first).is_err() {
        return 2;
    }
    let result = match kind {
        "popup" => serde_json::from_str(&first).map(|input| popup::run(input, stdin)),
        "config" => serde_json::from_str(&first).map(config::run),
        "message" => serde_json::from_str(&first).map(message::run),
        _ => return 2,
    };
    match result {
        Ok(Ok(())) => 0,
        _ => 1,
    }
}

/// Writes one event line for the tray process.
pub fn emit<T: Serialize>(event: &T) {
    if let Ok(line) = serde_json::to_string(event) {
        let mut out = std::io::stdout().lock();
        let _ = writeln!(out, "{line}");
        let _ = out.flush();
    }
}

pub fn options(title: &str, viewport: egui::ViewportBuilder) -> eframe::NativeOptions {
    let pm = icon::load_base(64);
    let icon = egui::IconData {
        rgba: icon::to_rgba(&pm),
        width: 64,
        height: 64,
    };
    eframe::NativeOptions {
        viewport: viewport
            .with_title(title)
            .with_app_id(APP_ID)
            .with_icon(Arc::new(icon)),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    }
}

fn font_file(pattern: &str) -> Option<Vec<u8>> {
    let out = Command::new("fc-match")
        .args(["-f", "%{file}", pattern])
        .output()
        .ok()?;
    let path = String::from_utf8(out.stdout).ok()?;
    std::fs::read(path.trim()).ok()
}

/// Uses the desktop sans font and adds a real bold family. Other scripts come from system fallback.
pub fn setup_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let mut proportional = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    if let Some(data) = font_file("sans-serif") {
        fonts
            .font_data
            .insert("system".into(), Arc::new(FontData::from_owned(data)));
        proportional.insert(0, "system".into());
    }
    let mut bold = proportional.clone();
    if let Some(data) = font_file("sans-serif:bold") {
        fonts
            .font_data
            .insert("system-bold".into(), Arc::new(FontData::from_owned(data)));
        bold.insert(0, "system-bold".into());
    }
    fonts
        .families
        .insert(FontFamily::Proportional, proportional);
    fonts.families.insert(FontFamily::Name(BOLD.into()), bold);
    ctx.set_fonts(fonts);
}

/// Runs `--ui message` and waits. For use before the async runtime starts.
pub fn ask_blocking(spec: &MessageSpec) -> Option<usize> {
    let exe = std::env::current_exe().ok()?;
    let mut child = Command::new(exe)
        .args(["--ui", "message"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .ok()?;
    let mut stdin = child.stdin.take()?;
    writeln!(stdin, "{}", serde_json::to_string(spec).ok()?).ok()?;
    drop(stdin);
    let out = child.wait_with_output().ok()?;
    String::from_utf8_lossy(&out.stdout).trim().parse().ok()
}
